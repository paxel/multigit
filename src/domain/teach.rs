//! Teach mode ([mgit-1065](https://github.com/paxel/multigit/issues/148)):
//! the built-in actions, and what each git command they run does, in one
//! sentence.

use crate::domain::back::{
    BackToMain, LocalChanges, delete_args, force_delete_args, pull_args, switch_args,
};
use crate::domain::checkout::stash_before;
use crate::domain::rewrite::{meld_commit_args, meld_rebase_args};

/// A built-in action that runs git: a button or a menu entry. Each shows
/// its teach box once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lesson {
    Fetch,
    Pull,
    PullRebase,
    PullMerge,
    Push,
    ForcePush,
    Publish,
    BackToMain,
    SetUpstream,
    Switch,
    SwitchTag,
    NewBranch,
    Checkout,
    StashAndCheckout,
    Stage,
    StageAll,
    Unstage,
    DiscardAll,
    DiscardUnstaged,
    StageLines,
    UnstageLines,
    DiscardLines,
    TakeOurs,
    TakeTheirs,
    Stash,
    StashApply,
    StashPop,
    StashDrop,
    Commit,
    Amend,
    AmendInto,
    Reword,
    Drop,
    Meld,
    Revert,
    ResetSoft,
    ResetMixed,
    ResetHard,
    TakeOut,
    Continue,
    Skip,
    Abort,
    Apply,
    RebaseOntoMain,
    Rebase,
    Merge,
    FastForward,
    DeleteBranch,
    ForceDeleteBranch,
    DeleteRemoteBranch,
    RenameBranch,
    AddRemote,
    RemoveRemote,
    SetTag,
    PushTag,
    DeleteTag,
    DeleteRemoteTag,
    DeleteTagBoth,
}

impl Lesson {
    pub const ALL: [Self; 58] = [
        Self::Fetch,
        Self::Pull,
        Self::PullRebase,
        Self::PullMerge,
        Self::Push,
        Self::ForcePush,
        Self::Publish,
        Self::BackToMain,
        Self::SetUpstream,
        Self::Switch,
        Self::SwitchTag,
        Self::NewBranch,
        Self::Checkout,
        Self::StashAndCheckout,
        Self::Stage,
        Self::StageAll,
        Self::Unstage,
        Self::DiscardAll,
        Self::DiscardUnstaged,
        Self::StageLines,
        Self::UnstageLines,
        Self::DiscardLines,
        Self::TakeOurs,
        Self::TakeTheirs,
        Self::Stash,
        Self::StashApply,
        Self::StashPop,
        Self::StashDrop,
        Self::Commit,
        Self::Amend,
        Self::AmendInto,
        Self::Reword,
        Self::Drop,
        Self::Meld,
        Self::Revert,
        Self::ResetSoft,
        Self::ResetMixed,
        Self::ResetHard,
        Self::TakeOut,
        Self::Continue,
        Self::Skip,
        Self::Abort,
        Self::Apply,
        Self::RebaseOntoMain,
        Self::Rebase,
        Self::Merge,
        Self::FastForward,
        Self::DeleteBranch,
        Self::ForceDeleteBranch,
        Self::DeleteRemoteBranch,
        Self::RenameBranch,
        Self::AddRemote,
        Self::RemoveRemote,
        Self::SetTag,
        Self::PushTag,
        Self::DeleteTag,
        Self::DeleteRemoteTag,
        Self::DeleteTagBoth,
    ];

