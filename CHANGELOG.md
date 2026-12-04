# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.8.0]

### Added
- The **Rows** button next to **Sort** shows the window's board as compact rows with aligned columns instead of cards; the choice is saved ([mgit-1039](https://github.com/paxel/multigit/issues/119)).
- An `x` in the board's filter field clears the filter text with one click, in the window and in the terminal ([mgit-1041](https://github.com/paxel/multigit/issues/121)).
- In the Kawaii theme the bunnies and cats sit in the compact rows too, in the empty room of a column ([mgit-1040](https://github.com/paxel/multigit/issues/120)).
- In the terminal, everything on the board that names a key can be clicked, and a click on a column heading sorts by it ([mgit-1043](https://github.com/paxel/multigit/issues/123)).
- In the terminal's repository view, the tabs, the keys named on top, a commit's files, parents and values and every row's menu take clicks ([mgit-1044](https://github.com/paxel/multigit/issues/124)).
- In the terminal, Settings and About take the mouse: a click selects a row or does what it offers, and the wheel moves the cursor ([mgit-1045](https://github.com/paxel/multigit/issues/125)).
- **Amend…** in the menu of the newest commit (terminal: `A`) adds what is staged to it, changes its message, or both ([mgit-1046](https://github.com/paxel/multigit/issues/126)).
- A stopped rebase, merge, revert, cherry-pick or `am` is continued, skipped or aborted from the repository view, and a conflicted file solved one way ([mgit-1049](https://github.com/paxel/multigit/issues/129)).
- **Reset to here** in a commit's menu (terminal: `R`) resets the branch to it, soft, mixed or hard; hard asks first ([mgit-1048](https://github.com/paxel/multigit/issues/128)).
- **Revert** in the menu of a commit in the Commits tab (terminal: `V`) adds a commit that undoes it ([mgit-1047](https://github.com/paxel/multigit/issues/127)).
- **Reword…** and **Drop…** in the menu of a commit in the Commits tab (terminal: `W`, `D`) change its message or remove it ([mgit-1050](https://github.com/paxel/multigit/issues/130)).
- **Fixup into parent…** in a commit's menu (terminal: `F`) melds it into its parent and asks which message to keep ([mgit-1051](https://github.com/paxel/multigit/issues/131)).
- **Amend with staged** in a commit's menu (terminal: `M`) puts what is staged into that commit; its message stays ([mgit-1052](https://github.com/paxel/multigit/issues/132)).
- The repository view has the repository's card buttons: on its top line in the window, behind `m` in the terminal ([mgit-1054](https://github.com/paxel/multigit/issues/134)).
- The repository view fetches, pulls and pushes (terminal: `f`, `u`, `U`); Pull asks when both sides moved, Push force-pushes after asking ([mgit-1053](https://github.com/paxel/multigit/issues/133)).
- A click on `no upstream` on a card or row publishes the branch: pushes it and sets its upstream (terminal keys: `x`, **Publish**) ([mgit-1057](https://github.com/paxel/multigit/issues/137)).
- A click on `upstream gone` switches to the main branch, pulls and deletes the merged branch (terminal keys: `x`, **Back to main**) ([mgit-1058](https://github.com/paxel/multigit/issues/138)).
- Marks and filters **New** (no upstream) and **Gone** (terminal: `n`, `u`, `N`, `U`); **Publish** and **Back to main** run on all marked repositories ([mgit-1059](https://github.com/paxel/multigit/issues/139)).

### Changed
- In the terminal, the command line, the filter or the output panel stays bright while it has the keys; everything else is dimmed ([mgit-1056](https://github.com/paxel/multigit/issues/136)).

### Fixed
- In the terminal, a click no longer passes through an open dialog or the help, and the dialogs' keys can be clicked ([mgit-1042](https://github.com/paxel/multigit/issues/122)).
- The window's Graph tab draws its lines unbroken from commit to commit, without gaps between the rows ([mgit-1055](https://github.com/paxel/multigit/issues/135)).

### Internal
- egui and eframe 0.35 → 0.37.0, egui_kittest and epaint_default_fonts 0.35 → 0.37.0, rfd 0.17.2 → 0.18.0, symphonia 0.5.5 → 0.6.1, toml 0.9.12 → 1.2.3 ([mgit-1038](https://github.com/paxel/multigit/issues/115)).
- wgpu 29 → 30 and the other indirect crates to their newest compatible releases; the licence list of the About page regenerated ([mgit-1038](https://github.com/paxel/multigit/issues/115)).
- Workflow actions: SonarSource/sonarqube-scan-action v8.5.0 → v8.5.1, github/codeql-action v4.39.4 → v4.39.5 ([mgit-1038](https://github.com/paxel/multigit/issues/115)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
