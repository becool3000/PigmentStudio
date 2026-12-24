//! The desktop side of updates: a background check, the toolbar button, the update
//! dialog and the restart. `pigment-update` does the downloading and verifying.

use crate::studio_style;
use pigment_update::{Feed, Release, Staged, PROGRAM, RELEASES_PAGE};
use semver::Version;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{channel, Receiver, TryRecvError},
        Arc,
    },
    thread,
    time::Duration,
};
use winit::window::Window;

/// Carries the reason a new version was rolled back to the restarted old version.
const FAILED_VARIABLE: &str = "PIGMENT_UPDATE_FAILED";
/// The first start on a new version may have to compile every shader.
const START_PATIENCE: Duration = Duration::from_secs(5 * 60);
const CLEAN_UP_PATIENCE: Duration = Duration::from_secs(60);

pub struct Updates {
    window: Arc<Window>,
    started: bool,
    source: Option<(Feed, PathBuf)>,
    state: State,
    dialog_open: bool,
    /// Why the last attempt did not work, shown in the dialog.
    problem: Option<String>,
    /// Set when this window opened because a new version was rolled back.
    rolled_back: Option<String>,
}

enum State {
    Idle,
    Checking(Receiver<Option<Release>>),
    Available(Release),
    Downloading(Release, Arc<Transfer>, Receiver<Result<Staged, String>>),
    Ready(Staged),
}

#[derive(Default)]
struct Transfer {
    received: AtomicU64,
    canceled: AtomicBool,
}

pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo checks the package version")
}

/// The folder to update, unless this copy was built from source or renamed.
fn install_folder(program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    let released = program
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(PROGRAM))
        && !folder
            .ancestors()
            .any(|folder| folder.join("Cargo.toml").is_file());
    released.then(|| folder.to_owned())
}

impl Updates {
    pub fn new(window: Arc<Window>) -> Self {
        let rolled_back = std::env::var(FAILED_VARIABLE).ok();
        std::env::remove_var(FAILED_VARIABLE);
        let folder = std::env::current_exe()
            .ok()
            .and_then(|program| install_folder(&program));
        Self {
            window,
            started: false,
            source: Feed::official().zip(folder),
            state: State::Idle,
            dialog_open: rolled_back.is_some(),
            problem: None,
            rolled_back,
        }
    }

