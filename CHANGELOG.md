# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.9.0]

### Added
- **Amend into…** next to **Commit** in the Changed files panel puts what is staged into an older commit you then pick in the Commits tab (merges cannot be picked, the first commit can; Esc cancels), after offering to stage everything when nothing is staged; in the terminal `a` in the Files tab does the same, Enter picks and Esc cancels ([mgit-1063](https://github.com/paxel/multigit/issues/146)).
- Files and lines can be removed from a commit of the Commits tab, the newest and the first included (not from merges): a **remove** button on each file and folder row of the commit, and in its diff a click picks a line, Shift+click a range, and **Remove from commit** takes them out; they stay in the working tree as uncommitted changes, it is refused while a touched file has uncommitted changes, and a pushed commit warns about the force push first; in the terminal `x` in the commit pane, with Shift+arrows picking lines ([mgit-1064](https://github.com/paxel/multigit/issues/147)).
- A **Branches** tab in the repository view, between Files and Commits (window and terminal, where the tab keys are now `1` to `6`): the local branches with lazygit's arrows, green with an upstream, blue when more than one remote has the name and red without, the checked-out one first and marked `(dirty)`; the commits of the picked branch with the graph's lanes; and the remote branches of one remote, green when tracked and red when not, with `⚠` on the main branch and `♻` on what is merged into it on both sides; right-click menus rebase onto main, push, fast-forward, rebase onto, merge, check out, delete, set the upstream, rename (on the remote too) and copy a branch, pull and delete a remote branch, and the remote's name picks, adds and removes remotes ([mgit-1069](https://github.com/paxel/multigit/issues/153)).
- Tags from the right-click menus of commits (Commits, Graph, Branches) and branches, in the window and the terminal (`T`): set a lightweight or annotated tag and push it at once if wanted, push a tag, and delete it here, on the remote or both, after asking ([mgit-1070](https://github.com/paxel/multigit/issues/154)).
- **Teach mode** in Settings (window and terminal): before a built-in action (Fetch, Pull, Push, Stage, Commit, Reword, Drop, Amend into…, Remove from commit, Reset and the others) runs the first time, a box lists the git commands it runs, each with what it does, with Run and Cancel; an action that asks something asks first, each box shows once, and **Show all again** brings them back; card buttons and typed lines run as before ([mgit-1065](https://github.com/paxel/multigit/issues/148)).
- The Kawaii music has ten songs in every theme instead of five, so the same songs come back less often ([mgit-1067](https://github.com/paxel/multigit/issues/150)).

### Changed
- The background fetch runs every 2 minutes and only for the shown repositories' upstream remotes, at most 120 fetches an hour (then it pauses for 15 minutes), and the **Autofetch** button (terminal: Settings) switches it off ([mgit-1060](https://github.com/paxel/multigit/issues/143)).
- Each compact row takes exactly 3 lines: name, path and branch first, then the buttons split over two lines, the favorites in two thin rows with the PR and CI chips under them, status and last result, sync, and tag, remote and commit at the end; the columns line up over all rows, and text that does not fit is cut with "…" (hover shows it all, a click copies it all), so a long branch no longer pushes the buttons out of the window ([mgit-1061](https://github.com/paxel/multigit/issues/144)).
- The hover of a commit row in the Commits tab names its right-click menu (reword, drop, amend, meld, reset, revert), and the terminal's Commits tab names `W reword`, `D drop` and `F fixup` at the end of its hint line, while the branch can be rewritten ([mgit-1062](https://github.com/paxel/multigit/issues/145)).
- The Kawaii music no longer fades out at the end of a song, and in every break between two songs of one theme the drums and bass keep playing at the next song's tempo under the break's own sound, so the beat never stops; the breaks that lead into another theme stay as they were ([mgit-1066](https://github.com/paxel/multigit/issues/149)).

### Fixed
- In the terminal's repository view, a click on a key hint or a tab at the top takes the keys back from the right pane before it acts, so the keys go to the list again ([mgit-1068](https://github.com/paxel/multigit/issues/151)).

### Security
- serde_json 1.0.154 → 1.0.157, fixing RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659.

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