    /// How the config names it among the seen ones.
    pub fn id(self) -> &'static str {
        match self {
            Self::Fetch => "fetch",
            Self::Pull => "pull",
            Self::PullRebase => "pull-rebase",
            Self::PullMerge => "pull-merge",
            Self::Push => "push",
            Self::ForcePush => "force-push",
            Self::Publish => "publish",
            Self::BackToMain => "back-to-main",
            Self::SetUpstream => "set-upstream",
            Self::Switch => "switch",
            Self::SwitchTag => "switch-tag",
            Self::NewBranch => "new-branch",
            Self::Checkout => "check-out",
            Self::StashAndCheckout => "stash-and-check-out",
            Self::Stage => "stage",
            Self::StageAll => "stage-all",
            Self::Unstage => "unstage",
            Self::DiscardAll => "discard-all",
            Self::DiscardUnstaged => "discard-unstaged",
            Self::StageLines => "stage-lines",
            Self::UnstageLines => "unstage-lines",
            Self::DiscardLines => "discard-lines",
            Self::TakeOurs => "take-ours",
            Self::TakeTheirs => "take-theirs",
            Self::Stash => "stash",
            Self::StashApply => "stash-apply",
            Self::StashPop => "stash-pop",
            Self::StashDrop => "stash-drop",
            Self::Commit => "commit",
            Self::Amend => "amend",
            Self::AmendInto => "amend-into",
            Self::Reword => "reword",
            Self::Drop => "drop",
            Self::Meld => "fixup-into-parent",
            Self::Revert => "revert",
            Self::ResetSoft => "reset-soft",
            Self::ResetMixed => "reset-mixed",
            Self::ResetHard => "reset-hard",
            Self::TakeOut => "remove-from-commit",
            Self::Continue => "continue",
            Self::Skip => "skip",
            Self::Abort => "abort",
            Self::Apply => "apply-to-repositories",
            Self::RebaseOntoMain => "rebase-onto-main",
            Self::Rebase => "rebase",
            Self::Merge => "merge",
            Self::FastForward => "fast-forward",
            Self::DeleteBranch => "delete-branch",
            Self::ForceDeleteBranch => "force-delete-branch",
            Self::DeleteRemoteBranch => "delete-remote-branch",
            Self::RenameBranch => "rename-branch",
            Self::AddRemote => "add-remote",
            Self::RemoveRemote => "remove-remote",
            Self::SetTag => "set-tag",
            Self::PushTag => "push-tag",
            Self::DeleteTag => "delete-tag",
            Self::DeleteRemoteTag => "delete-remote-tag",
            Self::DeleteTagBoth => "delete-tag-both",
        }
    }

    /// What stands over its teach box.
    pub fn title(self) -> &'static str {
        match self {
            Self::Fetch => "Fetch",
            Self::Pull => "Pull",
            Self::PullRebase => "Pull: rebase onto upstream",
            Self::PullMerge => "Pull: merge upstream",
            Self::Push => "Push",
            Self::ForcePush => "Push by force",
            Self::Publish => "Publish",
            Self::BackToMain => "Back to main",
            Self::SetUpstream => "Track a remote",
            Self::Switch => "Switch to a branch",
            Self::SwitchTag => "Switch to a tag",
            Self::NewBranch => "New branch",
            Self::Checkout => "Check out",
            Self::StashAndCheckout => "Stash and check out",
            Self::Stage => "Stage",
            Self::StageAll => "Stage all",
            Self::Unstage => "Unstage",
            Self::DiscardAll => "Discard all changes",
            Self::DiscardUnstaged => "Discard unstaged changes",
            Self::StageLines => "Stage lines",
            Self::UnstageLines => "Unstage lines",
            Self::DiscardLines => "Discard lines",
            Self::TakeOurs => "Take our version",
            Self::TakeTheirs => "Take their version",
            Self::Stash => "Stash",
            Self::StashApply => "Apply stash",
            Self::StashPop => "Pop stash",
            Self::StashDrop => "Drop stash",
            Self::Commit => "Commit",
            Self::Amend => "Amend",
            Self::AmendInto => "Amend into a commit",
            Self::Reword => "Reword",
            Self::Drop => "Drop",
            Self::Meld => "Fixup into parent",
            Self::Revert => "Revert",
            Self::ResetSoft => "Reset soft",
            Self::ResetMixed => "Reset mixed",
            Self::ResetHard => "Reset hard",
            Self::TakeOut => "Remove from commit",
            Self::Continue => "Continue",
            Self::Skip => "Skip",
            Self::Abort => "Abort",
            Self::Apply => "Apply to repositories",
            Self::RebaseOntoMain => "Rebase onto main",
            Self::Rebase => "Rebase onto a branch",
            Self::Merge => "Merge a branch",
            Self::FastForward => "Fast-forward a branch",
            Self::DeleteBranch => "Delete a branch",
            Self::ForceDeleteBranch => "Delete a branch that is not merged",
            Self::DeleteRemoteBranch => "Delete a branch on the remote",
            Self::RenameBranch => "Rename a branch",
            Self::AddRemote => "Add a remote",
            Self::RemoveRemote => "Remove a remote",
            Self::SetTag => "Set a tag",
            Self::PushTag => "Push a tag",
            Self::DeleteTag => "Delete a tag",
            Self::DeleteRemoteTag => "Delete a tag on the remote",
            Self::DeleteTagBoth => "Delete a tag here and on the remote",
        }
    }

    /// The action of a menu entry or an answer that runs `args`: a switch,
    /// a new branch, a remote to track, a way to pull, a remote to publish
    /// on. `None` for anything else.
    pub fn of_entry(args: &[String]) -> Option<Self> {
        let has = |flag: &str| args.iter().any(|a| a == flag);
        match args.first().map(String::as_str)? {
            "switch" if has("-c") || has("--create") => Some(Self::NewBranch),
            "switch" if has("--detach") => Some(Self::SwitchTag),
            "switch" => Some(Self::Switch),
            "branch" if args.iter().any(|a| a.starts_with("--set-upstream-to")) => {
                Some(Self::SetUpstream)
            }
            "pull" if args.iter().any(|a| a.starts_with("--rebase")) => Some(Self::PullRebase),
            "pull" if has("--no-rebase") => Some(Self::PullMerge),
            "push" if has("-u") => Some(Self::Publish),
            _ => None,
        }
    }
}

