//! Reads the state of one repository for its card (read-only, no network).

use crate::domain::completion::RepoRefs;
use crate::domain::output::ProcessOutput;
use crate::domain::remote::parse_remotes;
use crate::domain::repo::{Commit, DatedRef, DatedRefs, ProbeError, Snapshot, tags_on_commit_of};
use crate::domain::status::{Head, RepoState, parse_porcelain_v2};
use crate::infrastructure::git::GitRunner;
use std::path::{Path, PathBuf};

fn first_error_line(out: &ProcessOutput) -> String {
    out.stderr
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("git failed")
        .to_owned()
}

fn query(runner: &GitRunner, dir: &Path, args: &[&str]) -> Result<ProcessOutput, ProbeError> {
    let out = runner
        .query(dir, args)
        .map_err(|e| ProbeError::Git(e.to_string()))?;
    if out.success() {
        Ok(out)
    } else {
        Err(ProbeError::Git(first_error_line(&out)))
    }
}

/// A snapshot with what the next probe needs to tell whether the slow parts
/// are still right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probed {
    pub snapshot: Snapshot,
    git_dir: PathBuf,
    /// `branch.oid` of the status: the hash of HEAD.
    head: String,
}

/// The hash of HEAD from the output of `status --porcelain=v2 --branch`.
fn head_of(status_output: &str) -> String {
    status_output
        .lines()
        .find_map(|l| l.strip_prefix("# branch.oid "))
        .unwrap_or_default()
        .to_owned()
}

fn status(
    runner: &GitRunner,
    dir: &Path,
) -> Result<(crate::domain::status::Status, String), ProbeError> {
    let out = query(runner, dir, &["status", "--porcelain=v2", "--branch"])?;
    let status = parse_porcelain_v2(&out.stdout).map_err(|e| ProbeError::Git(e.to_string()))?;
    Ok((status, head_of(&out.stdout)))
}

/// Status, in-progress operation and refs of the repository at `dir`.
pub fn probe(runner: &GitRunner, dir: &Path) -> Result<Snapshot, ProbeError> {
    probe_full(runner, dir).map(|p| p.snapshot)
}

/// The cheap probe: one `git status`. While HEAD is where `previous` saw
/// it, the branches, tags and commit line of `previous` are taken as they
/// are. `None` when HEAD moved, the branch got another upstream or the
/// status failed: then only [`probe_full`] knows.
pub fn probe_light(runner: &GitRunner, dir: &Path, previous: &Probed) -> Option<Probed> {
    let (status, head) = status(runner, dir).ok()?;
    // The remotes of the card hang on the upstream: with another one, the
    // remote the branch pushes to has to be asked for again.
    if head != previous.head || status.tracking != previous.snapshot.status.tracking {
        return None;
    }
    let mut snapshot = previous.snapshot.clone();
    snapshot.refs.files = status.changed_paths.clone();
    snapshot.status = status;
    snapshot.state = repo_state(&previous.git_dir);
    Some(Probed {
        snapshot,
        git_dir: previous.git_dir.clone(),
        head,
    })
}