    /// Call after each presented frame. The first one proves that this version
    /// works, and only then does the check start, so it cannot slow the launch.
    pub fn frame_presented(&mut self) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        pigment_update::report_ready();
        thread::spawn(crate::agent_skill::refresh_installed);
        let Some((feed, folder)) = self.source.clone() else {
            return;
        };
        let (send, receive) = channel();
        let window = self.window.clone();
        self.state = State::Checking(receive);
        thread::spawn(move || {
            let release = feed.check(&current_version()).unwrap_or_else(|error| {
                eprintln!("Could not check for updates: {error}");
                None
            });
            let _ = send.send(release.filter(|release| !failed_before(&release.version)));
            window.request_redraw();
            pigment_update::clean_up(&folder, CLEAN_UP_PATIENCE);
        });
    }

    /// Collects finished background work. Returns true when a download has just
    /// been verified and Studio should restart.
    pub fn poll(&mut self) -> bool {
        match &self.state {
            State::Checking(check) => match check.try_recv() {
                Ok(Some(release)) => self.state = State::Available(release),
                Ok(None) | Err(TryRecvError::Disconnected) => self.state = State::Idle,
                Err(TryRecvError::Empty) => return false,
            },
            State::Downloading(release, _, download) => {
                let result = match download.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Empty) => return false,
                    Err(TryRecvError::Disconnected) => Err("The download stopped.".into()),
                };
                match result {
                    Ok(staged) => {
                        self.state = State::Ready(staged);
                        self.dialog_open = false;
                        self.window.request_redraw();
                        return true;
                    }
                    Err(problem) => {
                        self.problem = Some(problem);
                        self.state = State::Available(release.clone());
                    }
                }
            }
            _ => return false,
        }
        self.window.request_redraw();
        false
    }

    pub fn dialog_is_open(&self) -> bool {
        self.dialog_open
    }

    pub fn take_ready(&mut self) -> Option<Staged> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Ready(staged) => Some(staged),
            other => {
                self.state = other;
                None
            }
        }
    }

    pub fn toolbar_button(&mut self, ui: &mut egui::Ui) {
        if matches!(self.state, State::Idle | State::Checking(_)) {
            return;
        }
        let button = egui::Button::new("Update available")
            .fill(studio_style::TEAL_FILL)
            .stroke(egui::Stroke::new(1., studio_style::TEAL));
        if ui
            .add(button)
            .on_hover_text("See what's new in the next version of Pigment Studio")
            .clicked()
        {
            self.dialog_open = true;
        }
    }

    /// Returns true when the person chose to restart into a waiting download.
    pub fn dialog(&mut self, ctx: &egui::Context) -> bool {
        if !self.dialog_open {
            return false;
        }
        if let Some(reason) = &self.rolled_back {
            if rolled_back_dialog(ctx, reason) {
                self.rolled_back = None;
                self.dialog_open = false;
            }
            return false;
        }
        let (release, transfer) = match &self.state {
            State::Available(release) => (release, None),
            State::Downloading(release, transfer, _) => (release, Some(transfer.clone())),
            State::Ready(staged) => (&staged.release, None),
            State::Idle | State::Checking(_) => {
                self.dialog_open = false;
                return false;
            }
        };
        let problem = self.problem.as_deref();
        let modal = egui::Modal::new(egui::Id::new("update")).show(ctx, |ui| {
            ui.set_width(400.);
            release_ui(ui, release);
            if let Some(problem) = problem {
                ui.add_space(6.);
                ui.colored_label(egui::Color32::LIGHT_RED, problem);
            }
            ui.add_space(8.);
            match &transfer {
                Some(transfer) => transfer_ui(ui, release, transfer),
                None => choice_ui(ui, problem.is_some()),
            }
        });
        let dismissed = transfer.is_none() && modal.should_close();
        match modal.inner.or(dismissed.then_some(Choice::Later)) {
            Some(Choice::Update) if matches!(self.state, State::Ready(_)) => {
                self.dialog_open = false;
                return true;
            }
            Some(Choice::Update) => self.start_download(),
            Some(Choice::Later) => {
                self.dialog_open = false;
                self.problem = None;
            }
            Some(Choice::Cancel) => {
                if let State::Downloading(release, transfer, _) = &self.state {
                    transfer.canceled.store(true, Ordering::Relaxed);
                    self.state = State::Available(release.clone());
                }
            }
            None => {}
        }
        false
    }

    fn start_download(&mut self) {
        let (State::Available(release), Some((feed, folder))) = (&self.state, self.source.clone())
        else {
            return;
        };
        let release = release.clone();
        let transfer = Arc::new(Transfer::default());
        let (send, receive) = channel();
        self.problem = None;
        self.state = State::Downloading(release.clone(), transfer.clone(), receive);
        let window = self.window.clone();
        thread::spawn(move || {
            let mut shown = 0;
            let result = feed.download(&release, &folder, |received| {
                transfer.received.store(received, Ordering::Relaxed);
                let percent = received * 100 / release.size;
                if percent != shown {
                    shown = percent;
                    window.request_redraw();
                }
                !transfer.canceled.load(Ordering::Relaxed)
            });
            let _ = send.send(result);
            window.request_redraw();
        });
    }
}

#[derive(Clone, Copy)]
enum Choice {
    Update,
    Later,
    Cancel,
}

fn release_ui(ui: &mut egui::Ui, release: &Release) {
    let current = current_version();
    ui.heading(format!("Pigment Studio {}", release.version));
    ui.label(format!("You have version {current}."));
    ui.add_space(6.);
    egui::ScrollArea::vertical()
        .max_height(220.)
        .show(ui, |ui| {
            for note in &release.notes {
                ui.label(format!("• {note}"));
            }
        });
    if !release.opens_paintings_of(&current) {
        ui.add_space(6.);
        ui.colored_label(
            egui::Color32::from_rgb(232, 180, 92),
            format!(
                "This version can't open paintings saved with {current}. Choose Later to keep \
                 working on them, or export the pictures you need first."
            ),
        );
    }
}

