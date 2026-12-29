//! Installs the `/pigment` skill, which teaches Claude Code to paint with this copy
//! of Studio, and keeps an installed skill in step with Studio.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        mpsc::{channel, Receiver, TryRecvError},
        Arc,
    },
    thread,
};
use winit::window::Window;

const FILES: &[(&str, &str)] = &[
    (
        "PROCEDURAL_PAINTING.md",
        include_str!("../docs/PROCEDURAL_PAINTING.md"),
    ),
    (
        "REFERENCE_RESEARCH.md",
        include_str!("../docs/REFERENCE_RESEARCH.md"),
    ),
    (
        "OBSERVATIONAL_PAINTING.md",
        include_str!("../docs/OBSERVATIONAL_PAINTING.md"),
    ),
    (
        "COMPOSITION_AND_DESIGN.md",
        include_str!("../docs/COMPOSITION_AND_DESIGN.md"),
    ),
    ("COLOR_HARMONY.md", include_str!("../docs/COLOR_HARMONY.md")),
    (
        "TRADITIONAL_METHODS.md",
        include_str!("../docs/TRADITIONAL_METHODS.md"),
    ),
    (
        "BRUSHWORK_RHYTHM.md",
        include_str!("../docs/BRUSHWORK_RHYTHM.md"),
    ),
    ("ART_CRITIQUE.md", include_str!("../docs/ART_CRITIQUE.md")),
    (
        "SUBJECT_STUDIES.md",
        include_str!("../docs/SUBJECT_STUDIES.md"),
    ),
    (
        "TARGET_GUIDED_PAINTING.md",
        include_str!("../docs/TARGET_GUIDED_PAINTING.md"),
    ),
    (
        "STROKE_DIRECTION.md",
        include_str!("../docs/STROKE_DIRECTION.md"),
    ),
    (
        "MATERIAL_RECIPES.md",
        include_str!("../docs/MATERIAL_RECIPES.md"),
    ),
    (
        "PRODUCTION_ANIMATION.md",
        include_str!("../docs/PRODUCTION_ANIMATION.md"),
    ),
    (
        "GAME_ASSET_PRODUCTION.md",
        include_str!("../docs/GAME_ASSET_PRODUCTION.md"),
    ),
    (
        "SEAMLESS_TEXTURES.md",
        include_str!("../docs/SEAMLESS_TEXTURES.md"),
    ),
    (
        "PAINT_COVERAGE.md",
        include_str!("../docs/PAINT_COVERAGE.md"),
    ),
    (
        "METALLIC_PAINTING.md",
        include_str!("../docs/METALLIC_PAINTING.md"),
    ),
    (
        "BATCH_PRODUCTION.md",
        include_str!("../docs/BATCH_PRODUCTION.md"),
    ),
    (
        "QUALITY_ASSURANCE.md",
        include_str!("../docs/QUALITY_ASSURANCE.md"),
    ),
    ("QUICKSTART.md", include_str!("../docs/QUICKSTART.md")),
    (
        "scripts/quickstart.py",
        include_str!("../.claude/skills/pigment/scripts/quickstart.py"),
    ),
    ("AGENT_TOOLS.md", include_str!("../docs/AGENT_TOOLS.md")),
    ("BRUSHWORK.md", include_str!("../docs/BRUSHWORK.md")),
    (
        "FORM_AND_STRUCTURE.md",
        include_str!("../docs/FORM_AND_STRUCTURE.md"),
    ),
    (
        "LIGHT_AND_ATMOSPHERE.md",
        include_str!("../docs/LIGHT_AND_ATMOSPHERE.md"),
    ),
    (
        "VISUAL_STORYTELLING.md",
        include_str!("../docs/VISUAL_STORYTELLING.md"),
    ),
    (
        "PAINTING_STUDIES.md",
        include_str!("../docs/PAINTING_STUDIES.md"),
    ),
    (
        "ARTIST_JUDGMENT.md",
        include_str!("../docs/ARTIST_JUDGMENT.md"),
    ),
    ("COLOR_MIXING.md", include_str!("../docs/COLOR_MIXING.md")),
    (
        "SKILL.md",
        include_str!("../.claude/skills/pigment/SKILL.md"),
    ),
    (
        "scripts/studio.py",
        include_str!("../.claude/skills/pigment/scripts/studio.py"),
    ),
];
/// The CLI and the installer share the same embedded texts.
pub fn guides() -> impl Iterator<Item = (&'static str, &'static str)> {
    FILES
        .iter()
        .copied()
        .filter(|(name, _)| name.ends_with(".md") && *name != "SKILL.md")
}

