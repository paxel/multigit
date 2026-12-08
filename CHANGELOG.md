# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.9.0]

### Changed
- The background fetch runs every 2 minutes and only for the shown repositories' upstream remotes, at most 120 fetches an hour (then it pauses for 15 minutes), and the **Autofetch** button (terminal: Settings) switches it off ([mgit-1060](https://github.com/paxel/multigit/issues/143)).

### Fixed
- In the terminal's repository view, a click on a key hint or a tab at the top takes the keys back from the right pane before it acts, so the keys go to the list again ([mgit-1068](https://github.com/paxel/multigit/issues/151)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
