use std::{
    fs,
    path::{Path, PathBuf},
};

const LIMIT: usize = 10;

#[derive(Default)]
pub struct RecentPaintings {
    paths: Vec<PathBuf>,
}

impl RecentPaintings {
    pub fn load() -> Self {
        history_path().map_or_else(Self::default, |path| Self::load_from(&path))
    }

    fn load_from(path: &Path) -> Self {
        let paths: Vec<PathBuf> = fs::read(path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        let mut recent = Self::default();
        for path in paths.into_iter().rev().filter(|path| path.is_absolute()) {
            recent.insert(path);
        }
        recent
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    pub fn remember(&mut self, path: &Path) {
        if let Ok(path) = std::path::absolute(path) {
            if self.paths.first() != Some(&path) {
                self.insert(path);
                self.persist();
            }
        }
    }

    fn insert(&mut self, path: PathBuf) {
        self.paths.retain(|previous| previous != &path);
        self.paths.insert(0, path);
        self.paths.truncate(LIMIT);
    }

    pub fn remove_missing(&mut self, path: &Path) {
        if matches!(path.try_exists(), Ok(false)) {
            self.paths.retain(|previous| previous != path);
            self.persist();
        }
    }

    pub fn clear(&mut self) {
        self.paths.clear();
        self.persist();
    }

    fn persist(&self) {
        if let Some(path) = history_path() {
            if let Err(error) = self.save_to(&path) {
                eprintln!("Could not save recent paintings: {error}");
            }
        }
    }

    fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let directory = path.parent().expect("recent paintings settings directory");
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(&mut file, &self.paths)?;
        file.persist(path)?;
        Ok(())
    }
}

fn history_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| {
        PathBuf::from(root)
            .join("Pigment Studio")
            .join("recent-paintings.json")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_paintings_persist_in_order_with_a_limit_and_no_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings/recent-paintings.json");
        let mut recent = RecentPaintings::default();
        for i in 0..12 {
            recent.insert(dir.path().join(format!("{i}.pigment")));
        }
        let prior = dir.path().join("5.pigment");
        recent.insert(prior.clone());
        recent.save_to(&file).unwrap();
        let loaded = RecentPaintings::load_from(&file);
        assert_eq!(loaded.paths(), recent.paths());
        assert_eq!(loaded.paths().len(), 10);
        assert_eq!(loaded.paths()[0], prior);
        assert_eq!(loaded.paths()[1], dir.path().join("11.pigment"));
        assert_eq!(
            loaded.paths().iter().filter(|path| **path == prior).count(),
            1
        );
        assert!(!loaded.paths().contains(&dir.path().join("0.pigment")));
        RecentPaintings::default().save_to(&file).unwrap();
        assert!(RecentPaintings::load_from(&file).paths().is_empty());
        fs::write(&file, b"broken").unwrap();
        assert!(RecentPaintings::load_from(&file).paths().is_empty());
    }
}
