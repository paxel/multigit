//! Back to the main branch from a branch whose upstream is gone: switch
//! to it, pull, and delete the branch that was left when it is merged.

use crate::domain::remote::remote_of;
use crate::domain::repo::Snapshot;
use crate::domain::services::MergedPr;
use crate::domain::status::{Head, RepoState, Upstream};

/// What happens when local changes stop the switch to the main branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalChanges {
    /// The way back stops there and says so: the offer to stash follows.
    Stop,
    /// Everything is stashed first, untracked files too.
    Stash,
    /// The repository is left as it is, which is no failure.
    Skip,
}

/// One way back to the main branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackToMain {
    /// The remote whose default branch is the main branch.
    pub remote: String,
    /// The branch that is left, and deleted when it is merged.
    pub old: String,
    pub changes: LocalChanges,
    /// The last commit of the branch's merged pull request: a branch whose
    /// tip is that one is deleted with `-D`, a squash merge too.
    pub merged_head: Option<String>,
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

/// The remote whose default branch is the main branch: the one of the
/// upstream that is gone, else `origin`.
fn main_remote(snapshot: &Snapshot) -> &str {
    snapshot
        .status
        .tracking
        .as_deref()
        .and_then(|branch| remote_of(&snapshot.remotes, branch))
        .map_or("origin", |remote| remote.name.as_str())
}

/// `main` of `origin/main`, when that is a branch of `remote`.
fn local_name<'a>(branch: &'a str, remote: &str) -> Option<&'a str> {
    branch
        .strip_prefix(remote)
        .and_then(|rest| rest.strip_prefix('/'))
        .filter(|name| !name.is_empty())
}

/// The main branch as the clone knows it: what `<remote>/HEAD` names.
/// `None` when the clone does not know it.
pub fn known_main(snapshot: &Snapshot) -> Option<&str> {
    let remote = main_remote(snapshot);
    snapshot
        .remote_heads
        .iter()
        .find_map(|head| local_name(head, remote))
}

/// The way back to main for the repository of `snapshot`: only from a
/// branch whose upstream is gone or whose pull request is `merged`, which
/// is not the main branch itself, and while no operation is stopped.
pub fn way_back(
    snapshot: &Snapshot,
    merged: Option<&MergedPr>,
    changes: LocalChanges,
) -> Option<BackToMain> {
    let Head::Branch(old) = &snapshot.status.head else {
        return None;
    };
    let gone = snapshot.status.upstream == Upstream::Gone || merged.is_some();
    if !gone || snapshot.state != RepoState::Normal || known_main(snapshot) == Some(old.as_str()) {
        return None;
    }
    Some(BackToMain {
        remote: main_remote(snapshot).to_owned(),
        old: old.clone(),
        changes,
        merged_head: merged.map(|pr| pr.head.clone()).filter(|h| !h.is_empty()),
    })
}

/// The repository of `snapshot` can go back to main.
pub fn can_go_back(snapshot: &Snapshot, merged: Option<&MergedPr>) -> bool {
    way_back(snapshot, merged, LocalChanges::Stop).is_some()
}

/// Why Back to main, run on many repositories, skips the one of
/// `snapshot`; `None` where it goes back.
pub fn back_skip(snapshot: &Snapshot, merged: Option<&MergedPr>) -> Option<&'static str> {
    if can_go_back(snapshot, merged) {
        return None;
    }
    Some(if !matches!(snapshot.status.head, Head::Branch(_)) {
        "not on a branch"
    } else if snapshot.status.upstream != Upstream::Gone && merged.is_none() {
        "the upstream is not gone"
    } else if snapshot.state != RepoState::Normal {
        "an operation is in progress"
    } else {
        "on the main branch"
    })
}

/// What a click on `upstream gone` or `merged #12` does, for the hover
/// text.
pub fn back_hint(snapshot: &Snapshot) -> String {
    let main = known_main(snapshot).unwrap_or("main");
    format!("Back to {main}: switch, pull, delete the merged branch")
}

/// What the card says for the upstream of a branch whose pull request is
/// merged.
pub fn merged_text(pr: &MergedPr) -> String {
    format!("merged #{}", pr.number)
}

