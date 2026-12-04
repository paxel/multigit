//! Rewriting commits of the checked-out branch: what is offered, what git
//! is asked for, and whether a commit is already on the upstream branch.
//! Resetting the branch to a commit and reverting one are here too.

use crate::domain::status::{Head, RepoState, Upstream};

/// The git setting that makes an interactive rebase take its list of steps
/// as git wrote it instead of opening an editor. The runner lets it
/// through.
pub const KEEP_TODO: &str = "sequence.editor=true";

/// Whether the commit `index` rows below the newest one in the Commits tab
/// is already on the upstream branch, so rewriting it needs a force push.
/// The branch is `ahead` commits ahead, and those are the newest rows.
/// Exact for the newest commit; for an older one only while no merge is
/// among the unpushed commits, which mixes pushed rows in between them.
pub fn on_upstream(upstream: Upstream, index: usize) -> bool {
    match upstream {
        Upstream::Tracking { ahead, .. } => {
            usize::try_from(ahead).is_ok_and(|ahead| index >= ahead)
        }
        Upstream::None | Upstream::Gone => false,
    }
}

/// What is said before a commit that is on the upstream branch `tracking`
/// (`origin/main`) is rewritten; `doing` is the deed (`amending`).
pub fn upstream_warning(tracking: Option<&str>, doing: &str) -> String {
    let upstream = tracking.unwrap_or("the upstream branch");
    format!("This commit is already on {upstream}; {doing} it needs a force push.")
}

/// Whether the commits of the branch can be rewritten now: a branch is
/// checked out and no rebase or merge is in progress.
pub fn can_rewrite(head: &Head, state: RepoState) -> bool {
    matches!(head, Head::Branch(_)) && state == RepoState::Normal
}

/// The arguments of the commit with the message in `file`: a new commit,
/// or with `amend` one that replaces the last.
pub fn commit_args(file: &str, amend: bool) -> Vec<String> {
    let mut args = vec!["commit".to_owned()];
    if amend {
        args.push("--amend".to_owned());
    }
    args.extend(["--file".to_owned(), file.to_owned()]);
    args
}

/// A way to reset the branch to a commit: what becomes of the changes
/// since that commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

impl ResetMode {
    pub const ALL: [Self; 3] = [Self::Soft, Self::Mixed, Self::Hard];

    /// As the menus name it, with what it does.
    pub fn label(self) -> &'static str {
        match self {
            Self::Soft => "Soft: keep the changes since, staged",
            Self::Mixed => "Mixed: keep the changes since, unstaged",
            Self::Hard => "Hard: throw the changes since away",
        }
    }

    /// The git command that resets the branch to the commit `hash`.
    pub fn args(self, hash: &str) -> Vec<String> {
        let flag = match self {
            Self::Soft => "--soft",
            Self::Mixed => "--mixed",
            Self::Hard => "--hard",
        };
        vec!["reset".to_owned(), flag.to_owned(), hash.to_owned()]
    }
}

/// The heading and the question before a hard reset to the commit `hash`;
/// `files` is how many files have uncommitted changes.
pub fn hard_reset_question(hash: &str, files: usize) -> (String, String) {
    let short: String = hash.chars().take(7).collect();
    let lost = match files {
        0 => "No file has uncommitted changes.".to_owned(),
        1 => "1 file with uncommitted changes is thrown away.".to_owned(),
        n => format!("{n} files with uncommitted changes are thrown away."),
    };
    (
        "Reset hard".to_owned(),
        format!("Reset hard to {short}? {lost}"),
    )
}

/// The git command that reverts the commit `hash`: a new commit with
/// git's own message, without an editor.
pub fn revert_args(hash: &str) -> Vec<String> {
    vec!["revert".to_owned(), "--no-edit".to_owned(), hash.to_owned()]
}

/// What is done to one commit of the branch; the commits after it are
/// put back on top by a rebase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewriteAct {
    /// Give it another message.
    Reword,
    /// Take it out of the branch.
    Drop,
}

impl RewriteAct {
    /// The deed, for the warning before a commit on the upstream branch
    /// is rewritten.
    pub fn doing(self) -> &'static str {
        match self {
            Self::Reword => "rewording",
            Self::Drop => "dropping",
        }
    }
}

/// The query that succeeds when the commit `hash` is on the upstream
/// branch of the checked-out one. Unlike counting rows it is right with
/// merges among the unpushed commits too.
pub fn on_upstream_args(hash: &str) -> Vec<String> {
    ["merge-base", "--is-ancestor", hash, "@{upstream}"]
        .map(str::to_owned)
        .to_vec()
}

