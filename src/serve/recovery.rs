//! Opt-in native snapshots. Only rotate paths created by this run.
use super::{save_with_plates, ServeSession};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    enabled: bool,
    directory: Option<PathBuf>,
    interval_seconds: Option<u64>,
    keep: Option<usize>,
}

pub(super) struct Recovery {
    root: PathBuf,
    run: PathBuf,
    every: Duration,
    next: Instant,
    keep: usize,
    files: VecDeque<PathBuf>,
    dirty: bool,
    error: Option<String>,
}

fn default_dir() -> PathBuf {
    PathBuf::from("recovery")
}

impl Recovery {
    fn new(s: Settings) -> Result<Self, String> {
        let keep = s.keep.unwrap_or(3);
        let interval = s.interval_seconds.unwrap_or(120);
        if !(1..=32).contains(&keep) {
            return Err("keep must be 1 to 32".into());
        }
        if !(1..=86400).contains(&interval) {
            return Err("interval_seconds must be 1 to 86400".into());
        }
        let root = s.directory.unwrap_or_else(default_dir);
        if root.as_os_str().is_empty() {
            return Err("directory cannot be empty".into());
        }
        fs::create_dir_all(&root).map_err(|e| format!("directory: {e}"))?;
        let run = tempfile::Builder::new()
            .prefix("studio-")
            .tempdir_in(&root)
            .map_err(|e| format!("directory: {e}"))?
            .keep();
        let every = Duration::from_secs(interval);
        Ok(Self {
            root,
            run,
            every,
            next: Instant::now() + every,
            keep,
            files: VecDeque::new(),
            dirty: true,
            error: None,
        })
    }
    fn write(&mut self, s: &ServeSession) -> Result<(), String> {
        if s.applied_len != s.recording.events.len() {
            return Err("Cannot snapshot an incomplete recording.".into());
        }
        let staging = tempfile::Builder::new()
            .prefix("snapshot-")
            .tempdir_in(&self.run)
            .map_err(|e| e.to_string())?;
        let path = staging.path().join("snapshot.pigment");
        save_with_plates(
            &s.device,
            &s.queue,
            &s.paint,
            &s.recording,
            &s.plates,
            &path,
        )?;
        // Publish only complete snapshots. A collision must never replace another file.
        let dest = self
            .run
            .join(staging.path().file_name().unwrap())
            .with_extension("pigment");
        tempfile::TempPath::try_from_path(path)
            .map_err(|e| e.to_string())?
            .persist_noclobber(&dest)
            .map_err(|e| format!("Recovery publication failed: {e}"))?;
        self.files.push_back(dest);
        self.dirty = false;
        while self.files.len() > self.keep {
            match fs::remove_file(&self.files[0]) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Snapshot saved, rotation failed: {e}")),
            }
            self.files.pop_front();
        }
        Ok(())
    }
}

fn discover(root: &Path) -> Result<Value, String> {
    let mut files = Vec::new();
    if root.try_exists().map_err(|e| e.to_string())? {
        for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
            let run = entry.map_err(|e| e.to_string())?;
            if !run.file_name().to_string_lossy().starts_with("studio-")
                || !run.file_type().map_err(|e| e.to_string())?.is_dir()
            {
                continue;
            }
            for entry in fs::read_dir(run.path()).map_err(|e| e.to_string())? {
                let file = entry.map_err(|e| e.to_string())?;
                if file.path().extension().is_some_and(|e| e == "pigment")
                    && file.file_type().map_err(|e| e.to_string())?.is_file()
                {
                    let meta = file.metadata().map_err(|e| e.to_string())?;
                    let time = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .unwrap_or_default();
                    files.push((time,json!({"path":file.path(),"bytes":meta.len(),"modified_unix_ms":time.as_millis()})));
                }
            }
        }
    }
    files.sort_by_key(|v| std::cmp::Reverse(v.0));
    Ok(json!({"directory":root,"snapshots":files.into_iter().map(|(_,v)|v).collect::<Vec<_>>()}))
}

impl ServeSession {
    pub(super) fn list_recovery(&self, dir: Option<PathBuf>) -> Result<Value, String> {
        let root = dir
            .or_else(|| self.recovery.as_ref().map(|r| r.root.clone()))
            .unwrap_or_else(default_dir);
        discover(&root)
    }
    pub(super) fn recovery_status(&self) -> Value {
        match &self.recovery {
            None => json!({"enabled":false,"directory":default_dir()}),
            Some(r) => {
                json!({"enabled":true,"directory":r.root,"run":r.run,"interval_seconds":r.every.as_secs(),"keep":r.keep,
                "latest":r.files.back(),"dirty":r.dirty,"error":r.error})
            }
        }
    }
    pub(super) fn configure_recovery(&mut self, s: Settings) -> Result<Value, String> {
        self.recovery = if s.enabled {
            Some(Recovery::new(s)?)
        } else {
            None
        };
        Ok(self.recovery_status())
    }
    pub(super) fn mark_dirty(&mut self) {
        if let Some(r) = &mut self.recovery {
            r.dirty = true;
        }
    }
    pub(super) fn recovery_wait(&self) -> Option<Duration> {
        self.recovery
            .as_ref()
            .filter(|r| r.dirty)
            .map(|r| r.next.saturating_duration_since(Instant::now()))
    }
    pub(super) fn snapshot(&mut self) -> Result<Value, String> {
        let mut r = self.recovery.take().ok_or("Enable set_autosave first.")?;
        let result = r.write(self);
        r.next = Instant::now() + r.every;
        r.error = result.as_ref().err().cloned();
        self.recovery = Some(r);
        result.map(|_| self.recovery_status())
    }
}