/// The whole probe: six git processes, seven with more than one remote.
#[tracing::instrument(skip_all, fields(dir = %dir.display()))]
pub fn probe_full(runner: &GitRunner, dir: &Path) -> Result<Probed, ProbeError> {
    if !dir.is_dir() {
        return Err(ProbeError::PathMissing);
    }
    let git_dir = query(runner, dir, &["rev-parse", "--absolute-git-dir"])
        .map_err(|_| ProbeError::NotARepo)?;
    let git_dir = PathBuf::from(git_dir.stdout.trim());

    let (status, head) = status(runner, dir)?;

    let refs_out = query(
        runner,
        dir,
        &[
            "for-each-ref",
            REF_FORMAT,
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ],
    )?;
    let remotes_out = query(runner, dir, &["remote", "-v"])?;
    let remotes = parse_remotes(&remotes_out.stdout);
    let (mut refs, dated) = parse_refs(&refs_out.stdout);
    refs.remotes = remotes.iter().map(|remote| remote.name.clone()).collect();
    // The remote the branch pushes to can only be another one when there
    // are several. git names it also before anything was pushed there.
    let push = match &status.head {
        Head::Branch(branch) if remotes.len() > 1 => {
            let branch = format!("refs/heads/{branch}");
            query(
                runner,
                dir,
                &["for-each-ref", "--format=%(push:remotename)", &branch],
            )
            .ok()
            .map(|out| out.stdout.trim().to_owned())
            .filter(|name| !name.is_empty())
        }
        _ => None,
    };
    refs.files = status.changed_paths.clone();

    // Fails without a reachable tag (and on an unborn branch): no tag, not an
    // error. Not asked at all in a repository without tags, where describe
    // would walk the whole history on every refresh.
    let nearest = if refs.tags.is_empty() {
        None
    } else {
        query(runner, dir, &["describe", "--tags", "--abbrev=0"])
            .ok()
            .map(|out| out.stdout.trim().to_owned())
            .filter(|t| !t.is_empty())
    };
    let tags = nearest.map_or_else(Vec::new, |tag| tags_on_commit_of(&tag, &dated.tags));

    // Fails before the first commit. Without the option, a repository with
    // `log.showSignature` would make this run its `gpg.program`.
    let log = [
        "log",
        "-1",
        "--no-show-signature",
        "--format=%H%x09%h%x09%s",
    ];
    let commit = query(runner, dir, &log)
        .ok()
        .and_then(|out| Commit::parse(&out.stdout));

    let snapshot = Snapshot {
        status,
        state: repo_state(&git_dir),
        refs,
        dated,
        tags,
        commit,
        remotes,
        push,
        remote_heads: parse_remote_heads(&refs_out.stdout),
    };
    Ok(Probed {
        snapshot,
        git_dir,
        head,
    })
}

/// An operation in progress is only visible as files in the git dir. A
/// rebase picks and reverts with heads of its own, so it comes first; `am`
/// shares a folder with the rebase that applies patches.
fn repo_state(git_dir: &Path) -> RepoState {
    let there = |name: &str| git_dir.join(name).exists();
    if there("rebase-apply/applying") {
        RepoState::Applying
    } else if there("rebase-merge") || there("rebase-apply") {
        RepoState::Rebasing
    } else if there("MERGE_HEAD") {
        RepoState::Merging
    } else if there("REVERT_HEAD") {
        RepoState::Reverting
    } else if there("CHERRY_PICK_HEAD") {
        RepoState::CherryPicking
    } else {
        RepoState::Normal
    }
}

/// One line per ref, tab separated: full name, object, the commit an
/// annotated tag points at (empty otherwise), and the date the ref's object
/// was made (the tag's own date, or the commit's).
const REF_FORMAT: &str =
    "--format=%(refname)%09%(objectname)%09%(*objectname)%09%(creatordate:unix)%09%(symref:short)";

/// What the `HEAD` of each remote names in the lines of [`REF_FORMAT`]:
/// its default branch, as `origin/main`.
pub fn parse_remote_heads(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let name = fields.next()?.strip_prefix("refs/remotes/")?;
            let target = fields.nth(3).filter(|target| !target.is_empty())?;
            name.ends_with("/HEAD").then(|| target.to_owned())
        })
        .collect()
}