/// The start of a hash, as the questions and headings name a commit.
fn short(hash: &str) -> String {
    hash.chars().take(7).collect()
}

/// The git command that drops the commit `hash`: the commits after it are
/// put on its parent, later merges are made again, and uncommitted changes
/// are put aside and brought back.
pub fn drop_args(hash: &str) -> Vec<String> {
    vec![
        "rebase".to_owned(),
        "--autostash".to_owned(),
        "--rebase-merges".to_owned(),
        "--onto".to_owned(),
        format!("{hash}^"),
        hash.to_owned(),
    ]
}

/// The heading and the question before the commit `hash` is dropped;
/// `warning` is what is said when it is on the upstream branch.
pub fn drop_question(hash: &str, subject: &str, warning: Option<&str>) -> (String, String) {
    let short = short(hash);
    let mut question =
        format!("Drop {short} \"{subject}\"? The commit is removed from the branch.");
    if let Some(warning) = warning {
        question.push(' ');
        question.push_str(warning);
    }
    ("Drop commit".to_owned(), question)
}

/// What stands over the commit box while the commit `hash` is reworded.
pub fn reword_title(hash: &str) -> String {
    format!("Reword {}", short(hash))
}

/// The message of the commit that carries the new `message` of the older
/// commit `hash` until the rebase folds it in: git knows by its first
/// line which commit it is for.
pub fn reword_note(hash: &str, message: &str) -> String {
    format!("amend! {hash}\n\n{message}")
}

