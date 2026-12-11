//! `config.toml` read again when it changes while multigit runs
//! ([mgit-1082](https://github.com/paxel/multigit/issues/166)).

use super::App;
use crate::domain::config::Config;
use crate::infrastructure::store;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How often the file is looked at.
pub const CONFIG_CHECK: Duration = Duration::from_secs(2);

impl<G: Default> App<G> {
    /// Read `config.toml` again when it is due, and take it over when it
    /// differs from what multigit last read or wrote. Its own writes read
    /// back the same, so they change nothing. A file that does not parse,
    /// half written for example, is left for the next look.
    pub(super) fn watch_config(&mut self, now: Instant) {
        if self
            .config_checked
            .is_some_and(|at| now.saturating_duration_since(at) < CONFIG_CHECK)
        {
            return;
        }
        self.config_checked = Some(now);
        let Some(paths) = &self.paths else {
            return;
        };
        if !paths.config_file.exists() {
            return;
        }
        let Ok(file) = store::load_config(&paths.config_file) else {
            return;
        };
        if file == self.saved_config && self.config_error.is_none() {
            return;
        }
        self.take_config(file);
    }

    /// Take over a config that changed on disk: its repositories come onto
    /// the board or leave it, and every other setting takes effect.
    fn take_config(&mut self, file: Config) {
        let (added, removed) = {
            let on_board: Vec<PathBuf> = self.cards.iter().map(|c| c.path.clone()).collect();
            let added: Vec<PathBuf> = file
                .repos
                .iter()
                .filter(|p| !on_board.contains(p))
                .cloned()
                .collect();
            let removed: Vec<PathBuf> = on_board
                .into_iter()
                .filter(|p| !file.repos.contains(p))
                .collect();
            (added, removed)
        };
        self.cards.retain(|c| !removed.contains(&c.path));
        self.marked.retain(|p| !removed.contains(p));
        for path in &added {
            self.put_on_board(path.clone());
        }
        self.saved_config = file.clone();
        self.config = file;
        self.config_error = None;
        if !added.is_empty() || !removed.is_empty() {
            self.toast(format!(
                "config.toml changed: {} added, {} removed",
                added.len(),
                removed.len()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CONFIG_CHECK;
    use crate::app::Card;
    use crate::app::tests::{FakeBackend, app_with};
    use crate::infrastructure::store::{self, Paths};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Instant;

    #[test]
    fn a_changed_config_file_brings_its_repositories_and_settings_in() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dirs(dir.path(), dir.path());
        let mut app = app_with(Arc::new(FakeBackend::default()), Some(paths.clone()));
        app.cards = vec![Card::new("/a".into()), Card::new("/b".into())];
        app.config.repos = vec!["/a".into(), "/b".into()];
        let start = Instant::now();
        app.tick(start);
        // Its own write reads back the same: nothing changes.
        assert_eq!(app.cards.len(), 2);

        let mut edited = store::load_config(&paths.config_file).unwrap();
        edited.repos = vec!["/b".into(), "/c".into()];
        edited.concurrency = 7;
        store::save_config(&paths.config_file, &edited).unwrap();
        // Not yet due.
        app.tick(start);
        assert_eq!(app.cards.len(), 2);
        let later = start.checked_add(CONFIG_CHECK).unwrap();
        app.tick(later);
        let shown: Vec<PathBuf> = app.cards.iter().map(|c| c.path.clone()).collect();
        assert_eq!(shown, [PathBuf::from("/b"), PathBuf::from("/c")]);
        assert_eq!(app.config.concurrency, 7);
        assert!(
            app.toasts
                .iter()
                .any(|t| t.text == "config.toml changed: 1 added, 1 removed")
        );

        // A half written file is left for the next look.
        std::fs::write(&paths.config_file, "repos = [").unwrap();
        app.tick(later.checked_add(CONFIG_CHECK).unwrap());
        assert_eq!(app.cards.len(), 2);
        assert_eq!(app.config.concurrency, 7);
    }
}
