//! User configuration stored in `~/.config/multigit/config.toml`.

use crate::domain::audio::Sound;
use crate::domain::favorites::Favorite;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// A card button: label shown on the button, git arguments it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonDef {
    pub label: String,
    pub args: String,
}

impl ButtonDef {
    pub fn new(label: &str, args: &str) -> Self {
        Self {
            label: label.to_owned(),
            args: args.to_owned(),
        }
    }
}

/// Buttons every new configuration starts with.
pub fn default_buttons() -> Vec<ButtonDef> {
    vec![
        ButtonDef::new("pull --ff-only", "pull --ff-only"),
        ButtonDef::new("pull --rebase", "pull --rebase"),
        ButtonDef::new("push", "push"),
        ButtonDef::new("fetch --all --prune", "fetch --all --prune"),
    ]
}

/// Presets offered in the button editor's dropdown.
pub fn button_presets() -> Vec<ButtonDef> {
    let mut presets = default_buttons();
    presets.extend([
        ButtonDef::new("fetch", "fetch"),
        ButtonDef::new("status", "status"),
        ButtonDef::new("stash", "stash"),
        ButtonDef::new("stash pop", "stash pop"),
        ButtonDef::new("log", "log -5 --oneline"),
        ButtonDef::new("switch -", "switch -"),
    ]);
    presets
}

/// The look of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Light or dark, as the system says.
    #[default]
    System,
    Light,
    Dark,
    /// Round, pastel and animated.
    Kawaii,
}

impl Theme {
    /// Every theme, in the order Settings offers them.
    pub const ALL: [Self; 4] = [Self::System, Self::Light, Self::Dark, Self::Kawaii];

    /// As Settings names it.
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Kawaii => "Kawaii",
        }
    }
}

fn default_fetch_interval() -> u64 {
    120
}
fn default_fetch_cap() -> u32 {
    120
}
fn default_fetch_pause() -> u64 {
    15
}
fn default_concurrency() -> usize {
    4
}
fn default_scan_depth() -> usize {
    2
}
fn default_chips_interval() -> u64 {
    300
}
fn default_music_volume() -> u8 {
    40
}
fn default_volume() -> u8 {
    60
}
fn default_true() -> bool {
    true
}

