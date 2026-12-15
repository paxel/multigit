# multigit

[![CI](https://github.com/paxel/multigit/actions/workflows/ci.yml/badge.svg?branch=summer)](https://github.com/paxel/multigit/actions/workflows/ci.yml)
[![Security](https://github.com/paxel/multigit/actions/workflows/security.yml/badge.svg?branch=summer)](https://github.com/paxel/multigit/actions/workflows/security.yml)
[![CodeQL](https://github.com/paxel/multigit/actions/workflows/codeql.yml/badge.svg?branch=summer)](https://github.com/paxel/multigit/actions/workflows/codeql.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/paxel/multigit/badge)](https://scorecard.dev/viewer/?uri=github.com/paxel/multigit)
[![Quality Gate Status](https://sonarcloud.io/api/project_badges/measure?project=paxel_multigit&metric=alert_status)](https://sonarcloud.io/summary/new_code?id=paxel_multigit)
[![Coverage](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fpaxel%2Fmultigit%2Fsummer%2F.github%2Fbadges%2Fcoverage-rust.json)](coverage-floors.toml)
[![Fuzz](https://github.com/paxel/multigit/actions/workflows/fuzz.yml/badge.svg?branch=summer)](https://github.com/paxel/multigit/actions/workflows/fuzz.yml)
[![Release](https://img.shields.io/github/v/release/paxel/multigit)](https://github.com/paxel/multigit/releases)
[![License](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
[![panic-free](https://img.shields.io/badge/panic--free-linted-success)](Cargo.toml)
[![unsafe](https://img.shields.io/badge/unsafe-forbidden-success)](Cargo.toml)
[![platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20macOS%20%7C%20Windows-informational)](https://github.com/paxel/multigit/releases)

<img src="assets/kawaii.png" alt="you want it" align="center">
<img src="assets/multigit.svg" alt="multigit icon" width="96" align="right">

A desktop dashboard for many git repositories, for Linux and macOS. Every
repository is a card that shows where it stands; buttons and a command line run
git in one or many repositories at once.

## The board

Each card shows:

- the folder name, and under it the folders above it (as many as fit; the
  full path is in the tooltip)
- the branch, or `detached @ <sha>`
- the nearest tag reachable from the checked-out commit (lightweight tags
  included) and every other tag on the same commit, highest version first,
  or `no tag`
- the checked-out commit: short hash and subject
- the working tree: `clean`, or `+staged ~modified ?untracked !conflicts`
- `rebasing`, `merging`, `reverting`, `cherry-picking` or `applying` (for
  `git am`) while one is in progress
- the remote the branch tracks, as a short URL with the protocol first
  (`ssh github.com/paxel/multigit`; a click copies the URL as git has it),
  and `push:` with the name of the remote the branch pushes to when that is
  another one; a right click lists the remotes, and picking one makes the
  branch track the branch of the same name there
- unpushed and unpulled commits, `no upstream`, or `upstream gone`; a click
  on `no upstream` publishes the branch: it is pushed and its upstream set
  (`push -u <remote> HEAD`), on `origin`, else on the only remote, and with
  several remotes and no `origin` a menu of the remotes asks. The output
  goes to the output panel. The text takes no click when no branch is
  checked out, the branch has no commit, the repository has no remote or an
  operation is stopped. A click on `upstream gone` (the pull request was
  merged and the remote branch deleted) takes the repository back to main:
  it switches to the main branch, pulls fast-forward only and deletes the
  branch that was left when git sees it as merged (`branch -d`); a branch
  git does not see as merged, a squashed one for example, stays, and the
  output panel names it. The main branch is the default branch of the
  remote (what `origin/HEAD` names); a clone that does not know it asks the
  remote once (`remote set-head <remote> --auto`). On GitHub a merged pull
  request of the branch shows as `merged #12` instead, before any fetch
  prunes the remote branch, and its click goes back to main the same way;
  when the branch's tip is the pull request's last commit, the branch is
  deleted with `branch -D`, a squashed one too, and when it has commits
  after that, it is only deleted when git sees it as merged and the output
  panel says why. When local changes stop
  the switch, multigit offers to stash them and switch, as a checkout in
  the Graph tab does. A pull that cannot fast-forward stops there with what
  git says. The text takes no click on the main branch itself or while an
  operation is stopped
- the result of the last command run on it
- a failed background fetch as one red line (`Error: auth failed`, for
  example); a click on it copies everything git printed and takes the line
  off the card until a fetch fails again

Cards are sorted by folder name. The **Sort** button in the toolbar opens the
list of sort keys: name, path, branch, tag, dirty first, behind first, ahead
first. Cards without a branch or tag come last, equal cards are in name
order, and a card moves as soon as its status changes. The status of every card refreshes every
10 seconds; every 2 minutes a background `git fetch --prune` of the upstream
remote keeps the unpulled count current, in the repositories the board shows
whose branch has an upstream. A repository with a running command is skipped by
both until the command is done, and is refreshed right after it.

The **Autofetch** button next to **Rows** switches the background fetch off
(`Autofetch: off`) and on again; the choice is saved. All fetches together,
the ones you start included (fetch, pull, push, `ls-remote`, clone), are
capped at 120 an hour: when the cap is reached the background fetch pauses
for 15 minutes, a toast says so and the button counts down
(`Autofetch: paused 12 min`). Your own commands still run during the pause.
Both numbers are in Settings.

The **Rows** button next to **Sort** shows the board as compact rows instead
of cards, and **Cards** switches back. A row is one repository in three lines,
as wide as the window and never wider. The first line is the name, path and
branch. The second has the first half of the buttons, the favorite chips in
two thin rows, the working tree, the unpushed and unpulled commits, then tag
and remote. The third has the rest of the buttons and the terminal button, the
PR and CI chips, the last result, then the commit, or the fetch error in its
place. The buttons, chips, status and sync are columns as wide as their
widest value among the shown rows, so they line up from row to row; the text
at the end of a line is cut with "…" when it does not fit, its hover shows it
all and a click still copies it all. A row does everything its card does:
click to mark, double click to open, right-click menus, texts that copy,
buttons and chips. The choice is saved, and the window opens the way it was
left.

The filter field at the right end of the toolbar shows only the cards whose
folder name contains the typed text (case ignored), and how many those are.
While it holds text, an `x` at its right end empties it with a click. A
card the filter hides keeps its mark, but nothing touches it: commands, the
toolbar's mark buttons and the right-click menu act on the shown cards only.

A refresh of a repository whose checked-out commit did not move is one
`git status`. Branches, tags and the commit line are read again after a fetch,
after a command in that repository, when the commit moved, and at least once a
minute; so a branch or tag made in a terminal can take up to a minute to show.

A card whose folder is gone or is no longer a repository stays on the board,
greyed out, and comes back by itself when the folder returns.

## Looking into a repository

A double click on a card, or **Open** in its right-click menu, opens a
view of that repository over the board. It has six tabs, and
**Back** and **Forward** step through what was looked at:

- **Files**, where the view opens when the repository has changes: the
  changed files as a tree with folders that fold with a click on their
  arrow or a double click (a single click on a folder only selects it,
  [mgit-1089](https://github.com/paxel/multigit/issues/174)), or as a flat
  list in git's order when **Tree** over the list is switched off. Each file is
  listed once, with git's two letters for it, colored as lazygit colors
  them: the first for what is staged (green), the second for what is not
  (red), `??` for a new file. A picked file shows two sections, git's diff
  of what is not staged (**Unstaged**) over that of what is (**Staged**);
  a section without changes is left out
  ([mgit-1091](https://github.com/paxel/multigit/issues/176)). A click
  picks a changed line, Shift+click the lines up to it; Space stages the
  picked lines of Unstaged or unstages those of Staged, `d` discards
  picked lines of Unstaged after asking, and a right click on a line offers
  **Stage lines** (**Unstage lines**), **Stage hunk** (**Unstage hunk**),
  **Discard lines**, **Discard hunk**, **Copy lines** (or **Copy all**)
  and **Edit**. A drag selects text and copies it when the button is let
  go, and `y` copies it, as in the Commits tab. A diff too long to be
  shown whole is staged by the file's row only, and the lines of a file
  git does not track yet are staged as a new file with just them. The box
  before a file or folder stages it, or unstages it when all of it is
  staged; a right click on it offers **Stage**, **Unstage**, **Discard all
  changes** and **Discard unstaged changes**, and a discard asks first.
  **Stash…** there stashes the file or folder, new files too, under a
  message that may stay empty, and **Edit** opens a file in the editor of
  the Settings (`{file}` in it stands for the file, else the file comes
  last), or without one in the system's program for it.
- **Branches** ([mgit-1069](https://github.com/paxel/multigit/issues/153)),
  where the view opens when the repository is clean
  ([mgit-1087](https://github.com/paxel/multigit/issues/172)), in three
  columns. On the left the local branches, by name, the
  checked-out one first (marked `(dirty)` while the working tree has
  changes or an operation is stopped; a click on `(dirty)` goes to the
  Files tab, [mgit-1092](https://github.com/paxel/multigit/issues/177))
  and the others newest first. Each
  shows lazygit's arrows for unpushed and unpulled commits (`⬆2⬇1`, or
  `gone`) and is green with an upstream, blue when the same name is on more
  than one remote, and red without upstream or when its upstream is gone
  ([mgit-1098](https://github.com/paxel/multigit/issues/184)). `⚠` marks the main branch (the
  default branch of the remote, what `origin/HEAD` names) and `♻` a branch
  merged into it. In the middle the commits of the picked branch, each a
  row with the graph's lanes in front; a click on one shows it on the
  bottom two thirds of the right column
  ([mgit-1094](https://github.com/paxel/multigit/issues/179)), which says
  "Pick a commit to see it." while none is picked. On the top third of the
  right the remote branches of one remote, newest first, green when a
  local branch tracks them and red when none does, with the same signs. Its
  heading **Remote: origin** picks another remote, adds one (a name and a
  URL) or removes one, after asking. A click on a branch on either side
  shows its commits in the middle. A **Branches | Tags** switch on top of
  the left and the right column, or `t` on the picked row, shows tags there
  instead ([mgit-1099](https://github.com/paxel/multigit/issues/185)): on
  the left the tags here, newest first; on the right the tags the remote
  has, asked of it with `git ls-remote --tags` each time they are shown.
  A tag is picked like a branch; a remote's tag whose commit was never
  fetched says "not fetched". On the picked row `f` fast-forwards a local
  branch ([mgit-1100](https://github.com/paxel/multigit/issues/186)), `d`
  deletes a branch or tag as its menu does
  ([mgit-1101](https://github.com/paxel/multigit/issues/187)) and Shift+R
  renames a local branch
  ([mgit-1102](https://github.com/paxel/multigit/issues/188)). Right-click
  menus:
  - every local branch whose upstream is there: **Fast-forward** to it,
    the checked-out one with `pull --ff-only`, another one without
    switching to it (`fetch <remote> <branch>:<branch>`);
  - the checked-out branch: **Rebase onto main** (fetches that remote, then
    `rebase --rebase-merges --autostash <remote>/main`) and **Push**;
  - another local branch: **Rebase current
    onto** it, **Merge** it **into current** (`merge --no-edit`),
    **Checkout**, **Delete** (`branch -d`; a branch git does not see as
    merged is offered `branch -D` after asking);
  - every local branch: **Set upstream…**, **Rename…** (a branch with an
    upstream warns that the remote branch keeps its old name and offers to
    rename it there too: push the new name with its upstream, then delete
    the old one, after asking) and **Copy name**;
  - a remote branch: **Checkout** (its local branch, or a new one that
    tracks it), **Pull --ff-only** (fast-forwards its local branch, without
    switching to it when that is not the checked-out one), **Pull --rebase**
    (when the checked-out branch tracks it), **Merge into current**,
    **Rebase current onto** it, **Set as upstream of current**, **Delete on
    the remote…** (`push <remote> --delete`, after asking) and **Copy
    name**;
  - a commit in the middle: the menu of a commit of the Commits tab
    ([mgit-1093](https://github.com/paxel/multigit/issues/178)), the
    rewrites (amend, revert, reword, drop, fixup, amend with staged) for a
    commit of the checked-out branch's history that the Commits tab has
    read;
  - a tag here: **Push to** the remote, **Delete…**, **Delete here and on**
    the remote**…**, **Checkout (detached)** and **Copy name**;
  - a tag of the remote: **Delete on** the remote**…**, **Checkout
    (detached)** and **Copy name**.

  The entries that change the checked-out branch are offered while a
  branch is checked out and no operation is stopped; a rebase or merge
  that stops on a conflict is continued or aborted as below.
- **Commits**: the history of
  the current branch, a row for each commit with the author's initials, the
  short hash, the tags on it, the title and the age. It reads on when scrolled to its end. A
  picked commit shows its hash, author, date, whole message and the branches
  and tags on it, and a click on one of these but the message copies it;
  it names the committer when that is not the author, and its parents, where
  a click goes to that commit and moves the list's mark to it, in Branches
  and Commits alike; the Commits list reads on for it first, up to ten more
  pages, and a parent the list does not hold is marked in the Graph tab,
  its folded run unfolded
  ([mgit-1095](https://github.com/paxel/multigit/issues/180)). Below that, the files it changed with the
  lines added and removed, and a click on a file shows what the commit did
  to it; **edit** next to a file opens today's copy in the working tree.
- **Graph**: all local and remote branches as a graph of the commits that
  matter (branch tips, tags, merges, and where branches part). Runs of
  commits between them are one row that unfolds on a click. Remote branches
  that nobody has locally and that had no commit for 90 days are left out
  behind a line that shows them. A click on a commit shows it as in Commits.
  A right click checks out a branch on it (a remote one as the local branch
  of its name, made to track it when there is none) or the commit itself,
  on no branch; the heading then says `detached at` and the commit. When
  local changes stop a checkout, multigit offers to stash them, new files
  too, and check out.
- **Stash**: the stashes, newest first; a click shows one as a commit, and
  a right click applies, pops or drops it (a drop asks first).
- **Reflog**: the last 200 places `HEAD` was, newest first, with what
  moved it; a click shows the commit of a step.

**Commit** over the Files tab commits what is staged. The message is one
box whose first line is the subject, drawn stronger, with what goes past 72
characters marked; a body written straight under it gets the empty line in
between when it is committed. Ctrl+Enter, **Commit** or Enter three times
at the end of the text commits, Esc cancels. The box starts with the
ticket key of the branch, or of the last commit when the branch has none
(letters and digits, a dash and a number, like `ABC-12`), written the way
the last commit wrote its key: `[ABC-9] Fix` gives `[ABC-12] `, `ABC-9: Fix`
gives `ABC-12: `. With **Commit ID in the branch** (a regular expression)
and **Commit message template** set in Settings, it starts with the template
instead, `{id}` replaced by what the expression finds in the branch name (its
first group, else the whole match), and empty when it finds nothing
([mgit-1103](https://github.com/paxel/multigit/issues/189)): `[A-Z]+-\d+`
and `[{id}] ` give `[PROJ-123] ` on `feature/PROJ-123-login`. Shift+Up and
Shift+Down step through the messages of the last 100 commits of the
checked-out branch; past the newest, what was typed comes back
([mgit-1104](https://github.com/paxel/multigit/issues/190)).

**Amend…** in the right-click menu of the newest commit in the Commits tab
opens the commit box, headed **Amend the last commit**, with that commit's
whole message. Committing replaces the commit with one that also holds what is
staged; with nothing staged only the message changes. When the commit is
already on the upstream branch, the box says that amending it needs a force
push, and still commits. It is offered while a branch is checked out and no
rebase or merge is in progress.

**Reset to here** in the right-click menu of a commit (Commits, Graph and
Reflog) moves the checked-out branch to that commit, one of three ways:
**Soft** keeps the changes since, staged; **Mixed** keeps them, unstaged;
**Hard** throws them away, and asks first, naming how many files have
uncommitted changes that go with them. A reset to a step of the Reflog takes
the branch back to where it was before a rewrite. It is offered while a
branch is checked out and no rebase or merge is in progress; git's output is
in the output panel.

**Tags** ([mgit-1070](https://github.com/paxel/multigit/issues/154)) are set
and deleted from the right-click menu of a commit in Commits, Graph and the
Branches tab's middle column, and of a branch in the Branches tab (its
newest commit). **Set tag…** asks for a name and a message: without a
message the tag is lightweight (`tag <name> <commit>`), with one it is
annotated (`tag -a <name> -m <message> <commit>`), and **Also push to
origin** sends it there right away. For each tag of the commit the menu has
**Push tag**, **Delete tag…** (here only), **Delete tag … on origin…**
(`push origin --delete refs/tags/<name>`) and **Delete tag … here and on
origin…**; every delete asks first. The remote is that of the checked-out
branch's upstream, else `origin`, else the only one; without a remote only
the local entries are offered.

**Revert** in the right-click menu of a commit in the Commits tab adds a
commit that undoes it, at once and with git's own message (`Revert "…"`).
When the revert stops on a conflict it stays stopped, to be continued or
aborted as below. A merge commit does not offer it. It is offered while a
branch is checked out and no rebase or merge is in progress; git's output is
in the output panel.

**Reword…** and **Drop…** in the right-click menu of a commit in the Commits
tab rewrite the branch. Reword opens the commit box, headed **Reword** and
the commit's short hash, with the commit's whole message; committing gives
the commit the new message and nothing else, what is staged stays out of it.
Drop removes the commit from the branch, and asks first. Both rebase the
commits that follow: later merges are made again, uncommitted changes are
put aside and brought back (a staged change to a file git knows comes back
unstaged), and a conflict leaves the rebase stopped, to be continued or
aborted as below. When the commit is already on the upstream branch, the box
or the question says that this needs a force push. A merge commit offers
neither, and the first commit of the repository is reworded but not dropped.
They are offered while a branch is checked out and no rebase or merge is in
progress; git's output is in the output panel.

**Fixup into parent…** in the same menu puts the changes of the commit into
the commit below it, so the two become one. Before it runs, a question asks
which message the melded commit keeps, with both subjects shown: **Keep**
and the parent's subject, **Keep** and the subject of this commit, or
**Both, edit…**, which opens the commit box, headed **Meld** and the two
short hashes, with the parent's message, a blank line and this commit's;
committing melds with what the box holds. The parent's message is first.
The melded commit keeps the parent's author and date. The
commits that follow are rebased as after a drop, uncommitted changes put
aside and brought back. When the parent is already on the upstream branch,
the question and the box say that this needs a force push. It is not
offered on a merge commit, on a commit whose parent is a merge, on the
first commit of the repository, or while the parent is not read into the
list yet; otherwise when Reword and Drop are.

**Amend with staged** in the same menu puts what is staged into the commit:
stage a fix in the Files tab, then pick the commit it belongs to. The
commit keeps its message, and no box opens. It runs at once; only when the
commit is already on the upstream branch a question comes first and says
that this needs a force push. The commits that follow are rebased as after
a reword: changes that are not staged are put aside and brought back as
they were, also in a file that has staged changes too, and a conflict
leaves the rebase stopped, to be continued or aborted as below. On the
newest commit it is a plain amend. It is left out while nothing is staged
and on a merge commit; the first commit of the repository has it;
otherwise it is offered when Reword is.

**Remove from commit** takes files or lines out of a commit of the Commits
tab ([mgit-1064](https://github.com/paxel/multigit/issues/147)). Each file
and folder row of the picked commit has a small **remove** button next to
**edit**: it takes the file, or all the commit's files in the folder, out of
the commit. In an unfolded diff a click picks a `+` or `-` line and
Shift+click the lines up to it (a click on the one picked line lets it go);
**Remove from commit** on the file's row takes the picked lines out. The
commit is rewritten without them, and they come back into the working tree
as a change that is not committed (a file the commit added comes back as a
new file, staged when the commit was an older one). It is refused with
"foo.rs has uncommitted changes; commit or stash them first." when a file
it touches has uncommitted changes; changes in other files do not stop it
and do not go into the commit. It is refused too when it would take out all
the commit changed (drop the commit instead), and git refuses it when the
lines were changed again by a later commit. On the newest commit it is an
amend, and what is staged elsewhere stays staged; on an older one the
commits that follow are rebased as after **Amend with staged**, uncommitted
changes put aside and brought back (a staged change to a file git knows
comes back unstaged), the removed change among them, also when a conflict
stops the rebase. When the commit is already on the upstream branch a
question comes first and says that this needs a force push. It is offered
on every commit but merges, the first commit of the repository included,
while Reword is.

**Amend into…** next to **Commit** over the Files tab starts from the
changes: it switches to the Commits tab, which says "Pick the commit to
amend into — Esc cancels", and a click on a commit puts what is staged into
it, as **Amend with staged** does, the question about a commit already on
the upstream branch included. A merge commit cannot be picked; the first
commit of the repository can. Esc cancels. With nothing staged it first
asks "Nothing staged. Stage all changes and amend?": **Run** stages everything
(`git add -A`) and the picking starts, Cancel stages nothing.

While the repository is in a rebase, merge, revert, cherry-pick or `git am`
that stopped on a conflict, whoever started it, the heading of the view says
so (`rebase stopped`) and offers **Continue**, **Skip** (not for a merge)
and **Abort**. The Files tab shows the files in conflict in red; solve one
in the editor through **Edit** and stage it with its box, or let its
right-click menu solve the whole file one way and stage it: **Take the
branch's version** or **Take the commit's version** (in a merge **Take my
version** or **Take the merged-in version**). The entries name what is kept,
because git's own "ours" and "theirs" swap in a rebase; where the kept side
deleted the file, the file goes. **Continue** keeps the commit messages as
they are and, while conflicts are left, fails with git's words in the output
panel. **Abort** asks first: the branch goes back to where it was.

**Apply to repositories…** in the right-click menu of a commit (Commits,
Graph and Reflog) takes that commit to other repositories: the view closes,
a bar over the board names the commit, you mark and filter the cards it
should go to, and **Apply** puts it on the branch each of them has checked
out, with its message and author (`git am --3way`). Where it does not
apply, the `am` is aborted and the repository stays as it was; a merge
commit is not applied, and a repository in the middle of an `am` or a
rebase is left alone. The output panel shows each result.

The line on top of the view has **Fetch**, **Pull** and **Push**; their
output goes to the output panel. **Fetch** runs `git fetch --all --prune`.
**Pull** only fast-forwards (`pull --ff-only`). When the branch and its
upstream have both moved it asks instead: **Rebase onto upstream**
(`pull --rebase=merges --autostash`, local merge commits are kept),
**Merge upstream** (`pull --no-rebase --no-edit --autostash`) or
**Cancel**; a rebase or merge that stops on a conflict is continued or
aborted as described above. **Push** pushes. On a branch that has parted
from its upstream (after a rewrite) it reads **Force push**, asks first and
runs `push --force-with-lease --force-if-includes`: commits on the remote
that the local branch never had are not overwritten, also when the
background fetch has already fetched them. On a branch without upstream it
publishes the branch (`push -u <remote> HEAD`) on `origin`, else on the
only remote; with several remotes and no `origin` it asks which. Push is
off when the branch is only behind, its upstream is gone, no branch is
checked out or the repository has no remote; while an operation is stopped
only Fetch is offered.

The line on top of the view has the repository's card buttons too: a click
runs one in this repository, as on its card. The output goes to the output
panel, and the view reads the repository again when the command is done.

A diff of more than 5000 lines is cut. The view reads the repository
again when its card notices a change and on **Refresh**; **Close** or Esc
returns to the board. The double click also marks and unmarks the card, so its
mark ends as it was. A double click on a text that copies (name, branch, tag,
commit) copies and does not open.

A right click on text in the right pane (a commit message, a diff, the
content of a file) and on the output of a command in the output panel opens a
menu: **Copy** copies the marked text and leaves it marked, **Copy all**
copies the whole text, the lines that are not on screen included. In the
right pane of the Commits tab, and in the commit pane of the Branches tab
([mgit-1096](https://github.com/paxel/multigit/issues/181)), text marked
with a drag is copied when the
button is let go, and `y` copies the marked text, or all of the pane while
nothing is marked
([mgit-1097](https://github.com/paxel/multigit/issues/182)).

## Favorites

A favorite is a named group of repositories with a color and, if you like, an
emoji. A repository can be in several.

- A right click on a card adds it to a favorite, takes it out of one, or makes
  a **New favorite** with it. On a marked card the menu is about all marked
  cards: filter by `etl`, mark all, right click, add to a favorite.
- Every favorite has a button in a second toolbar line (there is no such line
  without favorites). A click shows only that favorite's cards, a second click
  all again. One favorite is active at a time, together with the filter field;
  hidden cards are skipped as with the filter.
- A right click on a favorite's button edits its name, color and emoji, adds
  or removes the marked cards, or deletes it. Deleting a favorite leaves its
  repositories on the board.
- A card shows a chip for each of its favorites under its name, in the
  favorite's color with its emoji and name. A click on a chip does what the
  favorite's toolbar button does.

## Adding and removing repositories

- **+** opens a folder dialog. A repository is added as one card; any other
  folder is scanned for repositories up to two levels deep (configurable),
  without descending into repositories it finds. A folder whose `.git` is
  empty or incomplete, like one copied without its content, is no repository. Repositories already on the
  board are skipped.
- A right click on a card takes it off the board, in two ways; on a marked
  card, both act on all marked cards. Nothing on disk is touched.
  - **Remove from board**: the card is gone, and its favorites forget it.
    Adding its folder again brings it back.
  - **Hide**: the card is gone, but multigit remembers the repository: a
    later scan of the folder above it leaves it out, it keeps its favorites,
    and nothing runs on it. **Settings** lists the hidden repositories with
    **Unhide** and **Unhide all**; picking a hidden repository itself with
    **+** unhides it too.

## Running git

- **Terminal**: the `>_` button in a card's top row opens a terminal window
  with a shell in that repository. Without a terminal command in Settings,
  multigit takes `$TERMINAL`, then `xdg-terminal-exec`, then the first of
  konsole, gnome-terminal, xfce4-terminal, kitty, alacritty, foot, wezterm and
  xterm that is installed; on macOS it opens Terminal.app, and on Windows
  Windows Terminal, or a PowerShell console where Windows Terminal is missing. In a terminal
  command of your own, `{dir}` stands for the repository's folder.
- **Switching branches**: a right click on a card's branch name (or the sha of
  a detached HEAD) opens a menu for that one repository. **Switch to** lists
  its local branches and then the remote branches that have no local branch
  yet, each newest first, with a filter field; a remote branch gets its local
  tracking branch. **Create new branch** makes a branch from the checked-out
  commit and switches to it. Both run `git switch`, so git decides what
  happens to uncommitted changes, and the result is in the output panel.
- **Switching to a tag**: a right click on a card's tag line (also on
  `no tag`) lists all tags of that repository, the one made last first, with
  a filter field. A click checks the tag out with `git switch --detach`.
- **Card buttons** run in that one repository. The defaults are
  `pull --ff-only`, `pull --rebase`, `push` and `fetch --all --prune`.
- **Marking**: a click on a card marks it, a second click unmarks it; marked
  cards get a coloured border. The **Mark** buttons of the toolbar mark
  all, dirty (changes or an operation in progress), behind (unpulled
  commits), ahead (unpushed commits), new (a branch without upstream;
  repositories on no branch or without a remote are left out) or gone (a
  branch whose upstream is gone, but not the main branch) of the shown
  cards and unmark the other shown ones; a right click marks the other
  cards instead, so a right click on **all** leaves nothing marked. They do
  not stay pressed. The toolbar repeats the card buttons for all marked
  repositories.
- **Publish** and **Back to main** stand after those buttons, for the dance
  after pull requests in many repositories at once. **Publish** does in
  every marked repository with a new branch what a click on its
  `no upstream` does, **Back to main** in every marked repository whose
  upstream is gone or whose pull request is merged what a click on its
  `upstream gone` or `merged #12` does. Each skips the
  marked repositories it does not fit, and nothing asks: Publish skips a
  repository with several remotes and no `origin`, Back to main leaves a
  repository alone whose local changes stop the switch. The output panel
  names every skipped repository and why. When no marked repository fits,
  nothing runs.
- **Filtering**: the **Filter** buttons all, dirty, behind, ahead, new and
  gone work like the station buttons of a radio: the clicked one stays
  pressed, and the board shows only the cards that fit it, as their status
  changes. Each button says how many cards it would show. All but **all**
  mark the cards they show and unmark the ones they hide; a card that comes
  later is marked, one that leaves loses its mark. **all** leaves the marks
  as they are. The filter works together with the favorite and the filter
  field.
- **PR and CI chips**: a card whose branch tracks a repository on GitHub or
  GitLab shows the pull request (merge request) of that branch and its CI
  (on GitHub all workflows of the newest commit, the worst counts): green
  when it is fine, orange while checks run or a
  review is open, red when something failed. A click opens the page. They
  are read through `gh` or `glab`, as you have them installed and logged in
  (multigit keeps no token): every 5 minutes, after a push, after a fetch
  that brings news, and on **Refresh** in the repository view. A company
  server counts when the tool is logged into it. On github.com or gitlab.com
  a grey chip says when the tool is missing or not logged in; Settings
  switches the chips off per service. A repository on bitbucket.org gets
  the chip of its open pull request through Atlassian's `twg` (`twg setup
  bitbucket` logs it in), lit by the newest pipeline of the branch, or by
  the review where there is none; without `twg` or its login there is no
  chip.
- **Copying**: a click on a card's folder name, branch name (or the sha of a
  detached HEAD) or tag copies it to the clipboard instead of marking the
  card; a click on the path line copies the repository's full path, and a
  click on the commit line the full commit hash.
- **Command line** at the bottom: type git arguments after the fixed `git`
  label (typing `git` first anyway is fine; it is ignored); Enter runs them in
  all marked repositories. It is disabled while nothing is marked.
- **Shell lines**: a line starting with `!` runs through your login shell
  (`$SHELL -c`, or `sh -c` when `$SHELL` is empty; on Windows `pwsh -Command`, or
  `powershell -Command` when PowerShell 7 is not installed) in each marked repository's
  folder, for example `!ls | wc -l`. The label in front of the line then shows
  the shell's name. A button whose arguments start with `!` does the same.
  Shell lines always ask for confirmation first, even for one repository
  (Enter or Run confirms, Esc cancels), and get no Tab completion.

Commands run in parallel, four at a time by default. Destructive commands
(`reset --hard`, `push --force`, `clean -f`, `branch -D`, `checkout -- <paths>`,
`restore`, `stash drop`, `stash clear`) ask for confirmation before they run in
more than one repository.

The output panel above the command line keeps the last 50 commands, one
collapsible section per repository with its exit code. **Open in editor**, on
a command or on one repository's section, writes that output to a text file
and opens it with the system's default program for text files (`xdg-open` on
Linux, `open` on macOS, `explorer.exe` on Windows); the files are in the temp folder and are removed when
multigit exits. Drag its upper edge to
make it bigger. The **Output** button left of the command line hides the panel
completely and brings it back, and the app starts as it was left; while it is hidden, a mark on the button tells
about the last command: running, then green or red by its result.

### Command line keys

| Key              | Action                                                                             |
|------------------|------------------------------------------------------------------------------------|
| Tab              | Complete: one match is inserted, several fill the common prefix and open the popup |
| Tab (popup open) | Next entry                                                                         |
| Up / Down        | Popup: move. Otherwise: older / newer history entry containing what you typed      |
| Enter            | Popup: accept. Otherwise: run                                                      |
| Esc              | Close the popup                                                                    |
| Right arrow      | Accept the grey history suggestion                                                 |
| Ctrl+R           | Fuzzy search the history                                                           |

Completion offers git's subcommands and aliases, the options git reports for
a command (with descriptions for about 20 common commands), and branches,
remotes, tags and changed files of the marked repositories. A value that only
some marked repositories have is tagged `in n/m`. "Tab inserts a single
completion directly" can be turned off in Settings; Tab then always opens the
popup.

### No terminal

git and shell lines run without a terminal and without input: no password or passphrase prompts (use
ssh-agent or a credential helper), no pager, and no editor. A command that
needs an editor, such as `commit` without `-m` or `rebase -i`, fails with a
message saying so.

### Add only folders you trust

multigit runs git in every repository on the board by itself: a status query
every 10 seconds and a fetch every 2 minutes. A repository's own `.git/config` and
`.git/hooks` can name programs that git runs. A cloned repository does not
bring those along, but a folder that arrives with its `.git` directory does (an
unpacked archive, a USB stick, a shared folder), and **+** on a folder such as
`~/Downloads` adds every repository below it.

The repository view follows the same rule: its diffs are read without the
repository's external diff program and textconv filters, and without
signature checks.

For what it runs by itself, multigit switches off `core.fsmonitor`, hooks,
`ext::` remotes, the signature check of `log.showSignature` (it runs
`gpg.program`), and `remote.<name>.uploadpack` for remotes that are not
reached over SSH (over SSH it names a program on the server). Other settings
that make git run a program stay in effect, because switching them off breaks
legitimate setups such as git-lfs or a key per repository. Among them:

- clean filters (`filter.<driver>.clean`), which can run during the status query
- `core.sshCommand`, `credential.helper`, `core.gitProxy` and
  `core.alternateRefsCommand`, which can run during the fetch

So the board is no sandbox: add only folders whose origin you know.

Buttons and the command line run git as you would in a terminal, hooks and all.

## In a terminal

`multigit --tui` runs the board in the terminal instead of a window, for a
machine without a display, over SSH for example. It uses the same config,
history and repositories as the window. On Windows it is a program of its
own, `multigit-tui`, as `multigit.exe` there is a window program without a
console. `multigit --version` prints the version and `multigit --help` the usage,
and both stop there; an argument multigit does not know is refused with the
usage instead of starting it.

<img src="assets/tui.svg" alt="multigit --tui: the board as a table, one row per repository, with the detail strip of the selected one">

The board is a table with one row per repository: its name, branch, tag,
working tree, unpushed (`↑`) and unpulled (`↓`) commits and the last
command's result. A `!` before the name is a failed fetch. Under the table
the selected row shows everything its card shows in the window, the PR and
CI chips after the remote; the row's menu (`x`) copies their links. Statuses
refresh and fetches run as in the window; Autofetch is a line in Settings. No sounds and no music play in
the terminal.

Plain keys act on the board; `?` shows them (in the repository view it
shows the keys all tabs share and those of the open tab, the right side's
first while it has the keys):

| Key               | Action                                                 |
|-------------------|--------------------------------------------------------|
| j / k, arrows     | Select a row (the wheel too)                           |
| g / G, Home / End | First / last row                                       |
| space             | Mark or unmark the row                                 |
| Enter             | Open the repository view (a double click too)          |
| a, d, b, p        | Mark all, dirty, behind, ahead rows (p for push)       |
| n, u              | Mark new (no upstream), gone (gone or merged) rows     |
| Alt+a, d, b, p    | Mark the other rows (Alt+a: none); Alt+n, Alt+u too    |
| A, D, B, P        | Filter: all, dirty, behind, ahead rows                 |
| N, U              | Filter: new, gone rows                                 |
| /                 | Type into the filter field; Enter or Esc leaves it     |
| Ctrl+U, click x   | Clear the filter text (Ctrl+U: in the filter field)    |
| s                 | Sort                                                   |
| :                 | Go to the command line; Esc goes back to the board     |
| x, right click    | The row's menu                                         |
| f                 | The favorites                                          |
| +                 | Add a repository, or the ones below a folder           |
| S                 | Settings and About                                     |
| 1 … 9             | Run that card button on the row                        |
| m                 | Card buttons, Publish, Back to main on the marked rows |
| t                 | A shell in the row's folder; `exit` returns            |
| o                 | Hide or show the output panel                          |
| Tab               | Go to the output panel and back                        |
| ?                 | Show or hide the keys                                  |
| q, Ctrl+C         | Quit                                                   |

While the command line, the filter field or the output panel has the keys,
it stays bright and everything else is dimmed; with the keys on the table
nothing is dimmed.

The mark keys work like the toolbar's buttons: the pressed one shows
reversed, struck through when a second press marked the other rows. A click
on a row selects and marks it. A click on a row's `no upstream`, or on the
one under the table, publishes the branch of that repository instead, as
on the card in the window, whatever is marked; the key for it is **Publish**
in the row's menu. A click on a row's `upstream gone` or `merged #12`, or on the one under
the table, takes that repository back to main in the same way; the key for
it is **Back to main** in the row's menu.

The list behind `m` has the card buttons for all marked rows and, after
them, **Publish** and **Back to main** as in the window's toolbar: each
runs in the marked rows it fits, asks nothing, and the output panel names
the rows it skipped.

The row's menu (`x` or a right click) has what a right click on a card has
in the window: **Switch to**, **Create new branch**, **Switch to tag** and
**Track remote** for that one repository, with the same lists (typing
filters them), **Publish** on a branch without upstream that can be
published, **Back to main** on a branch whose upstream is gone, adding to and removing from favorites and **New favorite**,
**Hide** and **Remove from board**, and the card's texts to copy: name, path, branch, tags,
commit hash, remote URL and the fetch error, which then leaves the row.
Copying asks the terminal to put the text on its clipboard (the OSC 52
escape), so it reaches the clipboard of the machine in front of you, also
over SSH. Terminals that do not support it copy nothing; in tmux it takes
`set-clipboard on`.

The repository view fills the terminal: the list on the left, what is
picked in it on the right. `1` to `6` pick the tabs Files, Branches,
Commits, Graph, Stash and Reflog, `<` and `>` step back and forward
through what was looked at, `j`/`k` and Enter (or a click) move
and pick, `J`/`K` and PgDn/PgUp scroll the right side, `r` reads the
repository again, `y` copies what is selected in the right side, or all
of it, and Esc or `q` goes
back to the board. Esc first cancels what is open on top of the view (a
menu, a dialog, a text entry, picking the commit to amend into, lines
selected or picked in the right side) and else goes back to the board, from the right
side and with a shown commit in Branches too
([mgit-1090](https://github.com/paxel/multigit/issues/175)). The Branches tab has its three columns side by side, the right one
split: the remote branches on its top third, the picked commit's pane
below them ([mgit-1094](https://github.com/paxel/multigit/issues/179)).
Tab and Shift+Tab go from one column to the next and, after the remote
branches, to the commit's pane, where the keys and the wheel work as in the
right side of the other tabs; `j`/`k` move in the one that has the keys, Enter
shows the branch's commits or the commit, Space checks out the branch
under the cursor (a remote branch as its menu's **Checkout** does; nothing
on the checked-out branch or a commit,
[mgit-1088](https://github.com/paxel/multigit/issues/173)), `x` (or a right
click) opens the row's menu as in the window, `o` (or a click on the remote's name)
lists the remotes to pick, add (`name URL` in one line) or remove, `t` shows
the tags in the column under the cursor instead of its branches and back,
`f` fast-forwards the local branch under the cursor, `d` deletes the branch
or tag under it as its menu does and `R` renames the local branch under it
([mgit-1099](https://github.com/paxel/multigit/issues/185),
[mgit-1100](https://github.com/paxel/multigit/issues/186),
[mgit-1101](https://github.com/paxel/multigit/issues/187),
[mgit-1102](https://github.com/paxel/multigit/issues/188)). The arrows there are
`↑` and `↓`. `f` fetches (except in the Branches tab), `u` pulls and `U` pushes, as **Fetch**, **Pull** and
**Push** do in the window: the questions are menus, and `U push` reads
`U force push` on a branch that has parted from its upstream. `m` (or a
click on `m buttons` in the line on top) lists the card
buttons: a digit runs the button of that number in this repository, Enter
the picked one, and the view reads the repository again when it is done.
In the Commits tab the history reads on at its end; for a picked commit
`c` lists its hash, author, mail, date, message and names to copy, `p` goes
to its parent, the list's cursor with it (a merge lists its parents to pick
from; a parent the list does not hold is marked in the Graph tab, as a
click on it does in the window,
[mgit-1095](https://github.com/paxel/multigit/issues/180)), and Tab gives the keys to the right side, where Enter
unfolds what the commit did to a file (Tab gives them back). The
Graph tab draws the lanes with line characters; Enter on a folded run
unfolds it, and on the line of hidden old remote branches shows them; `o`
or a right click on a commit offers its checkouts. `a` on a commit starts
applying it to other repositories; on the board Ctrl+S applies it to the
marked ones and Esc cancels. `A` on the newest commit of the Commits tab
amends it: the commit box opens with its message, as in the window.
`R` on a commit of the Commits, Graph or Reflog tab resets the branch to it:
a menu offers Soft, Mixed and Hard, as in the window, and Hard asks first.
`V` on a commit of the Commits tab reverts it, as in the window; not on a
merge commit.
`W` on a commit of the Commits tab rewords it in the commit box and `D`
drops it after asking, as in the window; not on a merge commit, and `D` not
on the first commit of the repository.
`F` on a commit of the Commits tab melds it into its parent: a menu asks
which message is kept, as in the window, the parent's first, so Enter twice
is a plain fixup; not on a merge commit or on top of one, and not on the
first commit of the repository.
`M` on a commit of the Commits tab amends it with what is staged, as in the
window; not on a merge commit, and with nothing staged it only says so.
In the right pane of a commit of the Commits tab (Tab gives it the keys)
`x` on a file or folder row removes it from the commit, as **remove** does
in the window; on a `+` or `-` line Shift+Up and Shift+Down pick the lines
the cursor goes over, and `x` removes the picked lines, or the line under
the cursor when it is not picked; a plain arrow lets the picked lines go.
`a` in the Files tab is **Amend into…** of the window: the Commits tab waits
for the commit, its heading says so, Enter (or a click) on a commit picks
it, a merge is dimmed and cannot be picked, and Esc cancels.
While a rebase, merge, revert, cherry-pick or `git am` is stopped, the line
on top says so and `C` continues it, `S` skips the commit (not in a merge)
and `X` aborts it after asking; `d` and the right click on a file in
conflict offer the two **Take …** entries of the window too.
`` ` `` switches the file lists between tree and flat. In the Files tab
Space stages or unstages the file or folder, `d` offers the two discards,
and a right click opens the same menu as in the window. In its right pane
(Tab gives it the keys, a click on a line puts the cursor there) Space
stages the lines selected with Shift+Up and Shift+Down in **Unstaged**, or
unstages them in **Staged**, and with none selected the hunk under the
cursor; `d` discards them (or the hunk) in **Unstaged** after asking, and a
right click offers **Stage lines**, **Stage hunk**, **Discard lines**,
**Discard hunk** (in **Staged** the two unstage entries), **Copy** and
**Edit in $EDITOR** ([mgit-1091](https://github.com/paxel/multigit/issues/176)); `c` opens the
commit box, where Ctrl+S (or Enter three times at the end) commits. In the
Stash tab Space applies the picked stash, `P` pops it and `d` drops it.
`e` edits the picked file in the terminal: in the editor of the Settings,
else `$VISUAL` or `$EDITOR`, else `vi`; multigit comes back when it ends.
In the right pane of the Commits and Files tabs, and in the commit pane of
the Branches tab ([mgit-1096](https://github.com/paxel/multigit/issues/181)),
a mouse drag selects characters from
where it starts to where it ends, across lines as in an editor, shows them
reversed and copies them when the button is let go; a click without a drag
does what it always did. Shift+Up and Shift+Down select whole lines, `y`
copies the selection (else the whole pane), a right click offers **Copy**,
which does the same, and Esc lets the selection go
([mgit-1097](https://github.com/paxel/multigit/issues/182)). Elsewhere, mark
a part with the terminal's own selection (Shift and drag where the terminal
leaves the mouse to multigit).

The view takes the mouse like the board: whatever names a key takes a click
that does what the key does. The tab line starts with `[back(esc)]`, which
goes back to the board, and `[<]` and `[>]`, which step back and forward;
the tab names pick their tab; on the line above them are `r refresh`, `f fetch`,
`u pull` and `U push`, `m buttons`, the switch between
tree and flat (`` ` flat `` or `` ` tree ``, what a click gives), `c commit`
and `a amend into` in the Files tab, `C continue`, `S skip` and `X abort` while an operation is
stopped, `Esc cancel` while the commit to amend into is picked, Tab and
`y copy` (with the keys in the right side Tab gives them back, and says
so). In the right side of a
picked commit a click on a file unfolds what the commit did to it and gives
that side the keys (a folder folds), a click on a parent goes to that
commit (one on `(p goes there)` does what `p` does), and a click on the hash, the author, the mail address, the date or a
branch or tag name copies it. A right click on a row of Commits or Reflog
offers **Apply to repositories…**, **Copy…** and **Go to parent…**, as `a`,
`c` and `p` do, and on the newest commit of Commits **Amend…**, as `A`
does, and on a commit of Commits that is no merge **Revert**, **Reword…**,
**Drop…** and **Fixup into parent…**, as `V`, `W`, `D` and `F` do, and
while something is staged **Amend with staged**, as `M` does;
the menu of a Graph row has **Apply to repositories…** too, and all
three have **Reset to here…**, as `R` does. On a commit of Commits or
Graph `T` (or **Tags…** in its menu) lists its tag entries as in the
window; **Set tag…** takes the name and then the message in one line
(`v1.2.0 First release`, or the name alone for a lightweight tag) and,
with a remote, asks whether the tag goes there too. In the Branches tab
the tag entries are in the menus of the branches, and a commit of the
middle column has the menu of a commit of Commits, `x` opening it too
([mgit-1093](https://github.com/paxel/multigit/issues/178)); the keys of
those entries (`c`, `p`, `A`, `V`, `W`, `D`, `F`, `M`, `R`, `T`) act on the
commit under the cursor while the middle column has the keys.
The wheel scrolls the list or the right side, whichever lies under the
pointer, and at the end of the Commits list the history reads on. A click in
the list gives the keys back to it.

A box over the screen takes the mouse: the question before a command runs,
a prompt, the commit box, the form for a favorite and the help. The keys a
box names (**Enter runs**, **Esc cancels**, …) can be clicked, as can the
form's ◀ and ▶; a click beside the box does nothing and reaches nothing
under it. The wheel scrolls the help and a click on it closes it. In the
help `/` filters its lines by what is typed, case ignored; Enter or Esc (or
a click) leaves the filter and keeps it. While the
filter field or the command line has the keys, only what it shows itself
takes a click: its Enter and Esc, the filter's `x`, and a row of the
completion or history list, which accepts that row.

On the board, whatever names a key takes a click that does what the key
does: in the toolbar the sort, the filter field (`/ filter` while it is
empty), `? keys` and `q quit`, the mark keys `a d b p n u` (a right click
marks the other rows, as Alt with the key) and the filter buttons `[A] [D]
[B] [P] [N] [U]`; under the table the card buttons `1` … `9`; **Ctrl+S applies** and
**Esc cancels** while a commit waits for the marked rows; and in the output
panel's title Tab, `o`, `e` and `C`. A click on a column heading sorts by
that column: **repository** by name, **branch**, **tag**, **tree** dirty
first and **sync** behind first. Under the table a click on a favorite's
chip shows only its rows, a click on the remote copies its URL and a right
click lists the remotes to track, and a click on a PR or CI chip copies its
link. While the output panel has the keys, a click on the board gives them
back to the board first, as Tab does.

Settings and About (`S`) take the mouse too. A click on a row puts the
cursor there. On the row with the cursor a click on ◀ or ▶ changes the value,
and a click on a checkbox, on **Add button**, a preset, an unhide, a link or
**Back** does what Enter does there. The keys named in the bottom line can be
clicked: `j`, `k`, `←`, `→`, Enter and Esc, and for a card button its label,
git arguments, move and remove. The wheel moves the cursor. While a prompt
is open over the page, only its Enter and Esc take a click.

`+` asks for the folder instead of a folder dialog: `~` is the home folder,
a relative path starts where multigit was started, and Tab completes a
folder's name. It is added and scanned as with **+** in the window.

Favorites have a line over the table, each in its color. A click on one
shows only its rows, a second click all again; a right click, or `f` and the
favorite, opens what its button's right click opens in the window. The form
for a favorite has its name, and its color and emoji, which ← and → change.

`t` is the terminal button: the board steps aside for `$SHELL` (`sh` when it
is empty) in the repository's folder, and comes back when the shell ends.
The terminal command of the Settings opens windows and is not used here.

The command line works as in the window, with the same keys (see
[Command line keys](#command-line-keys)): Enter runs the line in the marked
rows, Tab completes, Ctrl+R searches the history. A shell line, or a
destructive command for more than one repository, asks first in a box:
Enter runs, Esc cancels.

The output panel shows the last commands, a section per repository with
its exit code. In the panel `j` and `k` move, Enter (or a click on the
header) folds a section, `C` clears the output, and `e` opens the command's
output, `E` the section's, in `$PAGER` (`less` when it is not set); the
board comes back when the pager ends. While the panel is hidden, a dot in
front of the command line tells about the last command: running, then green
or red.

`S` opens Settings as a page of rows: ← and → change a value, Enter toggles
or opens. The card buttons are edited there (Enter the label, `a` the git
arguments, ← and → move one, `d` removes it), and hidden repositories are
unhidden. Sounds, the Kawaii music and the terminal command are not shown.
In the terminal System, Light and Dark all use the terminal's own colors;
Kawaii paints everything in pastels and puts the bunnies and cats in front
of the rows, as text: they sleep, look up, dance, let their ears hang and
jump with a heart when clicked, as in the window, and a command that ends
well throws hearts and stars out of its row. It moves while the terminal
has focus (where the terminal reports focus). No sounds and no music.
About shows the version and the links; Enter copies a link, as there is no
browser.

In the terminal multigit writes no menu entry and no icon. With `RUST_LOG` set, its log goes to `tui.log` in
`~/.local/state/multigit` instead of the screen.

## Settings and files

**Settings** in the toolbar changes the fetch interval, the fetch cap per
hour and the pause when it is reached, the number of parallel
git processes, the folder scan depth, the terminal command, the editor
command, the commit message template and the expression that finds its ID,
how often the PR and CI chips are read and for which services,
the theme (System,
Light, Dark or Kawaii), Tab's
single-match behaviour, and the card buttons (add, remove, reorder, or pick a
preset).

With **Teach mode** switched on (off at first; in the terminal it is a row
of Settings), a built-in action, a button or menu entry such as Fetch, Pull,
Push, Stage, Commit, Reword, Drop, Amend into…, Remove from commit or Reset,
first opens a box that lists the git commands it runs, each with a sentence
on what it does, with **Run** and **Cancel**. An action that asks something
first (a hard reset, the force push of a pushed commit, "Stage all?") asks
it, and the teach box follows. Each action shows its box once, after Run;
Cancel shows it again next time. What was seen is saved in the config, and
**Show all again** shows every box once more. Card buttons and typed command
lines run without a box.

With **Sounds** switched on (it is off at first, in every theme), multigit
beeps when a remote commit appears on a card (its unpulled count goes up) and
boops when a local one does (its unpushed count goes up). However many cards
have news, each sound plays once and then keeps quiet for five seconds; what
your own command in multigit changed makes no sound. Settings has a volume,
and per sound a file of your own (WAV, OGG, MP3 or FLAC, its first ten
seconds), **Default** to go back to the built-in tone, and **Play** to hear
it. multigit plays through the system's player program: `afplay` on macOS,
on Linux the first of `pw-play`, `paplay`, `aplay` and `ffplay` that is
installed, and on Windows `ffplay` or else PowerShell's sound player.

The **Kawaii** theme is round and pastel, in the Fredoka font, with a rainbow
drifting behind the cards, hearts and stars floating up, cards that bob, grow
under the pointer and swing when marked, and a burst of stars on a copy.
Bunnies and cats sit on the cards: they hop about, sleep while nothing
happens, look up at a new remote commit, dance for a local one, let their
ears hang over a failed fetch and jump with a heart when clicked. A command
that ends well throws hearts and stars out of its card. Compact rows do not
bob or swing. There a bunny or cat sits inside its row, in the room a column
leaves after a short value; a row without such room has it on the commit or
the remote, never on name, branch, working tree or the unpushed and unpulled
commits, also not on those of the row above. It
moves while the window has focus. Without focus the picture stands still and
the app draws no more often than in the other themes, except for five seconds
after something changed on a card.

With **Kawaii music** switched on (off at first), the Kawaii theme plays lofi
beats that multigit makes itself, in five themes: Japanese traditional lofi
(a plucked string, soft keys, a flute), retro gaming lofi (the square and
triangle waves and noise drums of old consoles), Babymetal-style lofi (an
overdriven guitar, a high voice, double bass drums), Cajun porch lofi (a
banjo, a fiddle, a washtub bass, a stomping foot and a washboard, and a jaw
harp in the breaks) and trip-hop lofi (a theremin that slides from note to
note over a slow heavy beat, a sub bass and dark keys with an echo, on a
crackling record; by chance up to three bombs fall far away during a song,
very quiet and all echo, and now and then something calls out there). Each theme has ten
songs of about a minute, which vary a little every time they play. A song
has two themes of four notes: most of its parts are made from the first, two
or three from the second, with melody, chords and bass. Each of the five
themes also has a motto, one phrase of two bars that is always the same notes
in the key of the song: it comes in about every second song, where the melody
rests or at the song's end, played by the lead, the long instrument or the
bass, and always in one of the theme's long breaks. Between songs come short
and long breaks between them; a song does not fade out, and through a break
between two songs of one theme the drums and bass keep the beat at the next
song's tempo, so the music never pauses. After each song chance decides: three times in
four the music stays in the theme, one time in four a longer break leads
into another theme: a radio being tuned, a tape that stops, a modem
dialling in, or a record that is scratched before the needle drops on the
next one. Under the switch, Settings has a checkbox for each theme: only
the checked ones play, and with a single one checked the music never leaves
it. The last checked box cannot be unchecked. Unchecking the theme that plays
ends its passage at once and starts a song of another; any other change is
heard when the music next changes its theme. A new volume is heard as soon as the slider is let go. No sound
files and no network are involved. It plays whenever the app is open in that
theme, focused or not, through the same player program as the sounds, and has
its own volume; a change of volume counts from the next passage on.

**About multigit** in the Settings window shows the version and opens the
source code, the issue tracker, a mail to the developer, the donation page and
the list of the crates in multigit with their licences.

| File                                                           | Content                                           |
|----------------------------------------------------------------|---------------------------------------------------|
| `~/.config/multigit/config.toml`                               | Repositories, favorites, buttons, settings        |
| `~/.local/state/multigit/history`                              | Command line history, last 500 entries            |
| `~/.local/share/applications/io.github.paxel.multigit.desktop` | Menu entry, written on every start (Linux only)   |
| `~/.local/share/icons/hicolor/256x256/apps/multigit.png`       | Icon (Linux only)                                 |

`XDG_CONFIG_HOME`, `XDG_STATE_HOME` and `XDG_DATA_HOME` are honoured, on macOS
as well. On Windows the config is `%APPDATA%\multigit\config.toml` and the
history `%LOCALAPPDATA%\multigit\history`, unless the XDG variables are set. If the
config file cannot be read, the app starts with defaults and does not save
over it. multigit looks at `config.toml` every 2 seconds while it runs: a
change made outside, with an editor or by another multigit, is taken over,
repositories added or removed on the board included, and a toast says so.

## Install

### Homebrew (Linux x86_64 and macOS)

```sh
brew install paxel/tap/multigit           # Linux
brew install --cask paxel/tap/multigit    # macOS
```

On Linux the formula also puts the menu entry and icon into
`~/.local/share`; `multigit-install-icon` writes them again, and
`multigit-install-icon --uninstall` removes them before `brew uninstall`. On
macOS the app is not signed: on first start, choose **Open Anyway** in System
Settings, Privacy & Security.

### Release tarball (Linux x86_64)

Download `multigit-<version>-x86_64-linux.tar.gz` from the
[releases](https://github.com/paxel/multigit/releases), then:

```sh
tar -xzf multigit-<version>-x86_64-linux.tar.gz
multigit-<version>-x86_64-linux/install.sh
```

`install.sh` copies the binary to `~/.local/bin` and installs the menu entry
and icon. git must be installed.

### Release zip (macOS, Apple silicon and Intel)

Download `multigit-<version>-macos-universal.zip` from the
[releases](https://github.com/paxel/multigit/releases), unpack it and move
`multigit.app` to `/Applications`. The app is not signed: on first start,
right-click it and choose **Open**, or remove the quarantine flag:

```sh
xattr -dr com.apple.quarantine /Applications/multigit.app
```

An app started from the Finder or the Dock gets the system `PATH`
(`/usr/bin:/bin:/usr/sbin:/sbin`), so it runs `/usr/bin/git` from the Xcode
Command Line Tools (`xcode-select --install`), not a git from Homebrew.

To build the bundle yourself:

```sh
cargo build --release
packaging/macos/bundle.sh target/release/multigit 1.2.0 .
```

### Scoop (Windows x86_64)

```powershell
scoop bucket add paxel https://github.com/paxel/scoop-bucket
scoop install paxel/multigit
```

Scoop puts `multigit` and `multigit-tui` on the `PATH` and adds multigit to the
Start menu.

### Release zip (Windows x86_64)

Download `multigit-<version>-x86_64-windows.zip` from the
[releases](https://github.com/paxel/multigit/releases) and unpack it anywhere.
`multigit.exe` opens the window and `multigit-tui.exe` the terminal board.
[Git for Windows](https://git-scm.com/download/win) must be installed. The
programs are not signed: when Windows shows "Windows protected your PC" for a
zip downloaded in a browser, choose **More info**, then **Run anyway**. On
Windows on ARM they run through the x64 emulation.

### From source

```sh
cargo build --release
target/release/multigit
```

On Linux the app registers its menu entry pointing at the binary it was
started from.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo tarpaulin --engine llvm --locked --workspace --timeout 900 --out Lcov --output-dir coverage
mv coverage/lcov.info coverage/rust.lcov   # the file coverage-floors.toml names
tool/licenses.sh    # after a change of Cargo.lock: the About page's licence list
```

The Kawaii theme's font, Fredoka, is in `assets/fonts` under the SIL Open
Font License (`assets/fonts/Fredoka-OFL.txt`). The release tarball and
`multigit.app` carry that licence text and multigit's own `LICENSE`.

Clippy runs the lint set of [paxel/gates](https://github.com/paxel/gates)
(`Cargo.toml`): it denies `unsafe`, and `unwrap`, `expect`, `panic`,
indexing, string slicing and unchecked arithmetic outside tests. The line
coverage measured by cargo-tarpaulin may not fall below the floor in
`coverage-floors.toml`; a run that measures more raises it with gates'
`coverage_ratchet.py`, and the raised floor and its badge in
`.github/badges` are committed with the change that earned them.

CI runs the shared workflows of [paxel/gates](https://github.com/paxel/gates)
on every pull request and every push to `summer`: format, the lint set,
clippy, the tests and coverage on Linux, clippy on Windows and macOS,
OSV-Scanner on `Cargo.lock` with the licence allowlist, CodeQL (Rust and the
workflows) and SonarQube Cloud. Scorecard runs too, and the weekly Security
run is the release gate without a version: every open finding not accepted in
`code-scanning-ignores.toml` or `osv-scanner.toml` (each with a reason and a
review date) fails it. A release is tagged `vX.Y.Z`, matching the version in `Cargo.toml`, on the
pull request's branch once its checks are green, and the pull request is merged
after the release went through. The release runs the gates' release gate first:
an open finding that is not accepted, a known vulnerability, a licence outside
the allowlist, a missing `CHANGELOG.md` section, or a check `summer` requires
that has not passed on the tagged commit stops it. Then it builds the Linux
tarball, the macOS zip and the Windows zip, attests them with a source SBOM and
a build provenance, and publishes a GitHub release with that version's
`CHANGELOG.md` section as release notes.

The Fuzz workflow runs every Monday, and by hand, the cargo-fuzz targets in
`fuzz/`: one for each parser of outside input, git's output, the JSON of
`gh`, `glab` and `twg`, and `config.toml`. A crash found there is fixed and
its input kept in `fuzz/regressions/<target>`, which is replayed first. Locally:
`cargo fuzz run <target>` in the repository (needs cargo-fuzz).
