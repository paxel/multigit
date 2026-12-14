# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [1.2.0]

### Added

- In the Branches tab the checked-out branch can be fast-forwarded from its menu too, and `f` fast-forwards the local branch under the cursor, in the window and the terminal ([mgit-1100](https://github.com/paxel/multigit/issues/186)).
- In the Branches tab `R` renames the local branch under the cursor, in the window and the terminal ([mgit-1102](https://github.com/paxel/multigit/issues/188)).
- In the Branches tab `d` deletes the branch or tag under the cursor: a local branch here, a remote one on its remote after asking, a tag here or on the remote after asking, in the window and the terminal ([mgit-1101](https://github.com/paxel/multigit/issues/187)).
- The Branches tab's Local and Remote columns switch to tags with a "Branches | Tags" toggle or `t`: the tags here, and the tags the remote has as it answers `git ls-remote`, each with a menu to push, delete, check out detached and copy, and picked like a branch to show their commits ([mgit-1099](https://github.com/paxel/multigit/issues/185)).
- Settings take a regular expression and a template for new commit messages: the commit box starts with the template, `{id}` replaced by what the expression finds in the branch name, and empty when it finds nothing; without them the box starts as before ([mgit-1103](https://github.com/paxel/multigit/issues/189)).
- In the commit box Shift+Up and Shift+Down step through the messages of the last 100 commits of the checked-out branch; past the newest, the typed text comes back, in the window and the terminal ([mgit-1104](https://github.com/paxel/multigit/issues/190)).

### Changed

- In the terminal's Branches tab `f` fast-forwards the local branch under the cursor instead of fetching, and the head line says `f fast-forward` there ([mgit-1100](https://github.com/paxel/multigit/issues/186)).

### Fixed

- In the Branches tab a local branch whose remote branch was deleted turns red, like one without upstream, instead of staying green ([mgit-1098](https://github.com/paxel/multigit/issues/184)).

---

Historical changes have been moved to [OLDER_CHANGES.md](OLDER_CHANGES.md).