/// Everything the app persists in its config file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    /// Seconds between automatic fetches of the shown repositories.
    #[serde(default = "default_fetch_interval")]
    pub fetch_interval_secs: u64,
    /// The automatic fetch runs; switched off, only the user fetches.
    #[serde(default = "default_true")]
    pub autofetch: bool,
    /// The most fetches in an hour, summed over all repositories, before
    /// the automatic fetch pauses.
    #[serde(default = "default_fetch_cap")]
    pub fetch_cap_per_hour: u32,
    /// Minutes the automatic fetch pauses when the cap is reached.
    #[serde(default = "default_fetch_pause")]
    pub fetch_pause_mins: u64,
    /// Maximum parallel git processes for commands (and, separately, for polling).
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    /// How many folder levels (+) scans below a parent folder.
    #[serde(default = "default_scan_depth")]
    pub scan_depth: usize,
    /// Tab with exactly one completion inserts it directly.
    #[serde(default = "default_true")]
    pub auto_insert_single_match: bool,
    #[serde(default)]
    pub theme: Theme,
    /// Command that opens a terminal in a repository; `{dir}` stands for the
    /// folder. Empty: the app finds a terminal.
    #[serde(default)]
    pub terminal: String,
    /// Command that edits a file; `{file}` stands for it, else the file
    /// goes at the end. Empty: the system's default program, and in a
    /// terminal `$VISUAL` or `$EDITOR`.
    #[serde(default)]
    pub editor: String,
    /// The regular expression that finds the ID in the branch name for
    /// the commit message's template. Empty: no template.
    #[serde(default)]
    pub commit_id_pattern: String,
    /// What a new commit message starts with; `{id}` stands for the ID
    /// found in the branch name. Empty: no template.
    #[serde(default)]
    pub commit_template: String,
    /// Lofi music in the Kawaii theme.
    #[serde(default)]
    pub music: bool,
    /// Its volume, in percent.
    #[serde(default = "default_music_volume")]
    pub music_volume: u8,
    /// The themes of the music that are switched off, by their labels; a
    /// theme the app gets later plays until it is switched off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub music_off: Vec<String>,
    /// Beep and boop when commits appear.
    #[serde(default)]
    pub sounds: bool,
    /// Volume of beep and boop, in percent.
    #[serde(default = "default_volume")]
    pub sound_volume: u8,
    /// The output panel is folded away; the app starts as it was left.
    #[serde(default)]
    pub output_hidden: bool,
    /// The user's own sound file for the beep; the app's tone without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beep_file: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boop_file: Option<PathBuf>,
    #[serde(default)]
    pub repos: Vec<PathBuf>,
    /// Repositories taken off the board that a later scan of their parent
    /// folder must not bring back.
    #[serde(default)]
    pub hidden: Vec<PathBuf>,
    #[serde(default = "default_buttons")]
    pub buttons: Vec<ButtonDef>,
    /// In the order they were made, which is the order of their buttons.
    #[serde(default)]
    pub favorites: Vec<Favorite>,
    /// The file lists of the repository view are a tree of folders; a flat
    /// list of whole paths without it.
    #[serde(default = "default_true")]
    pub file_tree: bool,
    /// The window's board is compact rows; cards without it.
    #[serde(default)]
    pub compact: bool,
    /// Seconds between reads of the PR and CI chips of the cards.
    #[serde(default = "default_chips_interval")]
    pub chips_interval_secs: u64,
    /// The chips of repositories on GitHub (through `gh`).
    #[serde(default = "default_true")]
    pub chips_github: bool,
    /// The chips of repositories on GitLab (through `glab`).
    #[serde(default = "default_true")]
    pub chips_gitlab: bool,
    /// The chips of repositories on bitbucket.org (through `twg`,
    /// [mgit-1084](https://github.com/paxel/multigit/issues/168)).
    #[serde(default = "default_true")]
    pub chips_bitbucket: bool,
    /// Teach mode: a built-in action first shows the git commands it runs
    /// and what each does ([mgit-1065](https://github.com/paxel/multigit/issues/148)).
    #[serde(default)]
    pub teach: bool,
    /// The actions whose teach box was seen, by their ids.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub taught: BTreeSet<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            fetch_interval_secs: default_fetch_interval(),
            autofetch: true,
            fetch_cap_per_hour: default_fetch_cap(),
            fetch_pause_mins: default_fetch_pause(),
            concurrency: default_concurrency(),
            scan_depth: default_scan_depth(),
            auto_insert_single_match: true,
            theme: Theme::default(),
            terminal: String::new(),
            editor: String::new(),
            commit_id_pattern: String::new(),
            commit_template: String::new(),
            music: false,
            music_volume: default_music_volume(),
            music_off: Vec::new(),
            sounds: false,
            sound_volume: default_volume(),
            output_hidden: false,
            beep_file: None,
            boop_file: None,
            repos: Vec::new(),
            hidden: Vec::new(),
            buttons: default_buttons(),
            favorites: Vec::new(),
            file_tree: true,
            compact: false,
            chips_interval_secs: default_chips_interval(),
            chips_github: true,
            chips_gitlab: true,
            chips_bitbucket: true,
            teach: false,
            taught: BTreeSet::new(),
        }
    }
}

impl Config {
    /// Parse a config file's content; missing keys take their defaults.
    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    /// Serialize for writing back to disk.
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    /// The user's own file for `sound`, if one is set.
    pub fn sound_file(&self, sound: Sound) -> Option<&PathBuf> {
        match sound {
            Sound::Beep => self.beep_file.as_ref(),
            Sound::Boop => self.boop_file.as_ref(),
        }
    }

    /// Set or take away the user's own file for `sound`.
    pub fn set_sound_file(&mut self, sound: Sound, file: Option<PathBuf>) {
        match sound {
            Sound::Beep => self.beep_file = file,
            Sound::Boop => self.boop_file = file,
        }
    }

    /// Concurrency clamped to at least one process.
    pub fn effective_concurrency(&self) -> usize {
        self.concurrency.max(1)
    }

    /// Fetch interval clamped to at least ten seconds.
    pub fn effective_fetch_interval_secs(&self) -> u64 {
        self.fetch_interval_secs.max(10)
    }

    /// The fetch cap: at least one fetch an hour.
    pub fn effective_fetch_cap(&self) -> usize {
        usize::try_from(self.fetch_cap_per_hour.max(1)).unwrap_or(usize::MAX)
    }

    /// The pause at the cap, at least a minute.
    pub fn effective_fetch_pause_mins(&self) -> u64 {
        self.fetch_pause_mins.max(1)
    }

