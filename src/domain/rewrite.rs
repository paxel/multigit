//! Rewriting commits of the checked-out branch: what is offered, what git
//! is asked for, and whether a commit is already on the upstream branch.
//! Resetting the branch to a commit and reverting one are here too.

use crate::domain::details::LogEntry;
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
    /// Put what is staged into it; its message stays.
    AmendStaged,
}

impl RewriteAct {
    /// The deed, for the warning before a commit on the upstream branch
    /// is rewritten.
    pub fn doing(self) -> &'static str {
        match self {
            Self::Reword => "rewording",
            Self::Drop => "dropping",
            Self::AmendStaged => "amending",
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
    vec![note.map(str::to_owned).to_vec(), fold_args(hash, root)]
}

/// The rebase that folds a commit made for the older commit `hash` into
/// it, without an editor: the commits from `hash` on are put back, later
/// merges are made again, and uncommitted changes are put aside and
/// brought back. `root` says the commit is the first of the repository,
/// which has no parent to rebase on.
fn fold_args(hash: &str, root: bool) -> Vec<String> {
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
    rebase
}

/// The git commands that put what is staged into the commit `hash`, whose
/// message stays. The `newest` commit is amended. For an older one a
/// commit takes what is staged, and a rebase that needs no editor folds it
/// into the commit. Its message names the commit by its hash: by the
/// subject, as `git commit --fixup` writes it, git may fold it into
/// another commit with the same subject.
pub fn amend_staged_steps(hash: &str, newest: bool, root: bool) -> Vec<Vec<String>> {
    if newest {
        let amend = ["commit", "--amend", "--no-edit"];
        return vec![amend.map(str::to_owned).to_vec()];
    }
    let fixup = vec![
        "commit".to_owned(),
        "--message".to_owned(),
        format!("fixup! {hash}"),
    ];
    vec![fixup, fold_args(hash, root)]
}

/// The heading and the question before what is staged is put into the
/// commit `hash` that is on the upstream branch; `warning` says so.
pub fn amend_staged_question(hash: &str, warning: &str) -> (String, String) {
    let short = short(hash);
    (
        "Amend with staged".to_owned(),
        format!("Amend {short} with what is staged? {warning}"),
    )
}

/// Which message the commit keeps that a commit and its parent are melded
/// into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeldKeep {
    /// The parent's: a plain fixup.
    Parent,
    /// That of the commit that is melded into its parent.
    This,
    /// Both, edited in the commit box.
    Both,
}

impl MeldKeep {
    /// In the order of the menu; the first is what Enter takes.
    pub const ALL: [Self; 3] = [Self::Parent, Self::This, Self::Both];

    /// As the menu names it, with the subject of the parent and of the
    /// commit.
    pub fn label(self, parent_subject: &str, subject: &str) -> String {
        match self {
            Self::Parent => format!("Keep \"{parent_subject}\""),
            Self::This => format!("Keep \"{subject}\""),
            Self::Both => "Both, edit\u{2026}".to_owned(),
        }
    }
}

/// The parent of the commit `hash` among the listed `commits`, when the
/// commit can be melded into it: neither of the two is a merge, and the
/// parent is listed, which it is not at the end of what was read.
pub fn meld_parent<'a>(commits: &'a [LogEntry], hash: &str) -> Option<&'a LogEntry> {
    let commit = commits.iter().find(|c| c.hash == hash && !c.merge)?;
    let parent = commit.parent.as_deref()?;
    commits.iter().find(|c| c.hash == parent && !c.merge)
}

/// The deed, for the warning before a commit is melded into a parent that
/// is on the upstream branch.
pub const MELDING: &str = "melding";

/// What git said about a commit and its parent before they are melded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeldFacts {
    /// The parent is on the upstream branch.
    pub pushed: bool,
    /// The whole message of the parent.
    pub parent_message: String,
    /// The whole message of the commit.
    pub message: String,
}

/// What stands over the menu and the commit box while the commit `hash`
/// is melded into its parent `parent`.
pub fn meld_title(hash: &str, parent: &str) -> String {
    format!("Meld {} into {}", short(hash), short(parent))
}

/// Both messages for the commit box: the parent's, a blank line, the
/// commit's.
pub fn meld_both(parent_message: &str, message: &str) -> String {
    format!("{}\n\n{}", parent_message.trim_end(), message.trim_end())
}

