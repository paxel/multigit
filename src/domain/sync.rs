//! Pull and Push in the repository view: what each does in the state the
//! branch is in, and what git is asked for.

use crate::domain::repo::Snapshot;
use crate::domain::status::{Head, RepoState, Upstream};

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

/// Pull: only what can be fast-forwarded.
pub fn pull_args() -> Vec<String> {
    words(&["pull", "--ff-only"])
}

/// git refused to pull because the branch and its upstream both moved.
pub fn both_moved(error: &str) -> bool {
    error.contains("Not possible to fast-forward")
        || error.contains("Diverging branches can't be fast-forwarded")
}

/// How to pull when the branch and its upstream both moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reconcile {
    Rebase,
    Merge,
}

impl Reconcile {
    pub const ALL: [Self; 2] = [Self::Rebase, Self::Merge];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rebase => "Rebase onto upstream",
            Self::Merge => "Merge upstream",
        }
    }

    /// Local changes are stashed and put back. A rebase keeps the local
    /// merge commits; a merge takes git's message and opens no editor.
    pub fn args(self) -> Vec<String> {
        match self {
            Self::Rebase => words(&["pull", "--rebase=merges", "--autostash"]),
            Self::Merge => words(&["pull", "--no-rebase", "--no-edit", "--autostash"]),
        }
    }
}

/// What stands over the question how to pull.
pub const RECONCILE_TITLE: &str = "The branch and its upstream both moved";

/// Where a branch without upstream is published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Publish {
    /// On this remote.
    To(String),
    /// On one of these: the user is asked.
    Ask(Vec<String>),
    /// The repository has no remote.
    Cannot,
}

/// The remote a branch is published on, of the remotes with these names:
/// `origin` when there is one, else the only remote.
pub fn publish_remote(names: &[String]) -> Publish {
    match names {
        [] => Publish::Cannot,
        [only] => Publish::To(only.clone()),
        _ => match names.iter().find(|name| name.as_str() == "origin") {
            Some(origin) => Publish::To(origin.clone()),
            None => Publish::Ask(names.to_vec()),
        },
    }
}

/// Push the checked-out branch to `remote` under its name and make that
/// its upstream.
pub fn publish_args(remote: &str) -> Vec<String> {
    words(&["push", "-u", remote, "HEAD"])
}

/// What stands over the question which remote a branch is published on.
pub fn publish_title(branch: &str) -> String {
    format!("Publish {branch} to")
}

pub fn push_args() -> Vec<String> {
    words(&["push"])
}

/// Replace the upstream branch, unless it holds a commit the local branch
/// never had: one fetched in the background does not count as seen.
pub fn force_push_args() -> Vec<String> {
    words(&["push", "--force-with-lease", "--force-if-includes"])
}

/// The heading and the question before a force push.
pub fn force_push_question(branch: &str, upstream: &str, behind: u32) -> (String, String) {
    let replaced = if behind == 1 {
        format!("1 commit on {upstream} is replaced.")
    } else {
        format!("{behind} commits on {upstream} are replaced.")
    };
    (
        "Force push".to_owned(),
        format!("Force push {branch} to {upstream}? {replaced}"),
    )
}

const STOPPED: &str = "Not while an operation is stopped";
const NO_BRANCH: &str = "No branch is checked out";
const GONE: &str = "The upstream branch is gone";

/// What Pull does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    /// It fast-forwards.
    FastForward,
    /// Both moved: it asks how.
    Ask,
    /// Nothing, and why.
    No(&'static str),
}

/// What Pull does in the repository of `snapshot`.
pub fn pull_way(snapshot: &Snapshot) -> Pull {
    if snapshot.state != RepoState::Normal {
        return Pull::No(STOPPED);
    }
    if matches!(snapshot.status.head, Head::Detached(_)) {
        return Pull::No(NO_BRANCH);
    }
    match snapshot.status.upstream {
        Upstream::None => Pull::No("The branch has no upstream"),
        Upstream::Gone => Pull::No(GONE),
        Upstream::Tracking { ahead, behind } if ahead > 0 && behind > 0 => Pull::Ask,
        // The known numbers may be old: git says when nothing is new.
        Upstream::Tracking { .. } => Pull::FastForward,
    }
}