    /// The chips are read at most once a minute.
    pub fn effective_chips_interval_secs(&self) -> u64 {
        self.chips_interval_secs.max(60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_survive_the_config_file() {
        let mut config = Config::default();
        config.favorites.push(Favorite {
            name: "ETL".into(),
            color: "teal".into(),
            emoji: Some("\u{1f680}".into()),
            repos: vec!["/x/etl-load".into()],
        });
        config.favorites.push(Favorite {
            name: "empty".into(),
            color: "red".into(),
            emoji: None,
            repos: vec![],
        });
        let text = config.to_toml().unwrap();
        assert!(text.contains("[[favorites]]"), "{text}");
        assert_eq!(Config::from_toml(&text).unwrap(), config);
        // Written by hand with the least there is.
        let by_hand = Config::from_toml("[[favorites]]\nname = \"a\"\ncolor = \"blue\"").unwrap();
        assert_eq!(by_hand.favorites[0].repos, Vec::<PathBuf>::new());
        assert_eq!(by_hand.favorites[0].emoji, None);
    }

    #[test]
    fn teach_mode_and_the_seen_actions_survive_the_config_file() {
        let fresh = Config::from_toml("").unwrap();
        assert!(!fresh.teach);
        assert!(fresh.taught.is_empty());
        let mut config = Config {
            teach: true,
            ..Config::default()
        };
        config
            .taught
            .extend(["fetch".to_owned(), "reset-hard".to_owned()]);
        config.favorites.push(Favorite {
            name: "ETL".into(),
            color: "teal".into(),
            emoji: None,
            repos: vec!["/x/etl-load".into()],
        });
        let text = config.to_toml().unwrap();
        assert_eq!(Config::from_toml(&text).unwrap(), config);
    }

    #[test]
    fn the_file_lists_are_a_tree_unless_the_file_says_flat() {
        assert!(Config::from_toml("").unwrap().file_tree);
        let config = Config {
            file_tree: false,
            ..Config::default()
        };
        let text = config.to_toml().unwrap();
        assert!(!Config::from_toml(&text).unwrap().file_tree);
    }

    #[test]
    fn the_board_is_cards_unless_the_file_says_compact() {
        assert!(!Config::from_toml("").unwrap().compact);
        let config = Config {
            compact: true,
            ..Config::default()
        };
        let text = config.to_toml().unwrap();
        assert!(Config::from_toml(&text).unwrap().compact);
    }

    #[test]
    fn hidden_repositories_survive_the_config_file() {
        let mut config = Config::default();
        config.repos.push("/x/shown".into());
        config.hidden.push("/x/hidden".into());
        config.favorites.push(Favorite {
            name: "a".into(),
            color: "red".into(),
            emoji: None,
            repos: vec!["/x/hidden".into()],
        });
        let text = config.to_toml().unwrap();
        assert_eq!(Config::from_toml(&text).unwrap(), config);
        assert!(Config::from_toml("").unwrap().hidden.is_empty());
    }

    #[test]
    fn sound_settings_survive_the_config_file() {
        let mut config = Config::from_toml("").unwrap();
        assert!(!config.sounds, "silent until switched on");
        assert!(!config.music, "no music until switched on");
        assert_eq!(config.music_volume, 40);
        config.music = true;
        config.music_volume = 15;
        assert!(config.music_off.is_empty(), "every theme plays at first");
        assert!(!config.to_toml().unwrap().contains("music_off"));
        config.music_off = vec!["Retro".to_owned()];
        let read = Config::from_toml(&config.to_toml().unwrap()).unwrap();
        assert_eq!(read.music_off, ["Retro"]);
        assert_eq!(config.sound_volume, 60);
        assert_eq!(config.sound_file(Sound::Beep), None);
        config.sounds = true;
        config.sound_volume = 35;
        config.set_sound_file(Sound::Boop, Some("/s/boop.ogg".into()));
        let text = config.to_toml().unwrap();
        assert!(!text.contains("beep_file"), "{text}");
        let back = Config::from_toml(&text).unwrap();
        assert_eq!(back, config);
        assert_eq!(
            back.sound_file(Sound::Boop),
            Some(&PathBuf::from("/s/boop.ogg"))
        );
        config.set_sound_file(Sound::Boop, None);
        config.set_sound_file(Sound::Beep, Some("/s/b.wav".into()));
        assert_eq!(
            (config.boop_file.as_ref(), config.beep_file.is_some()),
            (None, true)
        );
    }

    #[test]
    fn theme_is_stored_as_a_lowercase_word() {
        let mut config = Config::from_toml("theme = \"dark\"").unwrap();
        assert_eq!(config.theme, Theme::Dark);
        config.theme = Theme::Light;
        let text = config.to_toml().unwrap();
        assert!(text.contains("theme = \"light\""), "{text}");
        assert_eq!(Config::from_toml(&text).unwrap(), config);
        assert!(Config::from_toml("theme = \"pink\"").is_err());
        assert_eq!(
            Theme::ALL.map(Theme::label),
            ["System", "Light", "Dark", "Kawaii"]
        );
        assert_eq!(
            Config::from_toml("theme = \"kawaii\"").unwrap().theme,
            Theme::Kawaii
        );
    }

    #[test]
    fn hidden_output_panel_survives_the_config_file() {
        // A file of an older version has no such key: the panel is shown.
        let mut config = Config::from_toml("concurrency = 2\n").unwrap();
        assert!(!config.output_hidden);
        config.output_hidden = true;
        let back = Config::from_toml(&config.to_toml().unwrap()).unwrap();
        assert!(back.output_hidden);
        assert_eq!(back, config);
    }

    #[test]
    fn bitbucket_chips_are_on_unless_switched_off() {
        // A file of an older version has no such key: the chips are read.
        let mut config = Config::from_toml("concurrency = 2\n").unwrap();
        assert!(config.chips_bitbucket);
        config.chips_bitbucket = false;
        let back = Config::from_toml(&config.to_toml().unwrap()).unwrap();
        assert!(!back.chips_bitbucket);
    }

    #[test]
    fn empty_file_gives_defaults() {
        let config = Config::from_toml("").unwrap();
        assert_eq!(config, Config::default());
        assert_eq!(config.fetch_interval_secs, 120);
        assert!(config.autofetch);
        assert_eq!(config.fetch_cap_per_hour, 120);
        assert_eq!(config.fetch_pause_mins, 15);
        assert_eq!(config.concurrency, 4);
        assert_eq!(config.scan_depth, 2);
        assert!(config.auto_insert_single_match);
        assert_eq!(config.theme, Theme::System);
        assert_eq!(config.terminal, "");
        assert_eq!(
            config
                .buttons
                .iter()
                .map(|b| b.args.as_str())
                .collect::<Vec<_>>(),
            vec![
                "pull --ff-only",
                "pull --rebase",
                "push",
                "fetch --all --prune"
            ]
        );
    }

    #[test]
    fn round_trip() {
        let mut config = Config {
            repos: vec![PathBuf::from("/home/u/dev/a"), PathBuf::from("/x y/b")],
            concurrency: 7,
            ..Config::default()
        };
        config
            .buttons
            .push(ButtonDef::new("log", "log -5 --oneline"));
        let text = config.to_toml().unwrap();
        assert_eq!(Config::from_toml(&text).unwrap(), config);
    }

    #[test]
    fn hand_written_partial_file() {
        let text = r#"
            concurrency = 2
            repos = ["/a"]
            [[buttons]]
            label = "st"
            args = "status -sb"
        "#;
        let config = Config::from_toml(text).unwrap();
        assert_eq!(config.concurrency, 2);
        assert_eq!(config.buttons, vec![ButtonDef::new("st", "status -sb")]);
        assert_eq!(config.fetch_interval_secs, 120);
    }

    #[test]
    fn invalid_file_is_an_error() {
        assert!(Config::from_toml("concurrency = \"many\"").is_err());
    }

    #[test]
    fn clamps() {
        let config = Config {
            concurrency: 0,
            fetch_interval_secs: 1,
            ..Config::default()
        };
        assert_eq!(config.effective_concurrency(), 1);
        assert_eq!(config.effective_fetch_interval_secs(), 10);
        let config = Config {
            fetch_cap_per_hour: 0,
            fetch_pause_mins: 0,
            ..Config::default()
        };
        assert_eq!(config.effective_fetch_cap(), 1);
        assert_eq!(config.effective_fetch_pause_mins(), 1);
    }

    #[test]
    fn autofetch_settings_survive_the_config_file() {
        let config = Config {
            autofetch: false,
            fetch_cap_per_hour: 30,
            fetch_pause_mins: 5,
            ..Config::default()
        };
        let text = config.to_toml().unwrap();
        assert_eq!(Config::from_toml(&text).unwrap(), config);
    }
}