/// The way back as the output panel names it: its git commands, the main
/// branch unnamed while the clone does not know it.
pub fn back_line(main: Option<&str>, back: &BackToMain) -> String {
    let main = main.unwrap_or("<main>");
    let stash = match back.changes {
        LocalChanges::Stash => "stash push --include-untracked && git ",
        LocalChanges::Stop | LocalChanges::Skip => "",
    };
    let delete = if back.merged_head.is_some() {
        "-D"
    } else {
        "-d"
    };
    format!(
        "{stash}switch {main} && git pull --ff-only && git branch {delete} {}",
        back.old
    )
}

/// The query for the default branch of `remote` as the clone knows it.
pub fn head_args(remote: &str) -> Vec<String> {
    let head = format!("refs/remotes/{remote}/HEAD");
    words(&["symbolic-ref", "--short", &head])
}

/// The main branch in the output of [`head_args`]: `main` of `origin/main`.
pub fn parse_head(output: &str, remote: &str) -> Option<String> {
    local_name(output.trim(), remote).map(str::to_owned)
}

/// The command that asks `remote` for its default branch and notes it in
/// the clone.
pub fn ask_head_args(remote: &str) -> Vec<String> {
    words(&["remote", "set-head", remote, "--auto"])
}

/// The query whether the local branch `main` exists.
pub fn local_args(main: &str) -> Vec<String> {
    let branch = format!("refs/heads/{main}");
    words(&["show-ref", "--verify", "--quiet", &branch])
}

/// The switch to `main`. Where there is no local branch of that name, it
/// is made tracking the one of `remote`: named, because with several
/// remotes git does not guess.
pub fn switch_args(main: &str, remote: &str, local: bool) -> Vec<String> {
    if local {
        words(&["switch", "--no-guess", main])
    } else {
        let tracked = format!("{remote}/{main}");
        words(&["switch", "--create", main, "--track", &tracked])
    }
}

/// The pull on the main branch: fast-forward only.
pub fn pull_args() -> Vec<String> {
    words(&["pull", "--ff-only"])
}

/// The command that deletes `old` when git sees it as merged.
pub fn delete_args(old: &str) -> Vec<String> {
    words(&["branch", "-d", old])
}

/// The command that deletes `old` whatever git sees: for a branch whose
/// merged pull request ends on its tip, a squash merge too.
pub fn force_delete_args(old: &str) -> Vec<String> {
    words(&["branch", "-D", old])
}

/// The query for the tip of `old`.
pub fn tip_args(old: &str) -> Vec<String> {
    let branch = format!("refs/heads/{old}");
    words(&["rev-parse", "--verify", "--quiet", &branch])
}

/// What the output panel says when the branch has commits after its
/// merged pull request: `-D` would lose them.
pub fn not_merged_tip_line(old: &str) -> String {
    format!(
        "{old} has commits after its merged pull request: only deleted when git sees it as merged."
    )
}

/// The query whether `old` is merged into what is checked out: it exits
/// with 0 when it is and with 1 when it is not.
pub fn merged_args(old: &str) -> Vec<String> {
    words(&["merge-base", "--is-ancestor", old, "HEAD"])
}

/// The query for local changes: it prints a line for each.
pub fn changes_args() -> Vec<String> {
    words(&["status", "--porcelain"])
}

/// What the output panel says when nobody knows the main branch.
pub fn unknown_line(remote: &str) -> String {
    format!("The main branch of {remote} is not known")
}

/// What the output panel says when the branch to leave is the main branch.
pub fn is_main_line(old: &str, remote: &str) -> String {
    format!("{old} is the main branch of {remote}")
}

/// What the output panel says when the branch that was left stays.
pub fn kept_line(old: &str) -> String {
    format!("{old} is kept: git does not see it as merged.")
}

/// What the output panel says for the repository `name` that was skipped.
pub fn skipped_line(name: &str) -> String {
    format!("{name}: local changes, skipped")
}

const STOPPED: &str = "Local changes stop the checkout of ";

/// What the output panel says when local changes stop the switch to
/// `main`. git says so in the user's language; this line is the same in
/// all of them.
pub fn stopped_line(main: &str) -> String {
    format!("{STOPPED}{main}.")
}