/// How a command is shown: `git` and its arguments.
pub fn line(args: &[String]) -> String {
    format!("git {}", shell_words::join(args))
}

/// The arguments after the options of git itself (`-c key=value`,
/// `--literal-pathspecs`): the subcommand and its own.
fn command_of(args: &[String]) -> &[String] {
    let mut rest = args;
    loop {
        match rest {
            [c, _, tail @ ..] if c == "-c" => rest = tail,
            [option, tail @ ..] if option == "--literal-pathspecs" => rest = tail,
            _ => return rest,
        }
    }
}

/// What the git command `args` does, in one sentence.
pub fn explain(args: &[String]) -> String {
    explained(args).unwrap_or_else(|| {
        let sub = command_of(args).first().map_or("", String::as_str);
        format!("Runs git {sub}.")
    })
}

/// What the git command `args` does, when it is one the built-in actions
/// run.
pub fn explained(args: &[String]) -> Option<String> {
    let command = command_of(args);
    let (sub, rest) = command.split_first()?;
    let has = |flag: &str| rest.iter().any(|a| a == flag);
    let starts = |prefix: &str| rest.iter().any(|a| a.starts_with(prefix));
    let text = match sub.as_str() {
        "fetch" if rest.iter().any(|a| a.contains(':')) => {
            "Downloads the remote branch and moves the local branch forward to it without switching to it, only when that needs no merge."
        }
        "fetch" if has("--all") => {
            "Downloads the new commits and branches of every remote and removes the remote branches that are gone there; your own branches stay as they are."
        }
        "fetch" => {
            "Downloads the new commits and branches of this remote; your own branches stay as they are."
        }
        "pull" if starts("--rebase") => {
            "Downloads the upstream branch and replays your own commits on top of it, merges kept; local changes are put aside and back."
        }
        "pull" if has("--no-rebase") => {
            "Downloads the upstream branch and merges it into yours with git's message; local changes are put aside and back."
        }
        "pull" => {
            "Downloads the upstream branch and moves your branch forward to it, only when that needs no merge."
        }
        "push" if has("-u") && has("HEAD") => {
            "Pushes the checked-out branch to the remote under its name and makes that remote branch its upstream."
        }
        "push" if has("-u") => {
            "Pushes the branch to the remote under its name and makes that remote branch its upstream."
        }
        "push" if starts("refs/tags/") && !has("--delete") => {
            "Sends the tag to the remote, for everybody."
        }
        "push" if has("--delete") => "Deletes the branch or tag on the remote, for everybody.",
        "push" if has("--force-with-lease") => {
            "Replaces the upstream branch with yours, but only when it holds no commit you have not seen."
        }
        "push" => "Sends your new commits to the upstream branch.",
        "switch" if has("--detach") => "Checks out the commit on no branch (a detached HEAD).",
        "switch" if has("-c") || has("--create") => {
            if has("--track") {
                "Makes a local branch that tracks the remote branch and switches to it."
            } else {
                "Makes a new branch on the checked-out commit and switches to it."
            }
        }
        "switch" if has("--track") => {
            "Makes a local branch that tracks the remote branch and switches to it."
        }
        "switch" => "Switches to the branch and updates the working tree to it.",
        "branch" if starts("--set-upstream-to") => {
            "Makes the branch track this remote branch: pull and push go there."
        }
        "branch" if has("-d") => "Deletes the local branch, only when git sees it as merged.",
        "branch" if has("-D") => {
            "Deletes the local branch even though it is not merged; commits no other branch has can be gone."
        }
        "branch" if has("-m") => {
            "Gives the local branch its new name; its upstream stays as it was."
        }
        "remote" => match rest.first().map(String::as_str) {
            Some("add") => "Adds the remote under its name; a fetch then reads its branches.",
            Some("remove") => {
                "Removes the remote and its remote branches from this clone; the remote itself stays as it is."
            }
            _ => return None,
        },
        "tag" if has("-d") => "Deletes the tag here; the remote keeps its own.",
        "tag" if has("-a") => "Puts an annotated tag with the message on the commit.",
        "tag" => "Puts a lightweight tag, a name and nothing more, on the commit.",
        "merge" if has("--no-edit") => {
            "Merges the branch into the checked-out one with git's message; a conflict stops it for you to solve."
        }
        "rebase" if has("--rebase-merges") && !has("--onto") && !has("--autosquash") => {
            "Replays the commits of the checked-out branch on top of the branch, merges kept; local changes are put aside and back."
        }
        "add" if has("--all") => "Stages the changes of the files, new and deleted ones too.",
        "add" => "Stages the file, which marks its conflict as solved.",
        "reset" if has("--soft") => {
            "Moves the branch to the commit and keeps the changes since then staged."
        }
        "reset" if has("--mixed") => {
            "Moves the branch to the commit and keeps the changes since then in the working tree, unstaged."
        }
        "reset" if has("--hard") => {
            "Moves the branch to the commit and throws away the changes since then and every uncommitted change of a tracked file."
        }
        "reset" => "Unstages the files; their changes stay in the working tree.",
        "restore" if has("--staged") => {
            "Puts the files back as the last commit has them, in the index and the working tree."
        }
        "restore" => "Throws away the unstaged changes of the files.",
        "rm" if has("--force") => "Removes the files that only the index had.",
        "rm" => "Removes the file, which the side that is kept does not have, and stages that.",
        "clean" => "Deletes the untracked files.",
        "checkout" if has("--ours") => "Takes our side's version of the conflicted file.",
        "checkout" if has("--theirs") => "Takes their side's version of the conflicted file.",
        "stash" => match rest.first().map(String::as_str) {
            Some("push") => {
                "Puts the local changes, untracked files too, aside in a new stash and takes them out of the working tree."
            }
            Some("apply") => {
                "Brings the changes of the stash back into the working tree and keeps the stash."
            }
            Some("pop") => {
                "Brings the changes of the stash back into the working tree and deletes the stash when that worked."
            }
            Some("drop") => "Deletes the stash and its changes for good.",
            _ => return None,
        },
        "commit" => commit_text(rest)?,
        "rebase" if has("--autosquash") => {
            "Rewrites the commits after the base: each fixup! and amend! commit is folded into the commit it names; local changes are put aside and back."
        }
        "rebase" if has("--onto") => {
            "Replays the commits after the last named commit onto the first, which leaves the commit out of the branch; local changes are put aside and back."
        }
        "revert" if has("--no-edit") => {
            "Records a new commit that undoes the changes of the commit, with git's message."
        }
        "rebase" | "merge" | "revert" | "cherry-pick" | "am" if has("--continue") => {
            return Some(format!(
                "Goes on with the stopped {sub} now that its conflicts are solved and staged."
            ));
        }
        "rebase" | "revert" | "cherry-pick" | "am" if has("--skip") => {
            return Some(format!(
                "Leaves out the commit the {sub} stopped at and goes on with the next."
            ));
        }
        "rebase" | "merge" | "revert" | "cherry-pick" | "am" if has("--abort") => {
            return Some(format!(
                "Ends the stopped {sub} and puts the branch back where it was."
            ));
        }
        "am" if has("--3way") => {
            "Applies the patch as a commit with its message and author, merging where the files differ."
        }
        "format-patch" => {
            "Writes the commit, with its message and author, as a patch in the repository it comes from."
        }
        "show" if starts("--output") => {
            "Writes the changes the commit made to the files into a patch file."
        }
        "apply" if has("--cached") && has("-R") => {
            "Takes the patch's lines out of the index; the working tree keeps them."
        }
        "apply" if has("--cached") => {
            "Puts the patch's lines into the index, which stages them; the working tree stays as it is."
        }
        "apply" => match (has("-R"), has("--index")) {
            (true, true) => "Takes the patch's changes out of the index and the working tree.",
            (true, false) => "Takes the patch's changes out of the working tree.",
            (false, true) => "Puts the patch's changes back into the index and the working tree.",
            (false, false) => "Puts the patch's changes back into the working tree, unstaged.",
        },
        "commit-tree" => {
            "Writes the melded commit: the files as after the commit, on the parent's parents, with the message in the file; nothing moves yet."
        }
        _ => return None,
    };
    Some(text.to_owned())
}

