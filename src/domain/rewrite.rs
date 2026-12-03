//! Rewriting commits of the checked-out branch: what is offered, what git
//! is asked for, and whether a commit is already on the upstream branch.
//! Resetting the branch to a commit and reverting one are here too.

use crate::domain::status::{Head, RepoState, Upstream};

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

#[cfg(test)]
mod tests {
    use super::*;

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
