//! Recently opened files and where the reader left off in each.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// How many files the Recent list keeps.
pub const RECENT_MAX: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentFile {
    pub path: PathBuf,
    /// Zero-based page shown last.
    pub page: usize,
    /// View rotation in quarter turns.
    #[serde(default)]
    pub rotation: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecentFiles {
    pub files: Vec<RecentFile>,
}

impl RecentFiles {
    /// Records that `path` was opened, moving it to the top.
    pub fn opened(&mut self, path: &Path) {
        let entry = match self.files.iter().position(|f| f.path == path) {
            Some(i) => self.files.remove(i),
            None => RecentFile { path: path.to_path_buf(), page: 0, rotation: 0 },
        };
        self.files.insert(0, entry);
        self.files.truncate(RECENT_MAX);
    }

    /// Remembers where the reader is in `path`, if it is in the list.
    pub fn update(&mut self, path: &Path, page: usize, rotation: u8) {
        if let Some(f) = self.files.iter_mut().find(|f| f.path == path) {
            f.page = page;
            f.rotation = rotation;
        }
    }

    pub fn get(&self, path: &Path) -> Option<&RecentFile> {
        self.files.iter().find(|f| f.path == path)
    }

    pub fn remove(&mut self, path: &Path) {
        self.files.retain(|f| f.path != path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_without_duplicates_and_capped() {
        let mut r = RecentFiles::default();
        for i in 0..20 {
            r.opened(Path::new(&format!("/f{i}.pdf")));
        }
        assert_eq!(r.files.len(), RECENT_MAX);
        assert_eq!(r.files[0].path, Path::new("/f19.pdf"));
        r.update(Path::new("/f15.pdf"), 7, 1);
        r.opened(Path::new("/f15.pdf"));
        assert_eq!(r.files[0].path, Path::new("/f15.pdf"));
        assert_eq!(r.files[0].page, 7);
        assert_eq!(r.files.len(), RECENT_MAX);
        r.remove(Path::new("/f15.pdf"));
        assert!(r.get(Path::new("/f15.pdf")).is_none());
    }
}
