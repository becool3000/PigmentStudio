use crate::{
    download::{disk, lock, WORK_FOLDER},
    Staged, PROGRAM,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

/// Names the file that a freshly updated Studio creates once its window works.
pub const READY_VARIABLE: &str = "PIGMENT_UPDATE_READY";
const POLL: Duration = Duration::from_millis(100);

#[derive(Debug, PartialEq)]
pub struct Failure {
    pub reason: String,
    /// The new version was installed but did not start, so do not offer it again.
    pub version_is_broken: bool,
}

struct Swap {
    target: PathBuf,
    backup: Option<PathBuf>,
}

impl Staged {
    /// Swaps the new files in, starts the new program and waits until it reports
    /// that it is ready. Any failure puts the previous files back.
    ///
    /// `start` builds the command for the installed program.
    pub fn install(
        self,
        start: impl FnOnce(&Path) -> Command,
        patience: Duration,
    ) -> Result<(), Failure> {
        let mut swaps = Vec::new();
        if let Err(error) = self.swap_in(&mut swaps) {
            return Err(self.undo(swaps, disk(error), false));
        }
        let ready = self.work.path().join("ready");
        let child = start(&self.folder.join(PROGRAM))
            .env(READY_VARIABLE, &ready)
            .spawn();
        let started = match child {
            Ok(child) => wait_until_ready(child, &ready, patience),
            Err(error) => Err(error.to_string()),
        };
        match started {
            Ok(()) => Ok(()),
            Err(reason) => Err(self.undo(swaps, reason, true)),
        }
    }

    fn swap_in(&self, swaps: &mut Vec<Swap>) -> io::Result<()> {
        let old = self.work.path().join("old");
        // The program goes last, so an interruption leaves the previous one in place.
        let (program, others): (Vec<_>, Vec<_>) = self
            .files
            .iter()
            .partition(|path| path.as_path() == Path::new(PROGRAM));
        for path in others.into_iter().chain(program) {
            let target = self.folder.join(path);
            let exists = target.try_exists()?;
            // Someone may have painted over a bundled demo.
            if exists && path.extension().is_some_and(|kind| kind == "pigment") {
                continue;
            }
            fs::create_dir_all(target.parent().unwrap_or(&self.folder))?;
            let backup = exists.then(|| old.join(path));
            if let Some(backup) = &backup {
                fs::create_dir_all(backup.parent().unwrap_or(&old))?;
                // Windows lets a running program be renamed, but not overwritten.
                rename(&target, backup)?;
            }
            swaps.push(Swap {
                target: target.clone(),
                backup,
            });
            rename(&self.new_files().join(path), &target)?;
        }
        Ok(())
    }

    fn undo(self, swaps: Vec<Swap>, reason: String, version_is_broken: bool) -> Failure {
        let mut stuck = Vec::new();
        for (index, swap) in swaps.into_iter().enumerate().rev() {
            let discarded = self.work.path().join(format!("discarded-{index}"));
            let cleared = match swap.target.try_exists() {
                Ok(false) => Ok(()),
                _ => rename(&swap.target, &discarded),
            };
            let restored = cleared.and_then(|()| match &swap.backup {
                Some(backup) => rename(backup, &swap.target),
                None => Ok(()),
            });
            if restored.is_err() {
                stuck.push(swap.target);
            }
        }
        if stuck.is_empty() {
            return Failure {
                reason,
                version_is_broken,
            };
        }
        // These are now the only copies, so move them where no clean-up looks.
        let backups = self.work.keep().join("old");
        let rescued = self.folder.join("Previous Studio files");
        let kept = match rename(&backups, &rescued) {
            Ok(()) => rescued,
            Err(_) => backups,
        };
        Failure {
            reason: format!(
                "{reason} Some previous files could not be put back. They are in {}.",
                kept.display()
            ),
            version_is_broken,
        }
    }
}

fn wait_until_ready(mut child: Child, ready: &Path, patience: Duration) -> Result<(), String> {
    let deadline = Instant::now() + patience;
    loop {
        if ready.exists() {
            return Ok(());
        }
        match child.try_wait() {
            // It may have reported and closed since the check above.
            Ok(Some(_)) if ready.exists() => return Ok(()),
            Ok(Some(status)) => {
                return Err(format!("The new version closed while starting ({status})."))
            }
            Err(error) => return Err(error.to_string()),
            Ok(None) => {}
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The new version did not finish starting.".into());
        }
        sleep(POLL);
    }
}

/// Virus scanners and exiting programs can hold a file for a moment.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempts = 20;
    loop {
        match fs::rename(from, to) {
            Err(_) if attempts > 0 && from.exists() => {
                attempts -= 1;
                sleep(POLL);
            }
            result => return result,
        }
    }
}

/// Tells the version that installed this one that the window works.
pub fn report_ready() {
    if let Some(path) = std::env::var_os(READY_VARIABLE) {
        std::env::remove_var(READY_VARIABLE);
        if let Err(error) = fs::write(path, "ready") {
            eprintln!("Could not report a finished update: {error}");
        }
    }
}

/// Deletes what an earlier update left beside the program, once the process that
/// installed it has closed. Another update in progress keeps its files.
pub fn clean_up(folder: &Path, patience: Duration) {
    let root = folder.join(WORK_FOLDER);
    let deadline = Instant::now() + patience;
    while root.exists() {
        if let Ok(held) = lock(&root) {
            let emptied = fs::read_dir(&root).is_ok_and(|entries| {
                entries
                    .flatten()
                    .filter(|entry| entry.path().is_dir())
                    .all(|entry| fs::remove_dir_all(entry.path()).is_ok())
            });
            drop(held);
            if emptied && fs::remove_file(root.join("lock")).is_ok() {
                let _ = fs::remove_dir(&root);
                return;
            }
        }
        if Instant::now() >= deadline {
            return;
        }
        sleep(POLL * 5);
    }
}
