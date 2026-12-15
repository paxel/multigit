# Older changes

Released versions of multigit before the current one. The current version is in [CHANGELOG.md](CHANGELOG.md).

## [1.1.0] - 2026-12-12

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

## [1.0.0] - 2026-12-11

### Added
- A **Branches** tab in the repository view, between Files and Commits (window and terminal, where the tab keys are now `1` to `6`): the local branches with lazygit's arrows, green with an upstream, blue when more than one remote has the name and red without, the checked-out one first and marked `(dirty)`; the commits of the picked branch with the graph's lanes; and the remote branches of one remote, green when tracked and red when not, with `⚠` on the main branch and `♻` on what is merged into it on both sides; right-click menus rebase onto main, push, fast-forward, rebase onto, merge, check out, delete, set the upstream, rename (on the remote too) and copy a branch, pull and delete a remote branch, and the remote's name picks, adds and removes remotes ([mgit-1069](https://github.com/paxel/multigit/issues/153)).
- Tags from the right-click menus of commits (Commits, Graph, Branches) and branches, in the window and the terminal (`T`): set a lightweight or annotated tag and push it at once if wanted, push a tag, and delete it here, on the remote or both, after asking ([mgit-1070](https://github.com/paxel/multigit/issues/154)).
- A pull request chip for repositories on bitbucket.org, read through Atlassian's `twg` and lit by the branch's newest pipeline or else the review, with a Settings switch in the window and the terminal ([mgit-1084](https://github.com/paxel/multigit/issues/168)).

### Changed
- On GitHub a branch whose pull request is merged shows `merged #12` instead of its upstream, before the remote branch is pruned; a click goes back to main and deletes the branch with `branch -D` when its tip is the pull request's last commit, squash merges included, and the gone filter counts it ([mgit-1083](https://github.com/paxel/multigit/issues/167)).

### Fixed
- `config.toml` changed outside while multigit runs is read again and taken over, added and removed repositories included, instead of being overwritten by the next save ([mgit-1082](https://github.com/paxel/multigit/issues/166)).
- `multigit --version` prints the version and `--help` the usage instead of opening a window; an unknown argument is refused with the usage ([mgit-1081](https://github.com/paxel/multigit/issues/165)).

## [0.9.0] - 2026-12-10

### Added
- **Amend into…** next to **Commit** in the Changed files panel puts what is staged into an older commit you then pick in the Commits tab (merges cannot be picked, the first commit can; Esc cancels), after offering to stage everything when nothing is staged; in the terminal `a` in the Files tab does the same, Enter picks and Esc cancels ([mgit-1063](https://github.com/paxel/multigit/issues/146)).
- Files and lines can be removed from a commit of the Commits tab, the newest and the first included (not from merges): a **remove** button on each file and folder row of the commit, and in its diff a click picks a line, Shift+click a range, and **Remove from commit** takes them out; they stay in the working tree as uncommitted changes, it is refused while a touched file has uncommitted changes, and a pushed commit warns about the force push first; in the terminal `x` in the commit pane, with Shift+arrows picking lines ([mgit-1064](https://github.com/paxel/multigit/issues/147)).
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

## [0.8.0] - 2026-12-04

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

## [0.7.0] - 2026-11-28

### Added

- The file lists of the repository view switch between a tree of folders and a flat list of paths, with the Tree button of a list or `` ` `` in the terminal; the choice is saved, and the files of a commit fold by folder too ([mgit-1026](https://github.com/paxel/multigit/issues/101)).
- The Files tab of the repository view stages, unstages and discards files and folders: a checkbox and a right-click menu in the window, Space, `d` and a right click in the terminal; each file shows its staged and unstaged letters in the colors lazygit uses, and a discard asks first ([mgit-1027](https://github.com/paxel/multigit/issues/102)).
- Commit what is staged from the Files tab with the Commit button or `c`: one box whose first line is the subject, Ctrl+Enter (Ctrl+S in the terminal) or Enter three times at the end commits, the empty line before the body is added, nothing staged offers to stage everything, and git's error stays in the box ([mgit-1030](https://github.com/paxel/multigit/issues/105)).
- The commit box starts with the ticket key of the branch, or of the last commit, written the way the last commit wrote it, or as `[KEY] ` ([mgit-1031](https://github.com/paxel/multigit/issues/106)).
- A file or folder of the Files tab is stashed from its menu, untracked files too, with a message; the new Stash tab (`4`) lists the stashes with their changes and applies, pops or drops one (Space, `P`, `d` in the terminal), and a drop asks first ([mgit-1028](https://github.com/paxel/multigit/issues/103)).
- "Edit" on a file of the repository view (`e` in the terminal) opens its copy in the working tree in the editor command of the settings, or the system's default program; the terminal hands itself to `$VISUAL` or `$EDITOR` until the editor ends ([mgit-1029](https://github.com/paxel/multigit/issues/104)).
- The Reflog tab (`5`) of the repository view lists where HEAD has been, each step with its commit, what moved HEAD there and its message; a picked step shows its commit ([mgit-1034](https://github.com/paxel/multigit/issues/109)).
- A row of the Graph tab checks out one of its branches or its commit from its right-click menu (`o` in the terminal); a remote branch gets its local tracking branch, local changes in the way can be stashed first, and the view says when HEAD is detached ([mgit-1033](https://github.com/paxel/multigit/issues/108)).
- "Apply to repositories…" on a commit of the Commits, Graph or Reflog tab (`a` in the terminal) takes it to the board, where the repositories it goes to are marked; Apply makes it a commit there with the same message and author, and where it does not apply the repository stays as it was and the output says why ([mgit-1032](https://github.com/paxel/multigit/issues/107)).
- A card on GitHub or GitLab shows chips for the pull request of its branch and the CI runs of the branch's newest commit, green, orange or red, read through `gh` or `glab` every 5 minutes, after a push and after a fetch with news; a click opens the page, and the terminal shows them in the detail strip with their links in the row's menu ([mgit-1037](https://github.com/paxel/multigit/issues/112)).

### Changed

- The fold triangles of the repository view in the window have three equal sides instead of a stretched shape ([mgit-1025](https://github.com/paxel/multigit/issues/100)).
- The toolbar has a Mark group and a Filter group: a mark button marks the shown cards that fit and no longer stays pressed or turns round on a second click, a right click (Alt with the key in the terminal) marks the others; the filter buttons all, dirty, behind and ahead work like radio buttons and each shows how many cards it would show ([mgit-1035](https://github.com/paxel/multigit/issues/110)).
- The dirty, behind and ahead filters mark the cards they show and unmark the ones they hide; a card that comes onto the board later is marked, one that leaves loses its mark ([mgit-1036](https://github.com/paxel/multigit/issues/111)).

## [0.6.0] - 2026-11-26

### Added

- On Windows the config is kept in `%APPDATA%\multigit` and the history in `%LOCALAPPDATA%\multigit` ([mgit-1015](https://github.com/paxel/multigit/issues/89)).
- On Windows `!` lines and the terminal board's shell run in PowerShell when `SHELL` is not set: `pwsh`, or `powershell` without PowerShell 7 ([mgit-1016](https://github.com/paxel/multigit/issues/90)).
- On Windows the terminal button opens Windows Terminal in the repository, or a PowerShell console without it ([mgit-1017](https://github.com/paxel/multigit/issues/91)).
- On Windows files and links open with their default program ([mgit-1018](https://github.com/paxel/multigit/issues/92)).
- On Windows sounds and the Kawaii music play through `ffplay` when installed, otherwise through PowerShell ([mgit-1019](https://github.com/paxel/multigit/issues/93)).
- `multigit-tui` starts the terminal board, as `multigit --tui` does; on Windows it is the way to start it, and `multigit.exe` opens no console window there ([mgit-1020](https://github.com/paxel/multigit/issues/94)).
- The Windows programs carry the multigit icon, for the Start menu and the taskbar ([mgit-1021](https://github.com/paxel/multigit/issues/95)).
- Every release has a Windows zip, `multigit-<version>-x86_64-windows.zip`, with `multigit.exe` and `multigit-tui.exe` ([mgit-1023](https://github.com/paxel/multigit/issues/97)).
- multigit can be installed on Windows with Scoop, from the `paxel/scoop-bucket` bucket, with a Start menu entry ([mgit-1024](https://github.com/paxel/multigit/issues/98)).

## [0.5.0] - 2026-11-26

### Added

- `multigit --tui` runs the board in a terminal, for a machine without a display: a table with one row per repository, the whole card of the selected row under it, and statuses and fetches as in the window; no sounds and no music there ([mgit-1001](https://github.com/paxel/multigit/issues/72)).
- In the terminal, `space` and a click mark rows, `a` `d` `b` `p` work like the mark buttons, `D` `B` `P` show only the dirty, behind or ahead rows, `/` filters by name and `s` sorts ([mgit-1002](https://github.com/paxel/multigit/issues/73)).
- The terminal has the command line with Tab completion, history, Ctrl+R and the grey suggestion, and asks before shell lines and destructive commands ([mgit-1003](https://github.com/paxel/multigit/issues/74)).
- The terminal shows the output of the last commands, a section per repository that folds, and opens it in `$PAGER` ([mgit-1004](https://github.com/paxel/multigit/issues/75)).
- In the terminal `1` to `9` run the card buttons, `m` runs one on all marked rows, and `t` opens `$SHELL` in the row's folder ([mgit-1005](https://github.com/paxel/multigit/issues/76)).
- The row's menu in the terminal (`x` or a right click) copies the card's texts to the clipboard of the terminal, also over SSH (OSC 52) ([mgit-1006](https://github.com/paxel/multigit/issues/77)).
- The row's menu in the terminal switches to a branch or a tag, creates a branch and changes the remote the branch tracks ([mgit-1007](https://github.com/paxel/multigit/issues/78)).
- Favorites in the terminal: a line of favorites over the table, `f` to show, edit, fill or delete one, and the row's menu to add rows to one or make a new one ([mgit-1008](https://github.com/paxel/multigit/issues/79)).
- In the terminal `+` adds a typed folder (Tab completes it), and the row's menu hides a repository or takes it off the board ([mgit-1009](https://github.com/paxel/multigit/issues/80)).
- The repository view in the terminal (Enter or a double click), with the Files tab, Back and Forward, Refresh and copying the whole right side ([mgit-1010](https://github.com/paxel/multigit/issues/81)).
- The Commits tab of the repository view in the terminal, with the commit's values to copy, its parents to go to and its files to unfold ([mgit-1011](https://github.com/paxel/multigit/issues/82)).
- The Graph tab of the repository view in the terminal, drawn with line characters ([mgit-1012](https://github.com/paxel/multigit/issues/83)).
- Settings and About in the terminal (`S`): the values, the card buttons and the hidden repositories; a link is copied, as there is no browser ([mgit-1013](https://github.com/paxel/multigit/issues/84)).
- The Kawaii theme in the terminal: pastel colors, bunnies and cats in text in front of the rows, and hearts and stars from a row whose command ended well ([mgit-1014](https://github.com/paxel/multigit/issues/85)).

### Security

- The `url` crate is updated to 2.5.9, which fixes a stack overflow on nested `blob:` URLs (RUSTSEC-2026-0592).

## [0.4.0] - 2026-11-14

### Added

- The Kawaii music has five themes, each with its own instruments, songs and breaks: Japanese traditional lofi, retro gaming lofi, Babymetal-style lofi, Cajun porch lofi (a banjo, a fiddle, a washtub bass, a washboard, a jaw harp) and trip-hop lofi (a theremin over a slow beat on a crackling record, with bombs and a call far away). After each song it stays in the theme or, one time in four, changes to another with a longer break between the two; among those breaks are a modem dialling in and a record scratch.
- Every theme of the Kawaii music has a motto: one short phrase that returns in about every second song and in one of the theme's long breaks, always the same notes, in the key of the song.
- Settings has a checkbox for each theme of the Kawaii music: only the checked themes play, and with a single one checked the music never leaves it.
- Bunnies and cats live on the cards in the Kawaii theme. They blink, wiggle their ears, hop from card to card and sleep while nothing happens; they look up at a new remote commit, dance for a local one, let their ears hang over a failed fetch, look at the pointer and jump with a heart when clicked.
- In the Kawaii theme a card throws a burst of hearts and stars when a command on it ends well.
- Every card shows the remote its branch tracks, as a short URL with the protocol first (`ssh github.com/paxel/multigit`); a click copies the URL. A branch that pushes to another remote says so.
- A right click on a card's remote lists the remotes of the repository; picking one makes the branch track the branch of the same name there.
- A right click on a mark button of the toolbar (dirty, behind, ahead) shows only the cards that fit it, and the toolbar says so; a second right click, or one on "all", shows all again.
- A right click on text in the repository view (commit message, diff, file content) and on the output of a command opens a menu: `Copy` copies what is marked and leaves it marked, `Copy all` copies the whole text, the lines that are not on screen included.

### Changed

- The repository view has three tabs, Files, Commits and Graph, with Back and Forward through what was looked at. It opens on Files when the repository has changes and on Commits when it is clean.
- The Files tab of the repository view shows the changed files as a tree with folders that fold, each file once and colored by what happened to it since the last commit, staged or not. A picked file shows its content when it is new, what is gone when it was deleted, and its diff otherwise.
- The Commits tab of the repository view lists the history in compact rows (the author's initials in the author's color, short hash, the tags on the commit, title, age) and reads on when scrolled to its end. A picked commit shows its hash, author, date, parents, whole message and the branches and tags on it above the files it changed with the lines added and removed; a click on a parent goes to it, a click on the hash, the author, the mail address, the date or a name copies it, and a click on a file shows what the commit did to it.
- The Graph tab of the repository view draws all local and remote branches as a graph that shows only the commits that matter (branch tips, tags, merges, and where branches part) and folds the runs of commits between them into one row that unfolds on a click. Remote branches nobody has locally and that are older than 90 days are left out behind a line that shows them.
- The toolbar's mark buttons stay pressed like the station buttons of a radio: a second click on the pressed button marks the other cards instead, a click on another button releases it. "none" is gone: it is the second click on "all".
- The Kawaii music plays songs of about a minute, each with two themes of its own, that vary each time they play, with short and long breaks between them, instead of ten short passages.

### Fixed

- The volume of the Kawaii music changes as soon as the slider is let go, not only after the music was switched off and on.
- The app starts with the output panel as it was left: hidden stays hidden.
- (+) on a folder no longer adds folders whose `.git` is empty or incomplete, like a repository copied without its content.

## [0.3.0] - 2026-11-12

### Added

- Kawaii music, switched on in Settings: lofi beats made by multigit itself play while the Kawaii theme is on.
- Sounds, switched on in Settings: a beep when a remote commit appears on a card, a boop when a local one does. Volume and a sound file of your own per sound can be set.
- Read-only repository view: a double click on a card, or "Open" in its right-click menu, shows the repository's changed files, last commits and branches, and the diff of a picked file or commit.
- "Hide" in a card's right-click menu takes the card off the board but remembers the repository, so adding its parent folder again does not bring it back. Settings lists the hidden repositories and unhides them.
- "ahead" beside the toolbar's mark buttons marks the repositories with unpushed commits, and "ahead first" is a sort key.

### Changed

- Cards are removed with "Remove from board" in the card's right-click menu, for all marked cards at once when the card is marked; the × on the card and the toolbar's "Remove marked" are gone.
- A card shows its favorites as chips under its name, each in the favorite's color with its emoji and name, instead of stripes at the left edge and emojis before the name. A click on a chip shows only that favorite's cards.
- The Sort button opens a list of the sort keys instead of stepping to the next one with every click.

### Fixed

- The tooltip of a card's commit line shows the commit message once, not twice.

## [0.2.0] - 2026-11-11

### Added

- Favorites: named groups of repositories with a color and an emoji. Each has a toolbar button that shows only its cards; cards and favorite buttons have right-click menus to fill and change them.
- About page, opened from Settings: version, links to the source code, the issue tracker, a mail to the developer and the donation page, and the licences of the crates in multigit.
- Filter field in the toolbar: only cards whose folder name contains the text are shown; hidden cards are skipped by commands, marking and "Remove marked".
- Commit line on the card: short hash and subject of the checked-out commit; a click copies the full hash.
- Right-click menu on a card's branch: switch to a local or remote branch of that repository, or create a new branch.
- Right-click menu on a card's tag line: switch that repository to one of its tags.
- Terminal button on every card: opens a terminal window in that repository; the terminal command can be set in Settings.
- "Open in editor" on a command and on each repository's section of the output panel opens that output as a text file.
- "Output" button beside the command line hides the output panel completely and shows it again; while hidden it marks a running, succeeded or failed command.
- Theme setting: System, Light, Dark or Kawaii. Kawaii is round, pastel and animated; without focus it stands still, except for five seconds after a repository changed.
- Sort button in the toolbar: orders the cards by name, path, branch, tag, dirty first or behind first.

### Changed

- A click on a card copies only names: the folder name, the branch name or sha, and the tag. A click on any other text marks the card.
- Every card shows the folders above the repository under its name; a click on that line copies the repository's full path.
- A failed background fetch takes one line on the card, `Error: …`; a click on it copies everything git printed and removes the line until a fetch fails again.
- The tag line lists every tag of the tagged commit, not only one.
- The status refresh of a repository that did not change runs one git process instead of several; a branch or tag made outside multigit shows within a minute.

### Fixed

- A background fetch that fails in part shows git's error line on the card, not the first line git printed.

### Security

- The automatic status refresh and background fetch do not run programs named in a repository's own configuration: `core.fsmonitor`, hooks, `ext::` remotes and the `uploadpack` of non-SSH remotes.

## [0.1.0] - 2026-11-11

### Added

- Board of repository cards showing branch, nearest reachable tag, staged/modified/untracked/conflict counts, rebase or merge state, and unpushed/unpulled commits.
- Status refresh of all cards every 10 seconds and a background `git fetch --all --prune` every minute (configurable).
- (+) adds a repository, or every repository up to two folder levels below a chosen folder; × and "Remove marked" take cards off the board without touching files.
- Card buttons, by default `pull --ff-only`, `pull --rebase`, `push` and `fetch --all --prune`, editable in Settings with presets.
- Marking cards (a click on the card's empty space, or all / none / dirty / behind) and running toolbar buttons on all marked repositories.
- Command line for any git command on the marked repositories (a typed leading `git` is ignored), with Tab completion of subcommands, options, branches, remotes, tags and files, and a clickable suggestion popup.
- Shell lines: a command line or button starting with `!` runs through the login shell in each repository, after a confirmation.
- A click on any text of a card copies it to the clipboard.
- Command history with inline suggestions, filtered Up/Down and Ctrl+R fuzzy search, kept across restarts.
- Output panel with one section per repository and exit code for the last 50 commands.
- Confirmation before destructive commands (such as `reset --hard` or `push --force`) run in more than one repository.
- git runs without prompts, pager or editor; commands that need an editor fail with a clear message and failed logins show as "auth failed" on the card.
- Application menu entry and icon on Linux, registered on every start and by the release tarball's `install.sh`.
- macOS support: releases include `multigit.app` as a universal (Apple silicon and Intel) zip.
- Homebrew install from `paxel/tap`: a formula for Linux and a cask for macOS.
