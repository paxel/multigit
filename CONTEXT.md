# Context

**Board**: the main screen, one entry per repository; in the window as cards or compact
rows, in the terminal as a table.

**Card**: one repository on the board: its branch, tags, commit, working tree, upstream,
remote, chips and the result of the last command. **Row**: the same in the compact layout
and in the terminal.

**Mark**: a repository picked for the next command; buttons and the command line run in
every marked repository at once.

**Card button**: a button the user defines with a label and git arguments; it runs in the
card's repository, or in all marked ones.

**Favorite**: a named group of repositories; picking it shows only those.

**Upstream state**: what the branch's upstream says: ahead/behind counts, `no upstream`
(never published), `upstream gone` (the remote branch was deleted) or, read from a merged
pull request on GitHub, `merged #12`.

**Publish**: pushing a branch that has no upstream and setting it (`push -u`).

**Back to main**: leaving a branch whose upstream is gone or whose pull request is merged:
switch to the main branch, pull fast-forward only, delete the branch that was left.

**Main branch**: the default branch of the remote, what `origin/HEAD` names.

**Chip**: a small status lamp on a card read from the user's own `gh`, `glab` or `twg`: a
pull request, its checks, its review. multigit keeps no token.

**Repository view**: the full view of one repository over the board, with its tabs Files,
Branches, Commits, Graph, Stash and Reflog, a list on the left and the picked entry on the
right.

**Output panel**: the log of every command multigit ran, with git's output, per run and per
repository.

**Command line**: a field for git arguments or shell lines that run in the marked
repositories.

**Teach mode**: a setting that shows, before a built-in action runs, the git commands it
will run and what each does. **Lesson**: one such action with its explanation.

**Stopped operation**: a rebase, merge, revert, cherry-pick or `am` that waits for the user;
it offers Continue, Skip and Abort.

**Frontend**: the window (egui) or the terminal (ratatui); both drive the same core.

**Kawaii**: the playful theme with its pastels, critters, sounds and music.
