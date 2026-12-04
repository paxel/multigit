//! What the board knows about one repository after a probe.

use crate::domain::completion::RepoRefs;
use crate::domain::remote::{Remote, remote_of};
use crate::domain::status::{RepoState, Status};
use std::cmp::Ordering;

/// A branch or tag with the commit it leads to and its date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatedRef {
    pub name: String,
    /// Full hash of the commit (for an annotated tag: the tagged commit).
    pub commit: String,
    /// Seconds since the epoch: when the tag was made, or the branch's last
    /// commit.
    pub date: i64,
}

/// The branches and tags of a repository with commit and date.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DatedRefs {
    pub branches: Vec<DatedRef>,
    pub remote_branches: Vec<DatedRef>,
    pub tags: Vec<DatedRef>,
}

/// The checked-out commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// Full hash.
    pub hash: String,
    /// The hash as git abbreviates it.
    pub short: String,
    /// First line of the message.
    pub subject: String,
}

impl Commit {
    /// From a line of `git log --format=%H%x09%h%x09%s`.
    pub fn parse(line: &str) -> Option<Self> {
        let mut fields = line.trim_end_matches(['\n', '\r']).splitn(3, '\t');
        let hash = fields.next().filter(|h| !h.is_empty())?;
        let short = fields.next()?;
        Some(Self {
            hash: hash.to_owned(),
            short: short.to_owned(),
            subject: fields.next().unwrap_or_default().to_owned(),
        })
    }
}

/// Result of one successful status probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub status: Status,
    pub state: RepoState,
    pub refs: RepoRefs,
    pub dated: DatedRefs,
    /// The nearest tag reachable from HEAD (lightweight tags included) and
    /// every other tag on the same commit, highest version first; empty
    /// without a reachable tag.
    pub tags: Vec<String>,
    /// `None` before the first commit.
    pub commit: Option<Commit>,
    /// The remotes, each with its URL.
    pub remotes: Vec<Remote>,
    /// The name of the remote the branch pushes to. Only asked for with
    /// more than one remote: with one it cannot be another.
    pub push: Option<String>,
    /// What each remote's `HEAD` names, its default branch, as git writes
    /// it (`origin/main`); a remote the clone does not know it of has none.
    pub remote_heads: Vec<String>,
}

impl Snapshot {
    /// A snapshot with this status and nothing else: no operation in
    /// progress, no refs, no tag.
    pub fn of(status: Status) -> Self {
        Self {
            status,
            state: RepoState::Normal,
            refs: RepoRefs::default(),
            dated: DatedRefs::default(),
            tags: Vec::new(),
            commit: None,
            remotes: Vec::new(),
            push: None,
            remote_heads: Vec::new(),
        }
    }

    /// The remote the card shows: the one the branch tracks; without an
    /// upstream `origin`, or the only remote there is.
    pub fn remote(&self) -> Option<&Remote> {
        let tracked = self.status.tracking.as_deref();
        tracked
            .and_then(|branch| remote_of(&self.remotes, branch))
            .or_else(|| self.remotes.iter().find(|remote| remote.name == "origin"))
            .or(match self.remotes.as_slice() {
                [only] => Some(only),
                _ => None,
            })
    }

    /// The remote the branch pushes to, when that is another one than the
    /// card shows.
    pub fn push_remote(&self) -> Option<&Remote> {
        let name = self.push.as_deref()?;
        let push = self.remotes.iter().find(|remote| remote.name == name)?;
        (Some(push) != self.remote()).then_some(push)
    }
}

/// The numbers of a version tag such as `v1.10.0` or `2.3`; `None` for a
/// name that does not start like a version.
fn version_numbers(tag: &str) -> Option<Vec<u64>> {
    let digits = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    Some(
        digits
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|part| part.parse().ok())
            .collect(),
    )
}

/// Order of tags on a card: versions first, the highest in front
/// (`v1.10.0` before `v1.9.0`), then other names alphabetically.
pub fn tag_order(a: &str, b: &str) -> Ordering {
    match (version_numbers(a), version_numbers(b)) {
        (Some(x), Some(y)) => y.cmp(&x).then_with(|| a.cmp(b)),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.cmp(b),
    }
}