/// Sort the lines of [`REF_FORMAT`] into branches, remote branches and tags:
/// their names for completion, and with commit and date for the card.
pub fn parse_refs(output: &str) -> (RepoRefs, DatedRefs) {
    let mut refs = RepoRefs::default();
    let mut dated = DatedRefs::default();
    for line in output.lines() {
        let mut fields = line.split('\t');
        let full_name = fields.next().unwrap_or_default();
        let object = fields.next().unwrap_or_default();
        let peeled = fields.next().unwrap_or_default();
        let date = fields.next().and_then(|d| d.parse().ok()).unwrap_or(0);
        let entry = |name: &str| DatedRef {
            name: name.to_owned(),
            commit: if peeled.is_empty() { object } else { peeled }.to_owned(),
            date,
        };
        if let Some(b) = full_name.strip_prefix("refs/heads/") {
            refs.branches.push(b.to_owned());
            dated.branches.push(entry(b));
        } else if let Some(r) = full_name.strip_prefix("refs/remotes/") {
            if !r.ends_with("/HEAD") {
                refs.remote_branches.push(r.to_owned());
                dated.remote_branches.push(entry(r));
            }
        } else if let Some(t) = full_name.strip_prefix("refs/tags/") {
            refs.tags.push(t.to_owned());
            dated.tags.push(entry(t));
        }
    }
    (refs, dated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::status::{Head, Upstream};
    use crate::infrastructure::testutil::{TestRepo, isolated_runner};

    #[test]
    fn missing_path_and_not_a_repo() {
        let runner = isolated_runner();
        assert_eq!(
            probe(&runner, Path::new("/does/not/exist")),
            Err(ProbeError::PathMissing)
        );
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(probe(&runner, dir.path()), Err(ProbeError::NotARepo));
    }

    #[test]
    fn fresh_repo_is_unborn_without_upstream() {
        let repo = TestRepo::new();
        repo.write("new.txt", "x");
        let snap = probe(&isolated_runner(), repo.path()).unwrap();
        assert_eq!(snap.status.head, Head::Unborn("main".into()));
        assert_eq!(snap.status.upstream, Upstream::None);
        assert_eq!(snap.status.counts.untracked, 1);
        assert_eq!(snap.refs.files, vec!["new.txt".to_owned()]);
        assert_eq!(snap.state, RepoState::Normal);
        assert!(snap.tags.is_empty());
        assert_eq!(snap.commit, None);
    }

    #[test]
    fn tag_is_the_nearest_one_reachable_from_head() {
        let repo = TestRepo::new();
        let runner = isolated_runner();
        repo.commit("a.txt", "1");
        let snap = probe(&runner, repo.path()).unwrap();
        assert!(snap.tags.is_empty());
        let commit = snap.commit.unwrap();
        assert_eq!(commit.hash, repo.git(&["rev-parse", "HEAD"]).trim());
        assert!(commit.hash.starts_with(&commit.short) && commit.short.len() >= 7);
        assert_eq!(
            commit.subject,
            repo.git(&["log", "-1", "--format=%s"]).trim()
        );

        // Lightweight tags count; commits after the tag still show it.
        repo.git(&["tag", "v1"]);
        repo.commit("a.txt", "2");
        assert_eq!(probe(&runner, repo.path()).unwrap().tags, ["v1"]);

        // A tag on another branch is not reachable from HEAD.
        repo.git(&["switch", "-q", "-c", "side"]);
        repo.commit("b.txt", "s");
        repo.git(&["tag", "side-tag"]);
        repo.git(&["switch", "-q", "main"]);
        assert_eq!(probe(&runner, repo.path()).unwrap().tags, ["v1"]);

        // Every tag of that commit shows, annotated or not, highest version
        // first; the tag of the older commit does not.
        repo.git(&["tag", "-a", "v2", "-m", "release"]);
        repo.git(&["tag", "latest"]);
        repo.git(&["tag", "-a", "v10", "-m", "release"]);
        assert_eq!(
            probe(&runner, repo.path()).unwrap().tags,
            ["v10", "v2", "latest"]
        );
    }

    /// A signed commit and `log.showSignature` make `git log` run the
    /// repository's `gpg.program`; the probe must not.
    #[cfg(unix)]
    #[test]
    fn probe_does_not_run_the_repository_gpg_program() {
        use std::os::unix::fs::PermissionsExt;
        let repo = TestRepo::new();
        repo.commit("a.txt", "a");
        // The same commit with a signature header, as HEAD.
        let plain = repo.git(&["cat-file", "commit", "HEAD"]);
        let (headers, message) = plain.split_once("\n\n").unwrap();
        let signed = format!(
            "{headers}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n abcd\n -----END PGP SIGNATURE-----\n\n{message}"
        );
        let file = repo.path().join(".git/signed-commit");
        std::fs::write(&file, signed).unwrap();
        let hash = repo.git(&["hash-object", "-t", "commit", "-w", &file.to_string_lossy()]);
        repo.git(&["update-ref", "refs/heads/main", hash.trim()]);

        let marker = repo.path().join(".git/gpg-ran");
        let script = repo.path().join(".git/gpg.sh");
        std::fs::write(
            &script,
            format!("#!/bin/sh\n: > '{}'\nexit 1\n", marker.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.git(&["config", "gpg.program", &script.to_string_lossy()]);
        repo.git(&["config", "log.showSignature", "true"]);
        // Two remotes: the probe asks where the branch pushes to as well.
        repo.git(&["remote", "add", "one", "/does/not/exist/one.git"]);
        repo.git(&["remote", "add", "two", "/does/not/exist/two.git"]);
        let runner = isolated_runner();

        // A plain `git log` as a user command runs it: the setting is live.
        runner.run(repo.path(), &["log", "-1"]).unwrap();
        assert!(
            marker.exists(),
            "gpg.program did not run for a user command"
        );
        std::fs::remove_file(&marker).unwrap();

        let snap = probe(&runner, repo.path()).unwrap();
        assert!(
            !marker.exists(),
            "the probe ran the repository's gpg.program"
        );
        assert_eq!(snap.remotes.len(), 2);
        assert_eq!(snap.commit.unwrap().hash, hash.trim());
    }

    #[test]
    fn light_probe_reads_the_status_and_keeps_the_rest_while_head_stays() {
        let repo = TestRepo::new();
        let runner = isolated_runner();
        repo.commit("a.txt", "1");
        repo.git(&["tag", "v1"]);
        let full = probe_full(&runner, repo.path()).unwrap();
        assert_eq!(head_of("# branch.oid abc\n# branch.head main\n"), "abc");
        assert_eq!(head_of("1 .M N... a.txt\n"), "");

        // A changed file shows; refs made meanwhile do not, by design.
        repo.write("a.txt", "2");
        repo.git(&["tag", "v2"]);
        std::fs::write(repo.path().join(".git/MERGE_HEAD"), "x").unwrap();
        let light = probe_light(&runner, repo.path(), &full).unwrap();
        assert_eq!(light.snapshot.status.counts.modified, 1);
        assert_eq!(light.snapshot.refs.files, vec!["a.txt".to_owned()]);
        assert_eq!(light.snapshot.state, RepoState::Merging);
        assert_eq!(light.snapshot.tags, ["v1"]);
        assert_eq!(light.snapshot.commit, full.snapshot.commit);
        std::fs::remove_file(repo.path().join(".git/MERGE_HEAD")).unwrap();

        // HEAD moved: the light probe gives up.
        repo.git(&["commit", "-q", "-am", "two"]);
        assert_eq!(probe_light(&runner, repo.path(), &light), None);

        // So it does when the branch gets another upstream while HEAD stays.
        let full = probe_full(&runner, repo.path()).unwrap();
        assert!(probe_light(&runner, repo.path(), &full).is_some());
        let head = repo.git(&["rev-parse", "HEAD"]);
        repo.git(&["remote", "add", "fork", "/does/not/exist.git"]);
        repo.git(&["update-ref", "refs/remotes/fork/main", head.trim()]);
        repo.git(&["branch", "-q", "--set-upstream-to=fork/main"]);
        assert_eq!(probe_light(&runner, repo.path(), &full), None);
        let full = probe_full(&runner, repo.path()).unwrap();
        assert_eq!(full.snapshot.remote().unwrap().name, "fork");
        assert!(probe_light(&runner, repo.path(), &full).is_some());
        // The repository is gone: it gives up as well.
        std::fs::remove_dir_all(repo.path().join(".git")).unwrap();
        assert_eq!(probe_light(&runner, repo.path(), &light), None);
    }

    #[test]
    fn ahead_behind_against_remote() {
        let remote = TestRepo::bare();
        let a = TestRepo::clone_of(&remote);
        a.commit("one.txt", "1");
        a.git(&["push", "-q", "-u", "origin", "main"]);
        let b = TestRepo::clone_of(&remote);
        a.commit("two.txt", "2");
        a.git(&["push", "-q"]);
        b.commit("local.txt", "l");
        b.git(&["fetch", "-q"]);
        b.git(&["tag", "v1"]);

        let snap = probe(&isolated_runner(), b.path()).unwrap();
        assert_eq!(snap.status.head, Head::Branch("main".into()));
        assert_eq!(
            snap.status.upstream,
            Upstream::Tracking {
                ahead: 1,
                behind: 1
            }
        );
        assert!(snap.status.counts.is_clean());
        assert_eq!(snap.refs.branches, vec!["main".to_owned()]);
        assert_eq!(snap.refs.remote_branches, vec!["origin/main".to_owned()]);
        assert_eq!(snap.remote_heads, ["origin/main"]);
        assert_eq!(snap.refs.remotes, vec!["origin".to_owned()]);
        // The remote of the branch, with its URL; it pushes there too.
        assert_eq!(snap.status.tracking.as_deref(), Some("origin/main"));
        let shown = snap.remote().unwrap();
        assert_eq!(shown.name, "origin");
        assert_eq!(shown.url, remote.path().to_string_lossy());
        assert_eq!(snap.push, None, "not asked for with one remote");

        // A second remote that the branch pushes to.
        let fork = TestRepo::bare();
        b.git(&["remote", "add", "fork", &fork.path().to_string_lossy()]);
        b.git(&["config", "remote.pushDefault", "fork"]);
        let snap = probe(&isolated_runner(), b.path()).unwrap();
        assert_eq!(snap.remotes.len(), 2);
        assert_eq!(snap.remote().unwrap().name, "origin");
        assert_eq!(snap.push.as_deref(), Some("fork"));
        assert_eq!(snap.push_remote().unwrap().name, "fork");
        // Detached, there is no branch that pushes anywhere.
        b.git(&["switch", "-q", "--detach"]);
        let snap = probe(&isolated_runner(), b.path()).unwrap();
        assert_eq!(snap.push, None);
        assert_eq!(snap.remote().unwrap().name, "origin");
        assert_eq!(snap.refs.tags, vec!["v1".to_owned()]);
    }

    #[test]
    fn detached_and_merging() {
        let repo = TestRepo::new();
        repo.commit("a.txt", "base\n");
        repo.git(&["switch", "-q", "-c", "other"]);
        repo.commit("a.txt", "other\n");
        repo.git(&["switch", "-q", "main"]);
        repo.commit("a.txt", "main\n");
        let runner = isolated_runner();
        // A conflicting merge leaves MERGE_HEAD and an unmerged path.
        let merge = runner.run(repo.path(), &["merge", "other"]).unwrap();
        assert!(!merge.success());
        let snap = probe(&runner, repo.path()).unwrap();
        assert_eq!(snap.state, RepoState::Merging);
        assert_eq!(snap.status.counts.conflicts, 1);

        repo.git(&["merge", "--abort"]);
        repo.git(&["switch", "-q", "--detach", "HEAD~1"]);
        let snap = probe(&runner, repo.path()).unwrap();
        assert!(matches!(snap.status.head, Head::Detached(ref s) if s.len() == 7));
    }

    #[test]
    fn a_stopped_operation_is_named_by_what_it_left_in_the_git_dir() {
        let dir = tempfile::tempdir().unwrap();
        let git_dir = dir.path();
        assert_eq!(repo_state(git_dir), RepoState::Normal);
        std::fs::write(git_dir.join("CHERRY_PICK_HEAD"), "").unwrap();
        assert_eq!(repo_state(git_dir), RepoState::CherryPicking);
        std::fs::write(git_dir.join("REVERT_HEAD"), "").unwrap();
        assert_eq!(repo_state(git_dir), RepoState::Reverting);
        std::fs::write(git_dir.join("MERGE_HEAD"), "").unwrap();
        assert_eq!(repo_state(git_dir), RepoState::Merging);
        // A rebase picks commits itself, so it comes before the heads.
        std::fs::create_dir(git_dir.join("rebase-merge")).unwrap();
        assert_eq!(repo_state(git_dir), RepoState::Rebasing);
        std::fs::remove_dir(git_dir.join("rebase-merge")).unwrap();
        std::fs::create_dir(git_dir.join("rebase-apply")).unwrap();
        assert_eq!(repo_state(git_dir), RepoState::Rebasing);
        std::fs::write(git_dir.join("rebase-apply/applying"), "").unwrap();
        assert_eq!(repo_state(git_dir), RepoState::Applying);
    }

    #[test]
    fn a_conflicting_rebase_and_cherry_pick_are_seen() {
        let repo = TestRepo::new();
        repo.commit("a.txt", "base\n");
        repo.git(&["switch", "-q", "-c", "other"]);
        repo.commit("a.txt", "other\n");
        repo.git(&["switch", "-q", "main"]);
        repo.commit("a.txt", "main\n");
        let runner = isolated_runner();
        let pick = runner.run(repo.path(), &["cherry-pick", "other"]).unwrap();
        assert!(!pick.success());
        let snap = probe(&runner, repo.path()).unwrap();
        assert_eq!(snap.state, RepoState::CherryPicking);
        repo.git(&["cherry-pick", "--abort"]);
        let rebase = runner.run(repo.path(), &["rebase", "other"]).unwrap();
        assert!(!rebase.success());
        let snap = probe(&runner, repo.path()).unwrap();
        assert_eq!(snap.state, RepoState::Rebasing);
    }

    #[test]
    fn parse_refs_skips_remote_head() {
        let (refs, dated) = parse_refs(
            "refs/heads/main\taaa\t\t100\nrefs/remotes/origin/HEAD\taaa\t\t100\n\
             refs/remotes/origin/main\taaa\t\t100\nrefs/tags/v1\tttt\tbbb\t200\nrefs/tags/light\tbbb\t\t150\n",
        );
        assert_eq!(refs.branches, vec!["main"]);
        assert_eq!(refs.remote_branches, vec!["origin/main"]);
        // What a remote's HEAD names is its default branch.
        assert_eq!(
            parse_remote_heads(
                "refs/heads/main\taaa\t\t100\t\nrefs/remotes/origin/HEAD\taaa\t\t100\torigin/main\n\
                 refs/remotes/origin/main\taaa\t\t100\t\nrefs/remotes/fork/HEAD\taaa\t\t100\n"
            ),
            ["origin/main"]
        );
        assert_eq!(refs.tags, vec!["v1", "light"]);
        assert_eq!(dated.branches[0].commit, "aaa");
        assert_eq!(dated.remote_branches[0].date, 100);
        // An annotated tag carries the commit it points at and its own date.
        let tags: Vec<_> = dated
            .tags
            .iter()
            .map(|t| (t.name.as_str(), t.commit.as_str(), t.date))
            .collect();
        assert_eq!(tags, [("v1", "bbb", 200), ("light", "bbb", 150)]);
    }
}