/// Tells `studio.py` where Studio is, and Studio which files it wrote.
const RECORD: &str = "studio.json";

#[derive(Default, Serialize, Deserialize)]
struct Record {
    studio: PathBuf,
    /// The SHA-256 of each file as Studio wrote it.
    files: BTreeMap<String, String>,
}

pub struct Skill {
    folder: PathBuf,
    studio: PathBuf,
}

#[derive(Debug)]
pub enum Problem {
    /// These files hold someone else's changes.
    Edited(Vec<&'static str>),
    Io(io::Error),
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl Skill {
    /// The skill of the person using this copy of Studio.
    pub fn of_this_studio() -> Result<Self, String> {
        let variable = |name| std::env::var_os(name).filter(|value| !value.is_empty());
        let claude = variable("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| variable("USERPROFILE").map(|home| PathBuf::from(home).join(".claude")))
            .ok_or("Windows did not say where your user folder is.")?;
        let studio = std::env::current_exe()
            .map_err(|error| format!("Studio could not find its own program file: {error}"))?;
        Ok(Self {
            folder: claude.join("skills").join("pigment"),
            studio,
        })
    }

    /// Writes the skill. Changed files are replaced only when `replace` is set, and
    /// then the changed copies stay beside the new ones.
    pub fn install(&self, replace: bool) -> Result<(), Problem> {
        let edited = self.edited();
        if !edited.is_empty() && !replace {
            return Err(Problem::Edited(edited));
        }
        for name in edited {
            let path = self.folder.join(name);
            fs::rename(&path, old_copy(&path))?;
        }
        for &(name, text) in FILES {
            write(&self.folder.join(name), unix(text.as_bytes()).as_slice())?;
        }
        self.write_record(&Record {
            studio: self.studio.clone(),
            files: FILES
                .iter()
                .map(|(name, text)| (name.to_string(), hash(text.as_bytes())))
                .collect(),
        })?;
        Ok(())
    }

    /// Brings an installed skill up to date with this Studio. It never installs the
    /// skill, changes edited files or takes over the skill of another copy of Studio.
    fn refresh(&self) -> Result<(), Problem> {
        let Some(mut record) = self.record() else {
            return Ok(());
        };
        let moved = record.studio != self.studio;
        if moved && record.studio.is_file() {
            return Ok(());
        }
        let current = FILES
            .iter()
            .all(|(name, text)| record.files.get(*name) == Some(&hash(text.as_bytes())));
        if !moved && current {
            return Ok(());
        }
        match self.install(false) {
            Err(Problem::Edited(_)) if moved => {
                record.studio = self.studio.clone();
                Ok(self.write_record(&record)?)
            }
            Err(Problem::Edited(_)) => Ok(()),
            result => result,
        }
    }

    /// Existing files that match neither this version nor what Studio wrote before.
    fn edited(&self) -> Vec<&'static str> {
        let written = self.record().unwrap_or_default().files;
        FILES
            .iter()
            .filter(|(name, text)| match fs::read(self.folder.join(name)) {
                Ok(bytes) => {
                    let found = hash(&bytes);
                    found != hash(text.as_bytes()) && written.get(*name) != Some(&found)
                }
                Err(error) => error.kind() != io::ErrorKind::NotFound,
            })
            .map(|(name, _)| *name)
            .collect()
    }

    fn record(&self) -> Option<Record> {
        let bytes = fs::read(self.folder.join(RECORD)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn write_record(&self, record: &Record) -> io::Result<()> {
        write(
            &self.folder.join(RECORD),
            &serde_json::to_vec_pretty(record)?,
        )
    }
}

/// Call once Studio is running.
pub fn refresh_installed() {
    let Ok(skill) = Skill::of_this_studio() else {
        return;
    };
    if let Err(Problem::Io(error)) = skill.refresh() {
        eprintln!("Could not update the /pigment skill: {error}");
    }
}

/// Installs the skill and describes the result for a person or an agent.
pub fn install(skill: &Skill, replace: bool) -> Result<String, Problem> {
    skill.install(replace)?;
    let mut message = format!(
        "Added the /pigment skill in {}.\nStart a new Claude Code session, then type /pigment \
         and what to paint.",
        skill.folder.display()
    );
    if !python_3_is_installed() {
        message.push_str(
            "\nThe skill also needs Python 3, which was not found. Install it from python.org \
             and choose \"Add python.exe to PATH\".",
        );
    }
    Ok(message)
}

/// `skill install [--replace]`
pub fn install_command(replace: bool) -> Result<String, String> {
    let skill = Skill::of_this_studio()?;
    install(&skill, replace).map_err(|problem| match problem {
        Problem::Edited(files) => format!(
            "{} in {} was changed. Run skill install --replace to use Studio's version. Your \
             copy is kept beside it.",
            files.join(" and "),
            skill.folder.display()
        ),
        Problem::Io(error) => format!("Could not install the /pigment skill: {error}"),
    })
}

fn python_3_is_installed() -> bool {
    let mut command = Command::new("python");
    command.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    // Without Python, Windows runs a Store placeholder that prints no version.
    command
        .output()
        .is_ok_and(|output| output.stdout.starts_with(b"Python 3"))
}

/// Git may check the files out with Windows line endings, which are not a change.
fn unix(bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let mut next = bytes.iter().skip(1);
    out.retain(|byte| next.next() != Some(&b'\n') || *byte != b'\r');
    out
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(unix(bytes)))
}

/// Replaces the file in one step, so an agent never reads half of it.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}

/// The first unused name like `SKILL.old.md` or `SKILL.old2.md`.
fn old_copy(path: &Path) -> PathBuf {
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    (1..)
        .map(|count| match count {
            1 => path.with_extension(format!("old.{extension}")),
            _ => path.with_extension(format!("old{count}.{extension}")),
        })
        .find(|path| !path.exists())
        .expect("some number is unused")
}

/// The window behind **Help → Add /pigment to Claude Code**.
pub struct SkillDialog {
    window: Arc<Window>,
    edited: Vec<&'static str>,
    state: State,
}

enum State {
    Asking(Skill),
    Working(Receiver<Result<String, String>>),
    Done(Result<String, String>),
}

impl SkillDialog {
    pub fn new(window: Arc<Window>) -> Self {
        let skill = Skill::of_this_studio();
        Self {
            window,
            edited: skill.as_ref().map(Skill::edited).unwrap_or_default(),
            state: match skill {
                Ok(skill) => State::Asking(skill),
                Err(error) => State::Done(Err(error)),
            },
        }
    }

    /// Returns true when the dialog should close.
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        if let State::Working(receive) = &self.state {
            match receive.try_recv() {
                Ok(result) => self.state = State::Done(result),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.state = State::Done(Err("The installer stopped unexpectedly.".into()));
                }
            }
        }
        let modal = egui::Modal::new(egui::Id::new("agent_skill")).show(ctx, |ui| {
            ui.set_width(400.);
            ui.heading("Paint with Claude Code");
            match &self.state {
                State::Asking(skill) => asking_ui(ui, skill, &self.edited),
                State::Working(_) => {
                    ui.label("Adding the skill…");
                }
                State::Done(Ok(message)) => {
                    ui.label(message);
                }
                State::Done(Err(error)) => {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
            }
            ui.add_space(8.);
            ui.horizontal(|ui| {
                if !matches!(self.state, State::Asking(_)) {
                    return (false, ui.button("Close").clicked());
                }
                let add = if self.edited.is_empty() {
                    "Add /pigment"
                } else {
                    "Replace"
                };
                (ui.button(add).clicked(), ui.button("Cancel").clicked())
            })
            .inner
        });
        let (install, close) = modal.inner;
        if install {
            self.start_install();
        }
        close || modal.should_close()
    }

    fn start_install(&mut self) {
        let (send, receive) = channel();
        let State::Asking(skill) = std::mem::replace(&mut self.state, State::Working(receive))
        else {
            return;
        };
        let replace = !self.edited.is_empty();
        let window = self.window.clone();
        thread::spawn(move || {
            let result = install(&skill, replace).map_err(|problem| match problem {
                Problem::Edited(_) => "The skill was changed just now. Try again.".into(),
                Problem::Io(error) => format!("Could not add the skill: {error}"),
            });
            let _ = send.send(result);
            window.request_redraw();
        });
    }
}

fn asking_ui(ui: &mut egui::Ui, skill: &Skill, edited: &[&str]) {
    ui.label(
        "This adds a /pigment skill to Claude Code, so you can ask it to paint a picture and \
         it will use this copy of Studio. Studio keeps the skill up to date.",
    );
    ui.add_space(6.);
    ui.weak(format!(
        "It goes in {}. Delete that folder to remove it.",
        skill.folder.display()
    ));
    if !edited.is_empty() {
        ui.add_space(6.);
        ui.colored_label(
            egui::Color32::from_rgb(232, 180, 92),
            format!(
                "You already have a /pigment skill with a different {}. Replacing it keeps \
                 your copy beside the new one.",
                edited.join(" and ")
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(tempfile::TempDir);

    impl Home {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        /// The skill as seen by a copy of Studio that exists at `studio`.
        fn skill(&self, studio: &str) -> Skill {
            let studio = self.0.path().join(studio);
            fs::write(&studio, "").unwrap();
            Skill {
                folder: self.0.path().join("skills/pigment"),
                studio,
            }
        }
    }

    impl Skill {
        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.folder.join(name)).unwrap()
        }

        /// Makes the installed file look like one an earlier Studio wrote.
        fn age(&self, name: &str) {
            write(&self.folder.join(name), b"old\n").unwrap();
            let mut record = self.record().unwrap();
            record.files.insert(name.into(), hash(b"old\n"));
            self.write_record(&record).unwrap();
        }
    }

    #[test]
    fn install_writes_the_skill_and_where_studio_is() {
        let home = Home::new();
        let skill = home.skill("studio.exe");
        skill.install(false).unwrap();
        skill.install(false).unwrap();
        assert!(skill.read("SKILL.md").starts_with("---\nname: pigment\n"));
        assert!(skill.read("scripts/studio.py").contains(RECORD));
        assert_eq!(skill.record().unwrap().studio, skill.studio);
        assert!(skill.edited().is_empty());
        assert!(skill.read("COLOR_MIXING.md").contains("Hansa yellow"));
        assert!(skill.read("ARTIST_JUDGMENT.md").contains("Stopping rule"));
        assert!(skill
            .read("scripts/quickstart.py")
            .contains("preflight_film"));
        assert_eq!(guides().count(), 28);
        for (name, text) in guides() {
            assert!(skill.read("SKILL.md").contains(name), "{name}");
            assert_eq!(skill.read(name).as_bytes(), unix(text.as_bytes()));
        }
        assert_eq!(
            fs::read_dir(&skill.folder).unwrap().count(),
            FILES.iter().filter(|(name, _)| !name.contains('/')).count() + 2
        );
    }

    #[test]
    fn windows_line_endings_are_not_an_edit() {
        let home = Home::new();
        let skill = home.skill("studio.exe");
        skill.install(false).unwrap();
        let windows = skill.read("SKILL.md").replace('\n', "\r\n");
        fs::write(skill.folder.join("SKILL.md"), windows).unwrap();
        assert!(skill.edited().is_empty());
        assert_eq!(unix(b"\r\na\rb\r\n\r"), b"\na\rb\n\r");
    }

    #[test]
    fn edited_files_are_replaced_only_when_asked_and_are_kept() {
        let home = Home::new();
        let skill = home.skill("studio.exe");
        for (mine, kept) in [("mine", "SKILL.old.md"), ("again", "SKILL.old2.md")] {
            write(&skill.folder.join("SKILL.md"), mine.as_bytes()).unwrap();
            let refused = skill.install(false);
            assert!(matches!(refused, Err(Problem::Edited(files)) if files == ["SKILL.md"]));
            assert_eq!(skill.read("SKILL.md"), mine);
            skill.install(true).unwrap();
            assert_eq!(skill.read(kept), mine);
            assert!(skill.read("SKILL.md").contains("name: pigment"));
        }
    }

    #[test]
    fn a_new_studio_refreshes_the_skill_it_installed() {
        let home = Home::new();
        let skill = home.skill("studio.exe");
        skill.refresh().unwrap();
        assert!(!skill.folder.exists(), "never installs unasked");

        skill.install(false).unwrap();
        skill.age("SKILL.md");
        skill.refresh().unwrap();
        assert!(skill.read("SKILL.md").contains("name: pigment"));

        skill.age("SKILL.md");
        fs::write(skill.folder.join("SKILL.md"), "mine").unwrap();
        skill.refresh().unwrap();
        assert_eq!(skill.read("SKILL.md"), "mine");
    }

    #[test]
    fn the_skill_follows_a_moved_studio_but_not_a_second_copy() {
        let home = Home::new();
        let first = home.skill("first.exe");
        first.install(false).unwrap();
        first.age("SKILL.md");
        let second = home.skill("second.exe");
        second.refresh().unwrap();
        assert_eq!(second.read("SKILL.md"), "old\n");
        assert_eq!(second.record().unwrap().studio, first.studio);

        fs::remove_file(&first.studio).unwrap();
        second.refresh().unwrap();
        assert!(second.read("SKILL.md").contains("name: pigment"));
        assert_eq!(second.record().unwrap().studio, second.studio);

        fs::write(second.folder.join("SKILL.md"), "mine").unwrap();
        fs::remove_file(&second.studio).unwrap();
        let third = home.skill("third.exe");
        third.refresh().unwrap();
        assert_eq!(third.read("SKILL.md"), "mine");
        assert_eq!(third.record().unwrap().studio, third.studio);
    }
}