/// What a `git commit` with these arguments does.
fn commit_text(rest: &[String]) -> Option<&'static str> {
    let has = |flag: &str| rest.iter().any(|a| a == flag);
    let fixup = rest.iter().any(|a| a.starts_with("fixup! "));
    let text = match (has("--amend"), has("--only")) {
        (true, true) if has("--") => {
            "Rewrites the last commit with these files as they are staged now, which takes the removed change out of it."
        }
        (true, true) => {
            "Gives the last commit the message in the file and leaves what is staged out."
        }
        (true, false) if has("--no-edit") => {
            "Puts what is staged into the last commit and keeps its message."
        }
        (true, false) => {
            "Replaces the last commit with one that also has what is staged, with the message in the file."
        }
        (false, true) if fixup => {
            "Records the files as they are staged now in a fixup! commit, which the rebase after it folds into the commit it names."
        }
        (false, true) if has("--allow-empty") => {
            "Records an empty amend! commit whose message the rebase after it gives to the commit it names."
        }
        (false, false) if fixup => {
            "Records what is staged as a fixup! commit, which the rebase after it folds into the commit it names."
        }
        (false, false) if has("--file") => {
            "Records what is staged as a new commit with the message in the file."
        }
        _ => return None,
    };
    Some(text)
}

fn short(hash: &str) -> String {
    hash.chars().take(7).collect()
}