/// The line of [`stopped_line`] in what a way back printed, when local
/// changes stopped it.
pub fn stopped_in(error: &str) -> Option<&str> {
    error.lines().find(|line| line.starts_with(STOPPED))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::remote::Remote;
    use crate::domain::status::{Counts, Status};

    fn snapshot(head: Head, upstream: Upstream, tracking: Option<&str>) -> Snapshot {
        let mut snapshot = Snapshot::of(Status {
            head,
            upstream,
            tracking: tracking.map(str::to_owned),
            counts: Counts::default(),
            changed_paths: Vec::new(),
        });
        snapshot.remotes = ["origin", "team/fork"]
            .iter()
            .map(|name| Remote {
                name: (*name).to_owned(),
                url: String::new(),
            })
            .collect();
        snapshot
    }

    fn gone(branch: &str, tracking: &str) -> Snapshot {
        snapshot(Head::Branch(branch.into()), Upstream::Gone, Some(tracking))
    }

    #[test]
    fn the_main_branch_is_what_the_head_of_the_gone_upstreams_remote_names() {
        let mut snap = gone("topic", "origin/topic");
        assert_eq!(known_main(&snap), None);
        assert_eq!(
            back_hint(&snap),
            "Back to main: switch, pull, delete the merged branch"
        );
        snap.remote_heads = vec!["origin/trunk".into(), "team/fork/develop".into()];
        assert_eq!(known_main(&snap), Some("trunk"));
        assert_eq!(
            back_hint(&snap),
            "Back to trunk: switch, pull, delete the merged branch"
        );
        // The remote of the upstream that is gone, its name with a slash.
        snap.status.tracking = Some("team/fork/topic".into());
        assert_eq!(known_main(&snap), Some("develop"));
        let back = way_back(&snap, None, LocalChanges::Stop).unwrap();
        assert_eq!(back.remote, "team/fork");
        assert_eq!(back.old, "topic");
        // An upstream on no remote: origin.
        snap.status.tracking = Some("elsewhere/topic".into());
        assert_eq!(known_main(&snap), Some("trunk"));
        assert_eq!(
            way_back(&snap, None, LocalChanges::Skip),
            Some(BackToMain {
                remote: "origin".into(),
                old: "topic".into(),
                changes: LocalChanges::Skip,
                merged_head: None,
            })
        );
    }

    #[test]
    fn only_a_branch_whose_upstream_is_gone_goes_back_to_main() {
        let mut snap = gone("topic", "origin/topic");
        assert!(
            can_go_back(&snap, None),
            "the main branch is asked for later"
        );
        snap.remote_heads = vec!["origin/main".into()];
        assert!(can_go_back(&snap, None));
        // The main branch itself lost its upstream.
        let mut main = gone("main", "origin/main");
        main.remote_heads = vec!["origin/main".into()];
        assert!(!can_go_back(&main, None));
        let mut stopped = snap.clone();
        stopped.state = RepoState::Rebasing;
        assert!(!can_go_back(&stopped, None));
        let tracking = Upstream::Tracking {
            ahead: 0,
            behind: 0,
        };
        for (head, upstream) in [
            (Head::Branch("topic".into()), Upstream::None),
            (Head::Branch("topic".into()), tracking),
            (Head::Detached("abc1234".into()), Upstream::Gone),
            (Head::Unborn("topic".into()), Upstream::Gone),
        ] {
            let other = snapshot(head, upstream, Some("origin/topic"));
            assert!(!can_go_back(&other, None), "{other:?}");
        }
    }

    #[test]
    fn back_to_main_on_many_says_why_it_skips() {
        let mut snap = gone("topic", "origin/topic");
        snap.remote_heads = vec!["origin/main".into()];
        assert_eq!(back_skip(&snap, None), None);
        let mut main = gone("main", "origin/main");
        main.remote_heads = vec!["origin/main".into()];
        assert_eq!(back_skip(&main, None), Some("on the main branch"));
        let mut stopped = snap.clone();
        stopped.state = RepoState::Rebasing;
        assert_eq!(
            back_skip(&stopped, None),
            Some("an operation is in progress")
        );
        let tracking = Upstream::Tracking {
            ahead: 0,
            behind: 0,
        };
        for upstream in [Upstream::None, tracking] {
            let other = snapshot(Head::Branch("topic".into()), upstream, None);
            assert_eq!(back_skip(&other, None), Some("the upstream is not gone"));
        }
        let detached = snapshot(Head::Detached("abc1234".into()), Upstream::Gone, None);
        assert_eq!(back_skip(&detached, None), Some("not on a branch"));
    }

    #[test]
    fn a_merged_pull_request_takes_a_branch_back_before_its_upstream_is_gone() {
        use crate::domain::services::MergedPr;
        let pr = MergedPr {
            number: 12,
            url: String::new(),
            head: "abc123".into(),
        };
        let tracking = Upstream::Tracking {
            ahead: 0,
            behind: 0,
        };
        let snap = snapshot(Head::Branch("topic".into()), tracking, Some("origin/topic"));
        assert!(!can_go_back(&snap, None));
        assert_eq!(back_skip(&snap, None), Some("the upstream is not gone"));
        let back = way_back(&snap, Some(&pr), LocalChanges::Stop).unwrap();
        assert_eq!(back.merged_head.as_deref(), Some("abc123"));
        assert_eq!(back_skip(&snap, Some(&pr)), None);
        assert_eq!(merged_text(&pr), "merged #12");
        assert_eq!(
            back_line(Some("main"), &back),
            "switch main && git pull --ff-only && git branch -D topic"
        );
        assert_eq!(
            force_delete_args("topic"),
            words(&["branch", "-D", "topic"])
        );
        assert_eq!(
            tip_args("topic"),
            words(&["rev-parse", "--verify", "--quiet", "refs/heads/topic"])
        );
    }

    #[test]
    fn the_way_back_is_named_by_its_commands() {
        let mut back = BackToMain {
            remote: "origin".into(),
            old: "topic".into(),
            changes: LocalChanges::Stop,
            merged_head: None,
        };
        assert_eq!(
            back_line(Some("trunk"), &back),
            "switch trunk && git pull --ff-only && git branch -d topic"
        );
        assert_eq!(
            back_line(None, &back),
            "switch <main> && git pull --ff-only && git branch -d topic"
        );
        back.changes = LocalChanges::Stash;
        assert_eq!(
            back_line(Some("main"), &back),
            "stash push --include-untracked && git switch main && git pull --ff-only \
             && git branch -d topic"
        );
    }

    #[test]
    fn the_git_calls_of_the_way_back() {
        assert_eq!(
            head_args("origin").join(" "),
            "symbolic-ref --short refs/remotes/origin/HEAD"
        );
        assert_eq!(parse_head("origin/main\n", "origin"), Some("main".into()));
        assert_eq!(
            parse_head("team/fork/feature/x\n", "team/fork"),
            Some("feature/x".into())
        );
        assert_eq!(parse_head("", "origin"), None);
        assert_eq!(parse_head("origin/\n", "origin"), None);
        assert_eq!(parse_head("other/main\n", "origin"), None);
        assert_eq!(
            ask_head_args("origin").join(" "),
            "remote set-head origin --auto"
        );
        assert_eq!(
            local_args("main").join(" "),
            "show-ref --verify --quiet refs/heads/main"
        );
        assert_eq!(
            switch_args("main", "origin", true).join(" "),
            "switch --no-guess main"
        );
        assert_eq!(
            switch_args("main", "origin", false).join(" "),
            "switch --create main --track origin/main"
        );
        assert_eq!(pull_args().join(" "), "pull --ff-only");
        assert_eq!(delete_args("topic").join(" "), "branch -d topic");
        assert_eq!(
            merged_args("topic").join(" "),
            "merge-base --is-ancestor topic HEAD"
        );
        assert_eq!(changes_args().join(" "), "status --porcelain");
    }

    #[test]
    fn the_lines_of_the_way_back() {
        assert_eq!(
            unknown_line("origin"),
            "The main branch of origin is not known"
        );
        assert_eq!(
            is_main_line("main", "origin"),
            "main is the main branch of origin"
        );
        assert_eq!(
            kept_line("topic"),
            "topic is kept: git does not see it as merged."
        );
        assert_eq!(skipped_line("alpha"), "alpha: local changes, skipped");
        let printed = format!("error: lokale Änderungen\n{}\n", stopped_line("main"));
        assert_eq!(
            stopped_in(&printed),
            Some("Local changes stop the checkout of main.")
        );
        assert_eq!(stopped_in("fatal: invalid reference: main"), None);
    }
}