/// A meld as the output panel names it: the two git commands it is made
/// of, the new commit unnamed.
pub fn meld_line(hash: &str) -> String {
    let short = short(hash);
    format!(
        "commit-tree {short}^{{tree}} && git rebase --autostash --rebase-merges --onto <melded> {short}"
    )
}

/// The query for the whole message of the commit `hash`.
pub fn message_args(hash: &str) -> Vec<String> {
    ["log", "-1", "--format=%B", hash]
        .map(str::to_owned)
        .to_vec()
}

/// The query for the parent of the commit `hash`, as
/// [`parse_meld_parent`] reads it: its own parents, then who wrote it,
/// with which address and when, each on a line.
pub fn meld_parent_args(hash: &str) -> Vec<String> {
    vec![
        "show".to_owned(),
        "-s".to_owned(),
        "--date=raw".to_owned(),
        "--format=%P%n%an%n%ae%n%ad".to_owned(),
        format!("{hash}^"),
    ]
}

/// The commit another one is melded into: what the melded commit takes
/// from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeldParent {
    /// Its parents; none for the first commit of the repository.
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// When it was written, as git takes it back: seconds and time zone.
    pub date: String,
}

/// The parent in the output of the [`meld_parent_args`] query.
pub fn parse_meld_parent(output: &str) -> Option<MeldParent> {
    let mut lines = output.lines();
    let parents = lines
        .next()?
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let author = lines.next()?.to_owned();
    let email = lines.next()?.to_owned();
    let date = lines.next().filter(|d| !d.trim().is_empty())?.to_owned();
    Some(MeldParent {
        parents,
        author,
        email,
        date,
    })
}

/// The git command that writes the melded commit: the files as they are
/// after the commit `hash`, on the `parents` of its parent, with the
/// message in `file`. It prints the hash of the new commit and moves
/// nothing.
pub fn meld_commit_args(hash: &str, parents: &[String], file: &str) -> Vec<String> {
    let mut args = vec!["commit-tree".to_owned(), format!("{hash}^{{tree}}")];
    for parent in parents {
        args.extend(["-p".to_owned(), parent.clone()]);
    }
    args.extend(["-F".to_owned(), file.to_owned()]);
    args
}