/// The commands that apply the commit `hash` to another repository: the
/// first runs where it comes from.
pub fn apply_steps(hash: &str) -> Vec<Vec<String>> {
    let short = short(hash);
    vec![
        ["format-patch", "-1", "--stdout", "--no-signature", &short]
            .map(str::to_owned)
            .to_vec(),
        ["am", "--3way", "<patch>"].map(str::to_owned).to_vec(),
    ]
}

/// The commands that meld the commit `hash` into its parent with the
/// message in `file`.
pub fn meld_steps(hash: &str, file: &str) -> Vec<Vec<String>> {
    let short = short(hash);
    vec![
        meld_commit_args(&short, &[format!("{short}^^")], file),
        meld_rebase_args("<melded>", &short),
    ]
}

/// The commands that take a branch back to `main` (`None`: not known
/// yet).
pub fn back_steps(main: Option<&str>, back: &BackToMain) -> Vec<Vec<String>> {
    let main = main.unwrap_or("<main>");
    let mut steps = Vec::new();
    if back.changes == LocalChanges::Stash {
        steps.push(stash_before(main));
    }
    steps.push(switch_args(main, &back.remote, true));
    steps.push(pull_args());
    steps.push(if back.merged_head.is_some() {
        force_delete_args(&back.old)
    } else {
        delete_args(&back.old)
    });
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::branches;
    use crate::domain::checkout::checkouts;
    use crate::domain::graph::{GraphRef, RefKind};
    use crate::domain::rewrite::{
        ResetMode, amend_staged_steps, commit_args, drop_args, revert_args, reword_steps,
        take_out_diff_args, take_out_steps,
    };
    use crate::domain::staging::{FileAct, FileState, LinesAct, StashAct, file_steps, stash_push};
    use crate::domain::status::RepoState;
    use crate::domain::stopped::{Side, StopAct, take_steps};
    use crate::domain::switch::new_branch_command;
    use crate::domain::sync::{Reconcile, force_push_args, publish_args, push_args};
    use crate::domain::tags;
    use std::collections::{BTreeMap, HashSet};

    fn words(line: &str) -> Vec<String> {
        shell_words::split(line).unwrap_or_default()
    }

    const HASH: &str = "1a2b3c4d5e6f7a8b9c0d";

    fn state(xy: &str) -> FileState {
        let mut c = xy.chars();
        FileState {
            index: c.next().unwrap_or('.'),
            worktree: c.next().unwrap_or('.'),
        }
    }

    /// Every command the built-in actions run, as their builders make it.
    fn built_in_commands() -> Vec<Vec<String>> {
        let mut all = vec![
            words("fetch --all --prune"),
            crate::domain::sync::pull_args(),
            push_args(),
            force_push_args(),
            publish_args("origin"),
            revert_args(HASH),
            drop_args(HASH),
            commit_args("m.txt", false),
            commit_args("m.txt", true),
            stash_push(&["a.txt"], "note"),
            stash_before("main"),
            words("switch --track origin/x"),
            words("switch --detach v1.0"),
            words("switch x"),
            words("branch --set-upstream-to=origin/x"),
        ];
        all.extend(new_branch_command("x").map(|c| words(&c)));
        all.extend(Reconcile::ALL.map(Reconcile::args));
        all.extend(ResetMode::ALL.map(|mode| mode.args(HASH)));
        all.extend([StashAct::Apply, StashAct::Pop, StashAct::Drop].map(|a| a.args("stash@{0}")));
        for newest in [true, false] {
            for root in [true, false] {
                all.extend(reword_steps(HASH, "m.txt", newest, root));
                all.extend(amend_staged_steps(HASH, newest, root));
                all.extend(take_out_steps(HASH, "p.patch", &["a.txt"], newest, root));
            }
        }
        all.push(take_out_diff_args(HASH, "p.patch", &["a.txt"]));
        let mut states = BTreeMap::new();
        for (path, xy) in [("m", ".M"), ("s", "M."), ("n", "A."), ("u", "??")] {
            states.insert(path.to_owned(), state(xy));
        }
        let paths = ["m", "s", "n", "u"];
        for act in [
            FileAct::Stage,
            FileAct::Unstage,
            FileAct::DiscardAll,
            FileAct::DiscardUnstaged,
        ] {
            all.extend(file_steps(act, &states, &paths));
        }
        for act in [LinesAct::Stage, LinesAct::Unstage, LinesAct::Discard] {
            all.extend(act.steps("p.patch"));
        }
        for state in [
            RepoState::Rebasing,
            RepoState::Merging,
            RepoState::Reverting,
            RepoState::CherryPicking,
            RepoState::Applying,
        ] {
            for act in [StopAct::Continue, StopAct::Skip, StopAct::Abort] {
                all.extend(act.args(state));
            }
        }
        for side in [Side::Ours, Side::Theirs] {
            for xy in ["UU", "DU", "UD"] {
                all.extend(take_steps(side, state(xy), "a.txt"));
            }
        }
        let refs = vec![GraphRef {
            name: "origin/x".into(),
            kind: RefKind::Remote,
            hash: HASH.into(),
            time: 0,
        }];
        all.extend(checkouts(&refs, HASH, None).into_iter().map(|c| c.args));
        all.extend(apply_steps(HASH));
        all.extend(meld_steps(HASH, "m.txt"));
        let back = BackToMain {
            remote: "origin".into(),
            old: "topic".into(),
            changes: LocalChanges::Stash,
            merged_head: None,
        };
        all.extend(back_steps(Some("main"), &back));
        let remotes = vec!["origin".to_owned()];
        all.extend(branches::rebase_onto_main_steps("origin/main", &remotes));
        all.extend(branches::rename_steps(&remotes, "a", "b", Some("origin/a")));
        all.extend(branches::fast_forward_args(&remotes, "x", "origin/x"));
        all.extend([
            branches::merge_args("x"),
            branches::switch_args("x"),
            branches::track_args("origin/x"),
            branches::delete_args("x", false),
            branches::delete_args("x", true),
            branches::delete_remote_args("origin", "x"),
            branches::upstream_args(Some("x"), "origin/x"),
            branches::pull_rebase_args(),
            branches::add_remote_args("up", "https://example.com/r.git"),
            branches::remove_remote_args("up"),
            tags::set_tag_args("v1", HASH, ""),
            tags::set_tag_args("v1", HASH, "First"),
            tags::push_tag_args("origin", "v1"),
            tags::delete_tag_args("v1"),
            tags::delete_remote_tag_args("origin", "v1"),
        ]);
        all
    }

    #[test]
    fn every_command_of_a_built_in_action_is_explained() {
        for args in built_in_commands() {
            assert!(explained(&args).is_some(), "{}", line(&args));
        }
    }

    #[test]
    fn flags_change_the_explanation() {
        let pull = explain(&crate::domain::sync::pull_args());
        let rebase = explain(&Reconcile::Rebase.args());
        assert_ne!(pull, rebase);
        assert_ne!(explain(&push_args()), explain(&force_push_args()));
        let resets: HashSet<String> = ResetMode::ALL
            .map(|mode| explain(&mode.args(HASH)))
            .into_iter()
            .collect();
        assert_eq!(resets.len(), 3);
        assert!(explain(&words("apply -R --index p")).contains("out of the index"));
        assert!(explain(&words("apply --cached -R p")).contains("working tree keeps"));
        assert!(explain(&words("apply --cached p")).contains("stages them"));
        assert!(explain(&words("-c core.editor=true rebase --continue")).contains("rebase"));
        assert_eq!(explain(&words("bisect start")), "Runs git bisect.");
        assert_eq!(explained(&words("bisect start")), None);
        assert_eq!(
            explained(&words("push origin refs/tags/v1")).as_deref(),
            Some("Sends the tag to the remote, for everybody.")
        );
    }

    #[test]
    fn every_action_has_an_id_of_its_own_a_title_and_a_box() {
        let ids: HashSet<&str> = Lesson::ALL.iter().map(|l| l.id()).collect();
        assert_eq!(ids.len(), Lesson::ALL.len());
        for lesson in Lesson::ALL {
            assert!(!lesson.title().is_empty());
            assert!(!lesson.id().contains(' '));
        }
    }

    #[test]
    fn menu_entries_and_answers_know_their_action() {
        let of = |line: &str| Lesson::of_entry(&words(line));
        assert_eq!(of("switch main"), Some(Lesson::Switch));
        assert_eq!(of("switch --track origin/x"), Some(Lesson::Switch));
        assert_eq!(of("switch --detach v1"), Some(Lesson::SwitchTag));
        assert_eq!(of("switch -c x"), Some(Lesson::NewBranch));
        assert_eq!(
            of("branch --set-upstream-to=up/x"),
            Some(Lesson::SetUpstream)
        );
        assert_eq!(
            Lesson::of_entry(&Reconcile::Rebase.args()),
            Some(Lesson::PullRebase)
        );
        assert_eq!(
            Lesson::of_entry(&Reconcile::Merge.args()),
            Some(Lesson::PullMerge)
        );
        assert_eq!(Lesson::of_entry(&publish_args("up")), Some(Lesson::Publish));
        assert_eq!(of("status"), None);
    }

    #[test]
    fn commands_hidden_in_one_job_are_listed_step_by_step() {
        assert_eq!(
            apply_steps(HASH)
                .iter()
                .map(|s| line(s))
                .collect::<Vec<_>>(),
            [
                "git format-patch -1 --stdout --no-signature 1a2b3c4",
                "git am --3way '<patch>'"
            ]
        );
        let back = BackToMain {
            remote: "origin".into(),
            old: "topic".into(),
            changes: LocalChanges::Stop,
            merged_head: None,
        };
        assert_eq!(
            back_steps(None, &back)
                .iter()
                .map(|s| line(s))
                .collect::<Vec<_>>(),
            [
                "git switch --no-guess '<main>'",
                "git pull --ff-only",
                "git branch -d topic"
            ]
        );
        assert_eq!(meld_steps(HASH, "m.txt").len(), 2);
    }
}