/// What Push does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Push {
    /// It pushes.
    Plain,
    /// The branch parted from its upstream, which has this many commits
    /// the branch has not: it asks, and replaces them.
    Force { behind: u32 },
    /// The branch has no upstream: it is published on this remote.
    Publish(String),
    /// The same, and these remotes are asked for.
    AskRemote(Vec<String>),
    /// Nothing, and why.
    No(&'static str),
}

impl Push {
    /// How the button reads.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Force { .. } => "Force push",
            _ => "Push",
        }
    }
}

/// What Push does in the repository of `snapshot`.
pub fn push_way(snapshot: &Snapshot) -> Push {
    if snapshot.state != RepoState::Normal {
        return Push::No(STOPPED);
    }
    match snapshot.status.head {
        Head::Detached(_) => return Push::No(NO_BRANCH),
        Head::Unborn(_) => return Push::No("The branch has no commit yet"),
        Head::Branch(_) => {}
    }
    match snapshot.status.upstream {
        Upstream::None => {
            let names: Vec<String> = snapshot.remotes.iter().map(|r| r.name.clone()).collect();
            match publish_remote(&names) {
                Publish::To(remote) => Push::Publish(remote),
                Publish::Ask(remotes) => Push::AskRemote(remotes),
                Publish::Cannot => Push::No("The repository has no remote"),
            }
        }
        Upstream::Gone => Push::No(GONE),
        Upstream::Tracking { behind: 0, .. } => Push::Plain,
        Upstream::Tracking { ahead: 0, .. } => Push::No("Nothing to push; the branch is behind"),
        Upstream::Tracking { behind, .. } => Push::Force { behind },
    }
}

/// The branch of `snapshot` has no upstream and Push would publish it.
pub fn can_publish(snapshot: &Snapshot) -> bool {
    matches!(push_way(snapshot), Push::Publish(_) | Push::AskRemote(_))
}

/// The remote that Publish, run on many repositories, publishes the
/// branch of `snapshot` on, or why it skips that repository: nobody is
/// asked for a remote there.
pub fn publish_unasked(snapshot: &Snapshot) -> Result<String, &'static str> {
    match push_way(snapshot) {
        Push::Publish(remote) => Ok(remote),
        Push::AskRemote(_) => Err("several remotes and no origin"),
        Push::Plain | Push::Force { .. } | Push::No(_) => Err(not_new(snapshot)),
    }
}