/// The git commands that give the commit `hash` the message in `file`.
/// The `newest` commit is amended, without what is staged, and `file`
/// holds the message. For an older one `file` holds the [`reword_note`]:
/// an empty commit takes it, and a rebase that needs no editor folds it
/// into the commit; `root` says the commit is the first of the repository,
/// which has no parent to rebase on.
pub fn reword_steps(hash: &str, file: &str, newest: bool, root: bool) -> Vec<Vec<String>> {
    if newest {
        let amend = ["commit", "--amend", "--only", "--file", file];
        return vec![amend.map(str::to_owned).to_vec()];
    }
    let note = ["commit", "--only", "--allow-empty", "--file", file];
    let mut rebase = [
        "-c",
        KEEP_TODO,
        "rebase",
        "-i",
        "--autosquash",
        "--autostash",
        "--rebase-merges",
    ]
    .map(str::to_owned)
    .to_vec();
    rebase.push(if root {
        "--root".to_owned()
    } else {
        format!("{hash}^")
    });
    vec![note.map(str::to_owned).to_vec(), rebase]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_is_asked_for_on_the_upstream_branch_by_its_hash() {
        assert_eq!(
            on_upstream_args("abc1234def"),
            ["merge-base", "--is-ancestor", "abc1234def", "@{upstream}"]
        );
        assert_eq!(RewriteAct::Reword.doing(), "rewording");
        assert_eq!(RewriteAct::Drop.doing(), "dropping");
    }

    #[test]
    fn a_drop_rebases_what_follows_onto_the_parent_and_asks_first() {
        assert_eq!(
            drop_args("abc1234def"),
            [
                "rebase",
                "--autostash",
                "--rebase-merges",
                "--onto",
                "abc1234def^",
                "abc1234def"
            ]
        );
        let (heading, question) = drop_question("abc1234def5678", "Fix the thing", None);
        assert_eq!(heading, "Drop commit");
        assert_eq!(
            question,
            "Drop abc1234 \"Fix the thing\"? The commit is removed from the branch."
        );
        let warning = upstream_warning(Some("origin/main"), RewriteAct::Drop.doing());
        assert_eq!(
            drop_question("abc1234def5678", "Fix", Some(&warning)).1,
            "Drop abc1234 \"Fix\"? The commit is removed from the branch. \
             This commit is already on origin/main; dropping it needs a force push."
        );
    }

    #[test]
    fn the_newest_commit_is_reworded_by_an_amend_that_leaves_the_staged_alone() {
        assert_eq!(reword_title("abc1234def5678"), "Reword abc1234");
        assert_eq!(
            reword_steps("abc1234def", "/tmp/m.txt", true, false),
            [["commit", "--amend", "--only", "--file", "/tmp/m.txt"]]
        );
    }

    #[test]
    fn an_older_commit_is_reworded_by_a_note_commit_and_a_rebase_without_editor() {
        assert_eq!(
            reword_note("abc1234def", "New subject\n\nNew body"),
            "amend! abc1234def\n\nNew subject\n\nNew body"
        );
        let steps = reword_steps("abc1234def", "/tmp/m.txt", false, false);
        assert_eq!(steps.len(), 2);
        assert_eq!(
            steps[0],
            ["commit", "--only", "--allow-empty", "--file", "/tmp/m.txt"]
        );
        assert_eq!(
            steps[1],
            [
                "-c",
                "sequence.editor=true",
                "rebase",
                "-i",
                "--autosquash",
                "--autostash",
                "--rebase-merges",
                "abc1234def^"
            ]
        );
        // The first commit has no parent: the rebase starts at the root.
        let steps = reword_steps("abc1234def", "/tmp/m.txt", false, true);
        assert_eq!(steps[1].last().map(String::as_str), Some("--root"));
        assert_eq!(steps[1].len(), 8);
    }

    #[test]
    fn a_commit_is_on_the_upstream_when_it_lies_below_the_unpushed_ones() {
        let tracking = |ahead| Upstream::Tracking { ahead, behind: 3 };
        assert!(on_upstream(tracking(0), 0), "nothing is unpushed");
        assert!(!on_upstream(tracking(2), 0));
        assert!(!on_upstream(tracking(2), 1));
        assert!(on_upstream(tracking(2), 2));
        assert!(!on_upstream(Upstream::None, 0));
        assert!(!on_upstream(Upstream::Gone, 5));
    }

    #[test]
    fn the_warning_names_the_upstream_and_the_deed() {
        assert_eq!(
            upstream_warning(Some("origin/main"), "amending"),
            "This commit is already on origin/main; amending it needs a force push."
        );
        assert_eq!(
            upstream_warning(None, "dropping"),
            "This commit is already on the upstream branch; dropping it needs a force push."
        );
    }

    #[test]
    fn commits_are_rewritten_on_a_branch_that_is_not_in_a_rebase_or_merge() {
        let branch = Head::Branch("main".into());
        assert!(can_rewrite(&branch, RepoState::Normal));
        assert!(!can_rewrite(&branch, RepoState::Rebasing));
        assert!(!can_rewrite(&branch, RepoState::Merging));
        assert!(!can_rewrite(
            &Head::Detached("abc1234".into()),
            RepoState::Normal
        ));
        assert!(!can_rewrite(
            &Head::Unborn("main".into()),
            RepoState::Normal
        ));
    }

    #[test]
    fn the_commit_takes_its_message_from_a_file_and_amends_when_asked() {
        assert_eq!(
            commit_args("/tmp/m.txt", false),
            ["commit", "--file", "/tmp/m.txt"]
        );
        assert_eq!(
            commit_args("/tmp/m.txt", true),
            ["commit", "--amend", "--file", "/tmp/m.txt"]
        );
    }

    #[test]
    fn each_way_to_reset_says_what_it_does_and_is_gits_own_flag() {
        assert_eq!(
            ResetMode::ALL.map(ResetMode::label),
            [
                "Soft: keep the changes since, staged",
                "Mixed: keep the changes since, unstaged",
                "Hard: throw the changes since away",
            ]
        );
        assert_eq!(
            ResetMode::Soft.args("abc1234def"),
            ["reset", "--soft", "abc1234def"]
        );
        assert_eq!(ResetMode::Mixed.args("abc"), ["reset", "--mixed", "abc"]);
        assert_eq!(ResetMode::Hard.args("abc"), ["reset", "--hard", "abc"]);
    }

    #[test]
    fn a_revert_commits_at_once_with_gits_message() {
        assert_eq!(
            revert_args("abc1234def"),
            ["revert", "--no-edit", "abc1234def"]
        );
    }

    #[test]
    fn a_hard_reset_asks_with_the_short_hash_and_the_files_that_are_lost() {
        let (heading, question) = hard_reset_question("abc1234def5678", 3);
        assert_eq!(heading, "Reset hard");
        assert_eq!(
            question,
            "Reset hard to abc1234? 3 files with uncommitted changes are thrown away."
        );
        assert_eq!(
            hard_reset_question("abc1234def5678", 1).1,
            "Reset hard to abc1234? 1 file with uncommitted changes is thrown away."
        );
        assert_eq!(
            hard_reset_question("abc", 0).1,
            "Reset hard to abc? No file has uncommitted changes."
        );
    }
}