fn choice_ui(ui: &mut egui::Ui, offer_page: bool) -> Option<Choice> {
    ui.horizontal(|ui| {
        let mut choice = None;
        if ui.button("Update and restart").clicked() {
            choice = Some(Choice::Update);
        }
        if ui.button("Later").clicked() {
            choice = Some(Choice::Later);
        }
        if offer_page && ui.button("Open download page").clicked() {
            open_releases_page();
        }
        choice
    })
    .inner
}

fn transfer_ui(ui: &mut egui::Ui, release: &Release, transfer: &Transfer) -> Option<Choice> {
    let received = transfer.received.load(Ordering::Relaxed);
    let label = if received == release.size {
        "Checking the download…".into()
    } else {
        format!(
            "Downloading: {:.1} of {:.1} MB",
            received as f64 / 1e6,
            release.size as f64 / 1e6
        )
    };
    ui.add(egui::ProgressBar::new(received as f32 / release.size as f32).text(label));
    ui.add_space(4.);
    ui.button("Cancel").clicked().then_some(Choice::Cancel)
}

/// Returns true when the message has been read.
fn rolled_back_dialog(ctx: &egui::Context, reason: &str) -> bool {
    let modal = egui::Modal::new(egui::Id::new("update_rolled_back")).show(ctx, |ui| {
        ui.set_width(400.);
        ui.heading("The update did not work");
        ui.label(format!(
            "You are back on version {}. Your paintings are unchanged.",
            current_version()
        ));
        ui.add_space(6.);
        ui.label(reason);
        ui.add_space(8.);
        ui.horizontal(|ui| {
            if ui.button("Open download page").clicked() {
                open_releases_page();
            }
            ui.button("Close").clicked()
        })
        .inner
    });
    modal.inner || modal.should_close()
}

fn open_releases_page() {
    if let Err(error) = Command::new("explorer.exe").arg(RELEASES_PAGE).spawn() {
        eprintln!("Could not open the download page: {error}");
    }
}

/// Runs after the window has closed: installs the update and opens the new
/// version, or reopens the previous one when the new one does not work.
pub fn install_and_restart(staged: Staged, painting: Option<PathBuf>) -> Result<(), String> {
    let folder = std::env::current_exe()
        .ok()
        .and_then(|program| install_folder(&program))
        .ok_or("Studio could not find its own folder.")?;
    let version = staged.release.version.clone();
    let reopened = painting
        .clone()
        .filter(|_| staged.release.opens_paintings_of(&current_version()));
    let result = staged.install(|program| open_command(program, reopened), START_PATIENCE);
    let Err(failure) = result else {
        return Ok(());
    };
    if failure.version_is_broken {
        remember_failure(&version);
    }
    open_command(&folder.join(PROGRAM), painting)
        .env(FAILED_VARIABLE, &failure.reason)
        .spawn()
        .map(drop)
        .map_err(|error| format!("{} Studio could not reopen: {error}", failure.reason))
}

fn open_command(program: &Path, painting: Option<PathBuf>) -> Command {
    let mut command = Command::new(program);
    if let Some(painting) = painting {
        command.arg("open").arg(painting);
    }
    command
}

fn failure_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| {
        PathBuf::from(root)
            .join("Pigment Studio")
            .join("failed-update.txt")
    })
}

fn failed_before(version: &Version) -> bool {
    failure_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|text| text.trim() == version.to_string())
}

fn remember_failure(version: &Version) {
    let Some(path) = failure_path() else { return };
    let saved = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, version.to_string()));
    if let Err(error) = saved {
        eprintln!("Could not remember the failed update: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_released_copies_update_themselves() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("target/release");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(install_folder(&folder.join(PROGRAM)), Some(folder.clone()));
        assert_eq!(install_folder(&folder.join("renamed.exe")), None);
        std::fs::write(dir.path().join("Cargo.toml"), "").unwrap();
        assert_eq!(install_folder(&folder.join(PROGRAM)), None);
    }

    #[test]
    fn restart_reopens_the_painting_by_its_path() {
        let painting = PathBuf::from(r"C:\My art\sky & sea.pigment");
        let command = open_command(Path::new(PROGRAM), Some(painting.clone()));
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, [std::ffi::OsStr::new("open"), painting.as_os_str()]);
        assert_eq!(open_command(Path::new(PROGRAM), None).get_args().count(), 0);
    }
}
