# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [1.0.0]

### Added
- A **Branches** tab in the repository view, between Files and Commits (window and terminal, where the tab keys are now `1` to `6`): the local branches with lazygit's arrows, green with an upstream, blue when more than one remote has the name and red without, the checked-out one first and marked `(dirty)`; the commits of the picked branch with the graph's lanes; and the remote branches of one remote, green when tracked and red when not, with `⚠` on the main branch and `♻` on what is merged into it on both sides; right-click menus rebase onto main, push, fast-forward, rebase onto, merge, check out, delete, set the upstream, rename (on the remote too) and copy a branch, pull and delete a remote branch, and the remote's name picks, adds and removes remotes ([mgit-1069](https://github.com/paxel/multigit/issues/153)).
- Tags from the right-click menus of commits (Commits, Graph, Branches) and branches, in the window and the terminal (`T`): set a lightweight or annotated tag and push it at once if wanted, push a tag, and delete it here, on the remote or both, after asking ([mgit-1070](https://github.com/paxel/multigit/issues/154)).
- A pull request chip for repositories on bitbucket.org, read through Atlassian's `twg` and lit by the branch's newest pipeline or else the review, with a Settings switch in the window and the terminal ([mgit-1084](https://github.com/paxel/multigit/issues/168)).

### Changed
- On GitHub a branch whose pull request is merged shows `merged #12` instead of its upstream, before the remote branch is pruned; a click goes back to main and deletes the branch with `branch -D` when its tip is the pull request's last commit, squash merges included, and the gone filter counts it ([mgit-1083](https://github.com/paxel/multigit/issues/167)).

### Fixed
- `config.toml` changed outside while multigit runs is read again and taken over, added and removed repositories included, instead of being overwritten by the next save ([mgit-1082](https://github.com/paxel/multigit/issues/166)).
- `multigit --version` prints the version and `--help` the usage instead of opening a window; an unknown argument is refused with the usage ([mgit-1081](https://github.com/paxel/multigit/issues/165)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
