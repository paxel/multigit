# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [1.1.0]

### Added

- In the terminal, `/` in the `?` help filters its lines by the typed text ([mgit-1086](https://github.com/paxel/multigit/issues/171)).
- In the Branches tab, a click on `(dirty)` after the checked-out branch goes to the Files tab ([mgit-1092](https://github.com/paxel/multigit/issues/177)).
- In the Commits tab's right pane a mouse drag selects text and copies it on release, Shift+arrows select whole lines in the terminal, `y` copies the selection or the whole pane, and the terminal's right click offers Copy ([mgit-1097](https://github.com/paxel/multigit/issues/182)).
- The Branches tab's commit pane selects and copies text the same way: a drag copies on release, Shift+arrows select lines in the terminal, `y` copies, and the terminal's right click offers Copy ([mgit-1096](https://github.com/paxel/multigit/issues/181)).
- The Files tab's right pane shows the picked file's Unstaged and Staged changes as two diffs, where Space stages or unstages the selected lines or the hunk, `d` discards them after asking, a right click offers these with Copy and Edit, and text is selected and copied as in the Commits tab ([mgit-1091](https://github.com/paxel/multigit/issues/176)).

### Changed

- In the terminal, `?` shows only the keys of the board, or of the repository view and its open tab ([mgit-1085](https://github.com/paxel/multigit/issues/170)).
- The repository view opens on Branches when the repository has no local changes, instead of Commits ([mgit-1087](https://github.com/paxel/multigit/issues/172)).
- A click on a folder of the Files tree selects it; a click on its arrow or a double click folds it ([mgit-1089](https://github.com/paxel/multigit/issues/174)).
- In the terminal's Branches tab, space checks out the branch under the cursor; the row's menu moved to `x` and the right click ([mgit-1088](https://github.com/paxel/multigit/issues/173)).
- In the terminal, the repository view's tab line starts with `[back(esc)]`, `[<]` and `[>]`: `<` and `>` step through what was looked at instead of `[` and `]`, and Esc goes straight back to the board once nothing is open on top ([mgit-1090](https://github.com/paxel/multigit/issues/175)).
- In the Branches tab the right column is split: the remote branches stay on its top third and the picked commit shows on the bottom two thirds, instead of taking the remote branches' place ([mgit-1094](https://github.com/paxel/multigit/issues/179)).
- In the Branches tab a commit's menu (right click, and `x` in the terminal) is the full commit menu of the Commits tab instead of only its tags ([mgit-1093](https://github.com/paxel/multigit/issues/178)).
- Going to a parent of a commit in Branches and Commits moves the list's mark to it, `p` goes straight to a single parent (only a merge lists its parents), and a parent the list does not hold is marked in the Graph tab ([mgit-1095](https://github.com/paxel/multigit/issues/180)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