/// `nearest` and every other tag of `tags` on the same commit, in
/// [`tag_order`].
pub fn tags_on_commit_of(nearest: &str, tags: &[DatedRef]) -> Vec<String> {
    let commit = tags.iter().find(|t| t.name == nearest).map(|t| &t.commit);
    let mut names: Vec<String> = tags
        .iter()
        .filter(|t| t.name == nearest || (Some(&t.commit) == commit && !t.commit.is_empty()))
        .map(|t| t.name.clone())
        .collect();
    if !names.iter().any(|n| n == nearest) {
        names.push(nearest.to_owned());
    }
    names.sort_by(|a, b| tag_order(a, b));
    names
}

/// Why a repository could not be probed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProbeError {
    #[error("path missing")]
    PathMissing,
    #[error("not a git repo")]
    NotARepo,
    #[error("{0}")]
    Git(String),
}

/// A failed background fetch, as the card keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchError {
    /// The one line the card shows; see [`summarize_fetch_error`].
    pub summary: String,
    /// Everything git printed, for the clipboard.
    pub output: String,
}

impl FetchError {
    /// From what the failed `git fetch` printed.
    pub fn from_output(stdout: &str, stderr: &str) -> Self {
        let output = [stdout.trim_end(), stderr.trim_end()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        Self {
            summary: summarize_fetch_error(stderr),
            output,
        }
    }

    /// From a fetch that could not be started.
    pub fn from_message(message: String) -> Self {
        Self {
            summary: message.clone(),
            output: message,
        }
    }

    /// The card's line: `Error: ` and the summary without git's own
    /// `error:` or `fatal:` in front.
    pub fn card_text(&self) -> String {
        let summary = self
            .summary
            .strip_prefix("error:")
            .or_else(|| self.summary.strip_prefix("fatal:"))
            .unwrap_or(&self.summary)
            .trim_start();
        format!("Error: {summary}")
    }
}

/// Short card text for a failed fetch: "auth failed" for credential problems,
/// otherwise git's first `error:` or `fatal:` line. A fetch that fails in part
/// prints its normal `From <url>` lines first, so the first line it printed is
/// only used when it marked none as an error.
pub fn summarize_fetch_error(stderr: &str) -> String {
    const AUTH_MARKERS: &[&str] = &[
        "Permission denied",
        "Authentication failed",
        "could not read Username",
        "could not read Password",
        "terminal prompts disabled",
        "Host key verification failed",
    ];
    if AUTH_MARKERS.iter().any(|m| stderr.contains(m)) {
        return "auth failed".to_owned();
    }
    let mut lines = stderr.lines().map(str::trim).filter(|l| !l.is_empty());
    lines
        .clone()
        .find(|l| l.starts_with("error:") || l.starts_with("fatal:"))
        .or_else(|| lines.next())
        .unwrap_or("fetch failed")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(name: &str, commit: &str) -> DatedRef {
        DatedRef {
            name: name.into(),
            commit: commit.into(),
            date: 0,
        }
    }

    #[test]
    fn a_card_shows_the_remote_its_branch_tracks() {
        use crate::domain::status::{Counts, Head, Status, Upstream};
        let remote = |name: &str| Remote {
            name: name.into(),
            url: format!("https://example.org/{name}.git"),
        };
        let mut snap = Snapshot::of(Status {
            head: Head::Branch("main".into()),
            upstream: Upstream::None,
            tracking: None,
            counts: Counts::default(),
            changed_paths: vec![],
        });
        let shown = |snap: &Snapshot| snap.remote().map(|r| r.name.clone());
        let pushes = |snap: &Snapshot| snap.push_remote().map(|r| r.name.clone());
        assert_eq!(shown(&snap), None, "no remote at all");
        // Without an upstream: the only remote, or origin among several.
        snap.remotes = vec![remote("fork")];
        assert_eq!(shown(&snap).as_deref(), Some("fork"));
        snap.remotes = vec![remote("fork"), remote("upstream")];
        assert_eq!(shown(&snap), None);
        snap.remotes.push(remote("origin"));
        assert_eq!(shown(&snap).as_deref(), Some("origin"));
        // The upstream decides, also when its branch is gone.
        snap.status.tracking = Some("upstream/main".into());
        assert_eq!(shown(&snap).as_deref(), Some("upstream"));
        // An upstream that is a local branch names no remote.
        snap.status.tracking = Some("develop".into());
        assert_eq!(shown(&snap).as_deref(), Some("origin"));

        // Pushing elsewhere is told; pushing to the same remote is not.
        snap.status.tracking = Some("upstream/main".into());
        assert_eq!(pushes(&snap), None);
        snap.push = Some("upstream".into());
        assert_eq!(pushes(&snap), None);
        snap.push = Some("fork".into());
        assert_eq!(pushes(&snap).as_deref(), Some("fork"));
        snap.push = Some("gone".into());
        assert_eq!(pushes(&snap), None);
    }

    #[test]
    fn commit_line_is_hash_short_hash_and_subject() {
        let commit = Commit::parse("0123456789abcdef\t0123456\tFix a\tb: c\n").unwrap();
        assert_eq!(commit.hash, "0123456789abcdef");
        assert_eq!(commit.short, "0123456");
        assert_eq!(commit.subject, "Fix a\tb: c");
        assert_eq!(Commit::parse("abc\tab\t").unwrap().subject, "");
        assert_eq!(Commit::parse(""), None);
        assert_eq!(Commit::parse("abc"), None);
    }

    #[test]
    fn tags_of_one_commit_are_listed_versions_first_highest_in_front() {
        let tags = [
            tag("latest", "c2"),
            tag("v1.9.0", "c2"),
            tag("v1.10.0", "c2"),
            tag("2.0", "c2"),
            tag("stable", "c2"),
            tag("v0.1", "c1"),
        ];
        assert_eq!(
            tags_on_commit_of("v1.9.0", &tags),
            ["2.0", "v1.10.0", "v1.9.0", "latest", "stable"]
        );
        assert_eq!(tags_on_commit_of("v0.1", &tags), ["v0.1"]);
        // A tag the ref list does not know still shows.
        assert_eq!(tags_on_commit_of("new", &tags), ["new"]);
        assert_eq!(tags_on_commit_of("a", &[tag("a", ""), tag("b", "")]), ["a"]);
    }

    #[test]
    fn fetch_error_keeps_all_output_and_shortens_the_card_line() {
        let error = FetchError::from_output("out\n", "From x\nfatal: no such remote\n");
        assert_eq!(error.summary, "fatal: no such remote");
        assert_eq!(error.output, "out\nFrom x\nfatal: no such remote");
        assert_eq!(error.card_text(), "Error: no such remote");
        let auth = FetchError::from_output("", "Permission denied (publickey).");
        assert_eq!(auth.card_text(), "Error: auth failed");
        let spawn = FetchError::from_message("No such file".into());
        assert_eq!(
            (spawn.card_text().as_str(), spawn.output.as_str()),
            ("Error: No such file", "No such file")
        );
    }

    #[test]
    fn auth_errors_are_summarized() {
        let ssh = "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.";
        assert_eq!(summarize_fetch_error(ssh), "auth failed");
        let https = "fatal: could not read Username for 'https://x': terminal prompts disabled";
        assert_eq!(summarize_fetch_error(https), "auth failed");
    }

    #[test]
    fn other_errors_use_first_line() {
        assert_eq!(
            summarize_fetch_error("\nfatal: unable to access 'x': Could not resolve host\n"),
            "fatal: unable to access 'x': Could not resolve host"
        );
        assert_eq!(summarize_fetch_error(""), "fetch failed");
    }

    #[test]
    fn partial_failure_shows_the_error_line_not_the_progress_before_it() {
        let stderr = "From github.com:o/r\n   1a2b3c4..5d6e7f8  main -> origin/main\n\
                      error: cannot lock ref 'refs/remotes/origin/a/b': 'refs/remotes/origin/a' exists\n\
                      ! [new branch] a/b -> origin/a/b (unable to update local ref)\n";
        assert_eq!(
            summarize_fetch_error(stderr),
            "error: cannot lock ref 'refs/remotes/origin/a/b': 'refs/remotes/origin/a' exists"
        );
        assert_eq!(summarize_fetch_error("From x\n ! [rejected] a\n"), "From x");
    }
}