/// Why the branch of `snapshot` is not one to publish.
fn not_new(snapshot: &Snapshot) -> &'static str {
    if snapshot.state != RepoState::Normal {
        return "an operation is in progress";
    }
    match snapshot.status.head {
        Head::Detached(_) => "not on a branch",
        Head::Unborn(_) => "the branch has no commit yet",
        Head::Branch(_) if snapshot.status.upstream == Upstream::None => "no remote",
        Head::Branch(_) => "the branch has an upstream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::remote::Remote;
    use crate::domain::status::{Counts, Status};

    fn names(names: &[&str]) -> Vec<String> {
        words(names)
    }

    fn snapshot(head: Head, upstream: Upstream, remotes: &[&str]) -> Snapshot {
        let mut snap = Snapshot::of(Status {
            head,
            upstream,
            tracking: None,
            counts: Counts::default(),
            changed_paths: vec![],
        });
        snap.remotes = remotes
            .iter()
            .map(|name| Remote {
                name: (*name).to_owned(),
                url: String::new(),
            })
            .collect();
        snap
    }

    fn on_main(upstream: Upstream) -> Snapshot {
        snapshot(Head::Branch("main".into()), upstream, &["origin"])
    }

    #[test]
    fn a_branch_is_published_on_origin_or_the_only_remote() {
        assert_eq!(publish_remote(&[]), Publish::Cannot);
        assert_eq!(
            publish_remote(&names(&["fork"])),
            Publish::To("fork".into())
        );
        assert_eq!(
            publish_remote(&names(&["fork", "origin", "mirror"])),
            Publish::To("origin".into())
        );
        assert_eq!(
            publish_remote(&names(&["fork", "mirror"])),
            Publish::Ask(names(&["fork", "mirror"]))
        );
        assert_eq!(publish_args("fork").join(" "), "push -u fork HEAD");
        assert_eq!(publish_title("topic"), "Publish topic to");
    }

    #[test]
    fn pull_fast_forwards_and_asks_when_both_moved() {
        let way = |ahead, behind| pull_way(&on_main(Upstream::Tracking { ahead, behind }));
        assert_eq!(way(0, 0), Pull::FastForward);
        assert_eq!(way(0, 3), Pull::FastForward);
        assert_eq!(way(2, 0), Pull::FastForward);
        assert_eq!(way(2, 3), Pull::Ask);
        assert!(matches!(pull_way(&on_main(Upstream::None)), Pull::No(_)));
        assert_eq!(pull_way(&on_main(Upstream::Gone)), Pull::No(GONE));
        let detached = snapshot(
            Head::Detached("abc1234".into()),
            Upstream::None,
            &["origin"],
        );
        assert_eq!(pull_way(&detached), Pull::No(NO_BRANCH));
        let mut stopped = on_main(Upstream::Tracking {
            ahead: 0,
            behind: 1,
        });
        stopped.state = RepoState::Rebasing;
        assert_eq!(pull_way(&stopped), Pull::No(STOPPED));

        assert_eq!(pull_args().join(" "), "pull --ff-only");
        assert_eq!(
            Reconcile::Rebase.args().join(" "),
            "pull --rebase=merges --autostash"
        );
        assert_eq!(
            Reconcile::Merge.args().join(" "),
            "pull --no-rebase --no-edit --autostash"
        );
        assert_eq!(
            Reconcile::ALL.map(Reconcile::label),
            ["Rebase onto upstream", "Merge upstream"]
        );
    }

    #[test]
    fn git_saying_that_both_moved_is_known() {
        assert!(both_moved(
            "hint: Diverging branches can't be fast-forwarded, you need to either:\n\
             fatal: Not possible to fast-forward, aborting."
        ));
        assert!(both_moved("fatal: Not possible to fast-forward, aborting."));
        assert!(!both_moved("fatal: unable to access 'https://x/': 403"));
        assert!(!both_moved(""));
    }

    #[test]
    fn push_follows_the_state_of_the_branch() {
        let way = |ahead, behind| push_way(&on_main(Upstream::Tracking { ahead, behind }));
        assert_eq!(way(2, 0), Push::Plain);
        assert_eq!(way(0, 0), Push::Plain);
        assert_eq!(way(2, 3), Push::Force { behind: 3 });
        assert_eq!(way(0, 3), Push::No("Nothing to push; the branch is behind"));
        assert_eq!(push_way(&on_main(Upstream::Gone)), Push::No(GONE));
        assert_eq!(way(2, 3).label(), "Force push");
        assert_eq!(way(2, 0).label(), "Push");
        assert_eq!(way(0, 3).label(), "Push");

        // Without upstream the branch is published.
        let new = |remotes: &[&str]| {
            push_way(&snapshot(
                Head::Branch("topic".into()),
                Upstream::None,
                remotes,
            ))
        };
        assert_eq!(new(&["origin", "fork"]), Push::Publish("origin".into()));
        assert_eq!(new(&["fork"]), Push::Publish("fork".into()));
        assert_eq!(
            new(&["fork", "mirror"]),
            Push::AskRemote(names(&["fork", "mirror"]))
        );
        assert_eq!(new(&[]), Push::No("The repository has no remote"));
        assert_eq!(new(&["origin"]).label(), "Push");

        // No branch, no commit, or in the middle of something: nothing.
        let detached = snapshot(
            Head::Detached("abc1234".into()),
            Upstream::None,
            &["origin"],
        );
        assert_eq!(push_way(&detached), Push::No(NO_BRANCH));
        let unborn = snapshot(Head::Unborn("main".into()), Upstream::None, &["origin"]);
        assert!(matches!(push_way(&unborn), Push::No(_)));
        let mut stopped = on_main(Upstream::Tracking {
            ahead: 1,
            behind: 0,
        });
        stopped.state = RepoState::Merging;
        assert_eq!(push_way(&stopped), Push::No(STOPPED));
    }

    #[test]
    fn publish_on_many_names_the_remote_or_why_it_skips() {
        let new =
            |remotes: &[&str]| snapshot(Head::Branch("topic".into()), Upstream::None, remotes);
        assert_eq!(publish_unasked(&new(&["origin"])), Ok("origin".into()));
        assert_eq!(
            publish_unasked(&new(&["fork", "origin"])),
            Ok("origin".into())
        );
        assert_eq!(publish_unasked(&new(&["fork"])), Ok("fork".into()));
        // Nobody is asked.
        assert_eq!(
            publish_unasked(&new(&["fork", "mirror"])),
            Err("several remotes and no origin")
        );
        assert_eq!(publish_unasked(&new(&[])), Err("no remote"));
        let tracking = Upstream::Tracking {
            ahead: 1,
            behind: 0,
        };
        for upstream in [tracking, Upstream::Gone] {
            let has = snapshot(Head::Branch("topic".into()), upstream, &["origin"]);
            assert_eq!(publish_unasked(&has), Err("the branch has an upstream"));
        }
        let detached = snapshot(
            Head::Detached("abc1234".into()),
            Upstream::None,
            &["origin"],
        );
        assert_eq!(publish_unasked(&detached), Err("not on a branch"));
        let unborn = snapshot(Head::Unborn("main".into()), Upstream::None, &["origin"]);
        assert_eq!(
            publish_unasked(&unborn),
            Err("the branch has no commit yet")
        );
        let mut stopped = new(&["origin"]);
        stopped.state = RepoState::Merging;
        assert_eq!(
            publish_unasked(&stopped),
            Err("an operation is in progress")
        );
    }

    #[test]
    fn a_branch_without_upstream_on_a_remote_can_be_published() {
        let new =
            |remotes: &[&str]| snapshot(Head::Branch("topic".into()), Upstream::None, remotes);
        assert!(can_publish(&new(&["origin"])));
        assert!(can_publish(&new(&["fork", "mirror"])));
        assert!(!can_publish(&new(&[])));
        let detached = snapshot(
            Head::Detached("abc1234".into()),
            Upstream::None,
            &["origin"],
        );
        assert!(!can_publish(&detached));
        let unborn = snapshot(Head::Unborn("main".into()), Upstream::None, &["origin"]);
        assert!(!can_publish(&unborn));
        let mut stopped = new(&["origin"]);
        stopped.state = RepoState::Rebasing;
        assert!(!can_publish(&stopped));
        // A branch with an upstream is pushed, not published.
        assert!(!can_publish(&on_main(Upstream::Tracking {
            ahead: 1,
            behind: 0,
        })));
        assert!(!can_publish(&on_main(Upstream::Gone)));
    }

    #[test]
    fn a_force_push_says_what_it_replaces() {
        assert_eq!(push_args().join(" "), "push");
        assert_eq!(
            force_push_args().join(" "),
            "push --force-with-lease --force-if-includes"
        );
        let (heading, question) = force_push_question("main", "origin/main", 1);
        assert_eq!(heading, "Force push");
        assert_eq!(
            question,
            "Force push main to origin/main? 1 commit on origin/main is replaced."
        );
        assert_eq!(
            force_push_question("topic", "fork/topic", 3).1,
            "Force push topic to fork/topic? 3 commits on fork/topic are replaced."
        );
    }
}