/// The git command that puts the branch on the melded commit `melded`:
/// the commits after `hash` follow it, as after a drop.
pub fn meld_rebase_args(melded: &str, hash: &str) -> Vec<String> {
    [
        "rebase",
        "--autostash",
        "--rebase-merges",
        "--onto",
        melded,
        hash,
    ]
    .map(str::to_owned)
    .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meld_offers_the_parents_message_first_then_the_commits_then_both() {
        let labels: Vec<String> = MeldKeep::ALL
            .iter()
            .map(|keep| keep.label("Add the thing", "Fix a typo"))
            .collect();
        assert_eq!(
            labels,
            [
                "Keep \"Add the thing\"",
                "Keep \"Fix a typo\"",
                "Both, edit\u{2026}"
            ]
        );
        assert_eq!(MeldKeep::ALL[0], MeldKeep::Parent);
        assert_eq!(
            meld_title("abc1234def5678", "fed9876cba4321"),
            "Meld abc1234 into fed9876"
        );
        assert_eq!(
            meld_both("Add the thing\n\nWith a body.\n", "Fix a typo\n"),
            "Add the thing\n\nWith a body.\n\nFix a typo"
        );
        assert_eq!(
            upstream_warning(Some("origin/main"), MELDING),
            "This commit is already on origin/main; melding it needs a force push."
        );
        assert_eq!(
            meld_line("abc1234def5678"),
            "commit-tree abc1234^{tree} && git rebase --autostash --rebase-merges \
             --onto <melded> abc1234"
        );
    }

    #[test]
    fn a_commit_is_melded_into_a_listed_parent_and_merges_are_left_out() {
        let commits = crate::domain::details::parse_log(
            "aaaa\taa\tAda\t5\tthen\t\tNewest\tbbbb\n\
             bbbb\tbb\tAda\t4\tthen\t\tMerge side\tcccc 9999\n\
             cccc\tcc\tAda\t3\tthen\t\tFix a typo\tdddd\n\
             dddd\tdd\tAda\t2\tthen\t\tAdd the thing\teeee\n\
             eeee\tee\tAda\t1\tthen\t\tFirst\t\n",
        );
        let parent = |hash: &str| meld_parent(&commits, hash).map(|c| c.subject.as_str());
        // Not into a merge, and a merge into nothing.
        assert_eq!(parent("aaaa"), None);
        assert_eq!(parent("bbbb"), None);
        assert_eq!(parent("cccc"), Some("Add the thing"));
        assert_eq!(parent("dddd"), Some("First"));
        // The first commit of the repository has no parent.
        assert_eq!(parent("eeee"), None);
        assert_eq!(parent("ffff"), None);
        // A parent that was not read yet is not there to meld into.
        assert_eq!(
            meld_parent(commits.get(..3).unwrap(), "cccc").map(|c| c.hash.as_str()),
            None
        );
    }

    #[test]
    fn a_meld_is_a_commit_of_the_later_files_on_the_parents_parents_and_a_rebase() {
        assert_eq!(
            message_args("abc1234def"),
            ["log", "-1", "--format=%B", "abc1234def"]
        );
        assert_eq!(
            meld_parent_args("abc1234def"),
            [
                "show",
                "-s",
                "--date=raw",
                "--format=%P%n%an%n%ae%n%ad",
                "abc1234def^"
            ]
        );
        let parent = parse_meld_parent("1111 2222\nAda L\nada@x\n1577948400 +0300\n").unwrap();
        assert_eq!(parent.parents, ["1111", "2222"]);
        assert_eq!(
            (parent.author.as_str(), parent.email.as_str()),
            ("Ada L", "ada@x")
        );
        assert_eq!(parent.date, "1577948400 +0300");
        // The first commit of the repository has no parents.
        let root = parse_meld_parent("\nAda\nada@x\n1 +0000\n").unwrap();
        assert!(root.parents.is_empty());
        assert_eq!(root.author, "Ada");
        assert_eq!(parse_meld_parent(""), None);
        assert_eq!(parse_meld_parent("1111\nAda\nada@x\n"), None);

        assert_eq!(
            meld_commit_args("abc1234def", &parent.parents, "/tmp/m.txt"),
            [
                "commit-tree",
                "abc1234def^{tree}",
                "-p",
                "1111",
                "-p",
                "2222",
                "-F",
                "/tmp/m.txt"
            ]
        );
        assert_eq!(
            meld_commit_args("abc1234def", &[], "/tmp/m.txt"),
            ["commit-tree", "abc1234def^{tree}", "-F", "/tmp/m.txt"]
        );
        assert_eq!(
            meld_rebase_args("fed9876", "abc1234def"),
            [
                "rebase",
                "--autostash",
                "--rebase-merges",
                "--onto",
                "fed9876",
                "abc1234def"
            ]
        );
    }

    #[test]
    fn a_commit_is_asked_for_on_the_upstream_branch_by_its_hash() {
        assert_eq!(
            on_upstream_args("abc1234def"),
            ["merge-base", "--is-ancestor", "abc1234def", "@{upstream}"]
        );
        assert_eq!(RewriteAct::Reword.doing(), "rewording");
        assert_eq!(RewriteAct::Drop.doing(), "dropping");
        assert_eq!(RewriteAct::AmendStaged.doing(), "amending");
    }

    #[test]
    fn what_is_staged_goes_into_a_commit_by_an_amend_or_a_fixup_named_by_hash() {
        // The newest commit is amended, and keeps its message.
        assert_eq!(
            amend_staged_steps("abc1234def", true, false),
            [["commit", "--amend", "--no-edit"]]
        );
        // An older one gets a commit that names it, and a rebase folds it in.
        let steps = amend_staged_steps("abc1234def", false, false);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0], ["commit", "--message", "fixup! abc1234def"]);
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
        let steps = amend_staged_steps("abc1234def", false, true);
        assert_eq!(steps[0], ["commit", "--message", "fixup! abc1234def"]);
        assert_eq!(steps[1].last().map(String::as_str), Some("--root"));
        assert_eq!(steps[1].len(), 8);
        // It asks only for a commit that is on the upstream branch.
        let warning = upstream_warning(Some("origin/main"), RewriteAct::AmendStaged.doing());
        let (heading, question) = amend_staged_question("abc1234def5678", &warning);
        assert_eq!(heading, "Amend with staged");
        assert_eq!(
            question,
            "Amend abc1234 with what is staged? \
             This commit is already on origin/main; amending it needs a force push."
        );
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
