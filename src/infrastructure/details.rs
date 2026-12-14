//! Reads what the repository view shows (read-only, no network). The view
//! reloads by itself when its repository changes, so these calls follow the
//! rule of the automatic ones: no program the repository's own config names
//! is run for a diff or a signature.

use crate::domain::branches::{
    BRANCH_FORMAT, BRANCH_LOG_LIMIT, BranchesData, Read, parse_branch_refs,
};
use crate::domain::details::{
    COMMIT_FORMAT, ChangeKind, Details, DiffTarget, LOG_DATE, LOG_FORMAT, LOG_NAMES, LOG_PAGE,
    LogEntry, REFLOG_FORMAT, REFLOG_LIMIT, STASH_FORMAT, cut_diff, parse_branches, parse_changes,
    parse_log, parse_reflog, parse_stashes,
};
use crate::domain::graph::{
    GRAPH_FORMAT, GRAPH_LIMIT, GraphCommit, GraphData, REF_FORMAT, RefKind, drawn_refs,
    parse_graph_log, parse_refs,
};
use crate::domain::output::ProcessOutput;
use crate::domain::staging::{SECTION_BREAK, join_sections, parse_states};
use crate::domain::status::{Head, parse_porcelain_v2};
use crate::infrastructure::git::GitRunner;
use std::collections::HashSet;
use std::path::Path;

/// Options of every diff: no external diff program, no textconv filter, no
/// colors.
const PLAIN_DIFF: [&str; 3] = ["--no-ext-diff", "--no-textconv", "--no-color"];

fn error_of(out: &ProcessOutput) -> String {
    out.stderr
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("git failed")
        .to_owned()
}

fn query(runner: &GitRunner, dir: &Path, args: &[&str]) -> Result<ProcessOutput, String> {
    runner.query(dir, args).map_err(|e| e.to_string())
}

fn stdout(runner: &GitRunner, dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = query(runner, dir, args)?;
    if out.success() {
        Ok(out.stdout)
    } else {
        Err(error_of(&out))
    }
}

/// Commits of the checked-out branch, newest first: `count` of them after
/// the first `skip`.
pub fn log(
    runner: &GitRunner,
    dir: &Path,
    skip: usize,
    count: usize,
) -> Result<Vec<LogEntry>, String> {
    let (skip, count) = (format!("--skip={skip}"), format!("-{count}"));
    let args = [
        "log",
        &count,
        &skip,
        "--no-show-signature",
        LOG_NAMES,
        LOG_DATE,
        LOG_FORMAT,
    ];
    stdout(runner, dir, &args).map(|out| parse_log(&out))
}

/// The graph of all branches of the repository at `dir`, as it is at `now`
/// (seconds since 1970); `with_old` draws the old remote branches too.
pub fn graph(
    runner: &GitRunner,
    dir: &Path,
    now: i64,
    with_old: bool,
) -> Result<GraphData, String> {
    let names = stdout(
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
    let (refs, hidden) = drawn_refs(parse_refs(&names), now, with_old);
    // The history of every branch drawn; tags only name commits in it.
    let mut tips: Vec<&str> = refs
        .iter()
        .filter(|r| r.kind != RefKind::Tag)
        .map(|r| r.hash.as_str())
        .collect();
    tips.sort_unstable();
    tips.dedup();
    if tips.is_empty() {
        return Ok(GraphData {
            hidden,
            ..GraphData::default()
        });
    }
    // One more than is shown tells whether the history goes on.
    let limit = format!("-{}", GRAPH_LIMIT + 1);
    let mut args = vec![
        "log",
        "--topo-order",
        &limit,
        "--no-show-signature",
        GRAPH_FORMAT,
    ];
    args.extend(tips);
    args.push("--");
    let mut commits = parse_graph_log(&stdout(runner, dir, &args)?);
    let cut = commits.len() > GRAPH_LIMIT;
    commits.truncate(GRAPH_LIMIT);
    Ok(GraphData {
        commits,
        refs,
        hidden,
        cut,
    })
}

/// The branches of the Branches tab of the repository at `dir`.
pub fn branches(runner: &GitRunner, dir: &Path) -> Result<BranchesData, String> {
    let refs = stdout(
        runner,
        dir,
        &["for-each-ref", BRANCH_FORMAT, "refs/heads", "refs/remotes"],
    )?;
    let remotes = stdout(runner, dir, &["remote"])?;
    let current = stdout(runner, dir, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .ok()
        .map(|out| out.trim().to_owned())
        .filter(|name| !name.is_empty());
    let read = |merged: &HashSet<String>| {
        parse_branch_refs(&Read {
            refs: &refs,
            remotes: &remotes,
            merged,
            current: current.as_deref(),
        })
    };
    // What is merged is known once the main branch is.
    let mut data = read(&HashSet::new());
    if let Some(main) = data.main.clone() {
        let merged: HashSet<String> = stdout(
            runner,
            dir,
            &[
                "for-each-ref",
                "--format=%(refname)",
                "--merged",
                &format!("refs/remotes/{main}"),
                "refs/heads",
                "refs/remotes",
            ],
        )
        .map(|out| out.lines().map(str::to_owned).collect())
        .unwrap_or_default();
        data = read(&merged);
    }
    let names = stdout(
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
    data.refs = parse_refs(&names);
    Ok(data)
}

/// The messages of the newest commits of the checked-out branch, newest
/// first.
pub fn commit_messages(runner: &GitRunner, dir: &Path) -> Result<Vec<String>, String> {
    let limit = format!("-{}", crate::domain::commit_message::HISTORY_LIMIT);
    let args = [
        "log",
        &limit,
        "--no-show-signature",
        "--format=%B%x00",
        "HEAD",
        "--",
    ];
    stdout(runner, dir, &args).map(|out| crate::domain::commit_message::parse_messages(&out))
}

/// The tags `remote` has, asked of it with `ls-remote`: a user command,
/// with SSH in batch mode, that may take the network.
pub fn remote_tags(
    runner: &GitRunner,
    dir: &Path,
    remote: &str,
) -> Result<Vec<crate::domain::tags::RemoteTag>, String> {
    let out = runner
        .run(dir, &["ls-remote", "--tags", "--", remote])
        .map_err(|e| e.to_string())?;
    if out.success() {
        Ok(crate::domain::tags::parse_remote_tags(&out.stdout))
    } else {
        Err(error_of(&out))
    }
}

/// The history of the branch `name` (a local or a remote one), newest
/// first, as the graph reads it.
pub fn branch_log(runner: &GitRunner, dir: &Path, name: &str) -> Result<Vec<GraphCommit>, String> {
    let limit = format!("-{BRANCH_LOG_LIMIT}");
    let args = [
        "log",
        "--topo-order",
        &limit,
        "--no-show-signature",
        GRAPH_FORMAT,
        name,
        "--",
    ];
    stdout(runner, dir, &args).map(|out| parse_graph_log(&out))
}

/// The lists of the view for the repository at `dir`, with at least the
/// first `commits` commits.
pub fn details(runner: &GitRunner, dir: &Path, commits: usize) -> Result<Details, String> {
    // Every untracked file by itself, not a new folder as one entry: the
    // tree shows files.
    let status = stdout(
        runner,
        dir,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=all",
        ],
    )?;
    let current = match parse_porcelain_v2(&status).map(|s| s.head) {
        Ok(Head::Branch(name) | Head::Unborn(name)) => Some(name),
        _ => None,
    };
    // Fails before the first commit: no commits then.
    let commits = log(runner, dir, 0, commits.max(LOG_PAGE)).unwrap_or_default();
    let branches = stdout(
        runner,
        dir,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
        ],
    )?;
    // Fails before the first commit: no stashes then.
    let stashes = stdout(
        runner,
        dir,
        &["stash", "list", "--no-show-signature", STASH_FORMAT],
    )
    .map(|out| parse_stashes(&out))
    .unwrap_or_default();
    let limit = format!("-{REFLOG_LIMIT}");
    // Fails before the first commit: no steps then.
    let reflog = stdout(
        runner,
        dir,
        &[
            "log",
            "-g",
            &limit,
            "--no-show-signature",
            REFLOG_FORMAT,
            "HEAD",
        ],
    )
    .map(|out| parse_reflog(&out))
    .unwrap_or_default();
    Ok(Details {
        reflog,
        stashes,
        files: parse_changes(&status),
        states: parse_states(&status),
        commits,
        branches: parse_branches(&branches, current.as_deref()),
    })
}

/// An untracked file as a diff against nothing. `--no-index` exits with 1
/// when the two differ, which is every time.
fn untracked_diff(runner: &GitRunner, dir: &Path, path: &str) -> Result<String, String> {
    let mut args = vec!["diff"];
    args.extend(PLAIN_DIFF);
    args.extend(["--no-index", "--", "/dev/null", path]);
    let out = query(runner, dir, &args)?;
    if out.success() || out.exit_code == Some(1) {
        Ok(out.stdout)
    } else {
        Err(error_of(&out))
    }
}

/// What a commit changed is what differs from its first parent, for a merge
/// too; a renamed file is one that went and one that came, as in the tree.
const COMMIT_CHANGES: [&str; 2] = ["--diff-merges=first-parent", "--no-renames"];

/// `hash`, when it is one: nothing else may stand where git expects a
/// commit.
fn a_hash(hash: &str) -> Result<&str, String> {
    if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("not a commit hash: {hash}"));
    }
    Ok(hash)
}

/// What of the file is not staged and what is, each git's diff cut to
/// what the pane shows, in one text ([`join_sections`],
/// [mgit-1091](https://github.com/paxel/multigit/issues/176)). A file git
/// does not track yet is not staged at all: it is compared with nothing.
fn file_sections(
    runner: &GitRunner,
    dir: &Path,
    path: &str,
    kind: ChangeKind,
) -> Result<String, String> {
    // The path as it is: a `*` or `[` in it must not take in other files,
    // whose hunks would be staged as this file's.
    let read = |cached: bool| {
        let mut args = vec!["--literal-pathspecs", "diff"];
        args.extend(PLAIN_DIFF);
        if cached {
            args.push("--cached");
        }
        args.extend(["--", path]);
        stdout(runner, dir, &args)
    };
    let mut unstaged = read(false)?;
    let staged = read(true)?;
    if unstaged.is_empty() && kind == ChangeKind::Added {
        let others = ["--literal-pathspecs", "ls-files", "--others", "--", path];
        if !stdout(runner, dir, &others)?.trim().is_empty() {
            unstaged = untracked_diff(runner, dir, path)?;
        }
    }
    // A text diff git was told to show may hold the break itself.
    if unstaged.contains(SECTION_BREAK) || staged.contains(SECTION_BREAK) {
        return Err(format!(
            "{path}: the diff holds a NUL byte and cannot be shown"
        ));
    }
    Ok(join_sections(&cut_diff(&unstaged), &cut_diff(&staged)))
}

/// The diff of `target` in the repository at `dir`, cut to what the pane
/// shows.
pub fn diff(runner: &GitRunner, dir: &Path, target: &DiffTarget) -> Result<String, String> {
    let shown = match target {
        DiffTarget::File(file) => return file_sections(runner, dir, &file.path, file.kind),
        // The commit, its files and their line counts, for `parse_commit`.
        DiffTarget::Commit(hash) => {
            let mut args = vec!["show", "--no-show-signature", "-z", "--raw", "--numstat"];
            args.extend(COMMIT_CHANGES);
            args.extend([LOG_DATE, COMMIT_FORMAT, a_hash(hash)?]);
            return stdout(runner, dir, &args);
        }
        DiffTarget::CommitFile { hash, path } => {
            let mut args = vec!["show", "--no-show-signature", "--format=", "--patch"];
            args.extend(COMMIT_CHANGES);
            args.extend(PLAIN_DIFF);
            args.extend([a_hash(hash)?, "--", path]);
            stdout(runner, dir, &args)?
        }
    };
    Ok(cut_diff(&shown))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::details::FileChange;
    use crate::domain::staging::{Section, section_diff};
    use crate::infrastructure::testutil::{TestRepo, isolated_runner};
    use std::collections::HashSet;

    fn file(path: &str, kind: ChangeKind) -> DiffTarget {
        DiffTarget::File(FileChange {
            path: path.into(),
            kind,
        })
    }

    #[test]
    fn lists_changed_files_commits_and_branches() {
        let repo = TestRepo::new();
        let runner = isolated_runner();
        // Before the first commit: files, no commits, no branches yet.
        repo.write("a.txt", "one\n");
        let fresh = details(&runner, repo.path(), 0).unwrap();
        assert_eq!(fresh.files.len(), 1);
        assert!(fresh.commits.is_empty() && fresh.branches.is_empty());

        repo.commit("a.txt", "one\n");
        repo.commit("b.txt", "two\n");
        repo.git(&["branch", "side"]);
        repo.write("a.txt", "one\nchanged\n");
        repo.write("b.txt", "staged\n");
        repo.git(&["add", "b.txt"]);
        repo.write("new file.txt", "new\n");
        // A new folder is listed by its files.
        std::fs::create_dir_all(repo.path().join("dir/sub")).unwrap();
        repo.write("dir/sub/one.txt", "first\n");
        let d = details(&runner, repo.path(), 0).unwrap();
        let files: Vec<_> = d.files.iter().map(|f| (f.path.as_str(), f.kind)).collect();
        assert_eq!(
            files,
            [
                ("a.txt", ChangeKind::Modified),
                ("b.txt", ChangeKind::Modified),
                ("dir/sub/one.txt", ChangeKind::Added),
                ("new file.txt", ChangeKind::Added)
            ]
        );
        let subjects: Vec<_> = d.commits.iter().map(|c| c.subject.as_str()).collect();
        assert_eq!(subjects, ["b.txt", "a.txt"]);
        assert_eq!(d.commits[0].author, "Test");
        assert_eq!(d.commits[0].hash, repo.git(&["rev-parse", "HEAD"]).trim());
        let mut branches: Vec<_> = d
            .branches
            .iter()
            .map(|b| (b.name.as_str(), b.current))
            .collect();
        branches.sort_unstable();
        assert_eq!(branches, [("main", true), ("side", false)]);

        let dir = tempfile::tempdir().unwrap();
        assert!(details(&runner, dir.path(), 0).is_err(), "not a repository");
    }

    // A `*` cannot stand in a file name on Windows.
    #[cfg(unix)]
    #[test]
    fn files_and_folders_are_staged_unstaged_and_discarded() {
        use crate::domain::staging::{FileAct, file_steps, files_of};
        let repo = TestRepo::new();
        let runner = isolated_runner();
        repo.commit("kept.txt", "one\n");
        std::fs::create_dir(repo.path().join("dir")).unwrap();
        repo.commit("dir/a*.txt", "a\n");
        repo.write("kept.txt", "one\ntwo\n");
        repo.write("dir/a*.txt", "changed\n");
        repo.write("dir/new.txt", "new\n");
        // `a*.txt` must not stand for every file that starts with `a`.
        repo.write("dir/ab.txt", "other\n");
        let act = |act: FileAct, row: &str| {
            let d = details(&runner, repo.path(), 0).unwrap();
            let paths: Vec<&str> = files_of(&d.files, row)
                .iter()
                .map(|f| f.path.as_str())
                .collect();
            for step in file_steps(act, &d.states, &paths) {
                let out = runner.run(repo.path(), &step).unwrap();
                assert!(out.success(), "{step:?}: {}", out.stderr);
            }
        };
        let status = || repo.git(&["status", "--porcelain"]);
        act(FileAct::Stage, "dir/a*.txt");
        assert!(status().contains("M  dir/a*.txt"), "{}", status());
        assert!(status().contains("?? dir/ab.txt"), "{}", status());
        act(FileAct::Stage, "dir/");
        assert!(status().contains("A  dir/new.txt"), "{}", status());
        act(FileAct::Unstage, "dir/");
        assert!(status().contains("?? dir/new.txt"), "{}", status());
        assert!(status().contains(" M dir/a*.txt"), "{}", status());
        act(FileAct::DiscardUnstaged, "dir/");
        assert!(!repo.path().join("dir/new.txt").exists(), "untracked goes");
        assert_eq!(
            std::fs::read_to_string(repo.path().join("dir/a*.txt")).unwrap(),
            "a\n"
        );
        repo.write("dir/added.txt", "x\n");
        repo.git(&["add", "dir/added.txt"]);
        act(FileAct::Stage, "kept.txt");
        act(FileAct::DiscardAll, "kept.txt");
        act(FileAct::DiscardAll, "dir/");
        assert_eq!(status(), "", "back to the last commit");
    }

    #[test]
    fn a_folder_is_stashed_with_its_new_files_and_the_stash_is_listed() {
        use crate::domain::staging::{StashAct, stash_push};
        let repo = TestRepo::new();
        let runner = isolated_runner();
        repo.commit("kept.txt", "one\n");
        std::fs::create_dir(repo.path().join("dir")).unwrap();
        repo.commit("dir/a.txt", "a\n");
        repo.write("dir/a.txt", "changed\n");
        repo.write("dir/new.txt", "new\n");
        repo.write("kept.txt", "two\n");
        let run = |args: Vec<String>| {
            let out = runner.run(repo.path(), &args).unwrap();
            assert!(out.success(), "{args:?}: {}", out.stderr);
        };
        run(stash_push(&["dir/a.txt", "dir/new.txt"], "dir/"));
        assert!(!repo.path().join("dir/new.txt").exists());
        let d = details(&runner, repo.path(), 0).unwrap();
        assert_eq!(d.files.len(), 1, "kept.txt stays changed");
        assert_eq!(d.stashes.len(), 1);
        assert_eq!(d.stashes[0].name, "stash@{0}");
        assert!(d.stashes[0].subject.ends_with("dir/"), "{:?}", d.stashes);
        // The pane shows it like a commit.
        let shown = diff(
            &runner,
            repo.path(),
            &DiffTarget::Commit(d.stashes[0].hash.clone()),
        );
        assert!(shown.unwrap().contains("dir/a.txt"));
        run(StashAct::Apply.args("stash@{0}"));
        assert!(repo.path().join("dir/new.txt").exists());
        run(StashAct::Drop.args("stash@{0}"));
        assert!(details(&runner, repo.path(), 0).unwrap().stashes.is_empty());
    }

    #[test]
    fn the_reflog_lists_where_head_has_been() {
        let repo = TestRepo::new();
        let runner = isolated_runner();
        assert!(details(&runner, repo.path(), 0).unwrap().reflog.is_empty());
        repo.commit("a.txt", "one\n");
        repo.git(&["checkout", "-q", "-b", "side"]);
        repo.commit("b.txt", "two\n");
        let steps = details(&runner, repo.path(), 0).unwrap().reflog;
        let actions: Vec<&str> = steps.iter().map(|s| s.action.as_str()).collect();
        assert_eq!(actions, ["commit", "checkout", "commit (initial)"]);
        assert_eq!(steps[0].message, "b.txt");
        assert_eq!(steps[1].name, "HEAD@{1}");
        assert_eq!(steps[0].hash, repo.git(&["rev-parse", "HEAD"]).trim());
    }

    #[test]
    fn a_branch_or_commit_of_the_graph_is_checked_out_and_changes_can_stop_it() {
        use crate::domain::checkout::{checkouts, refused_for_changes, stash_before};
        use crate::domain::graph::RefKind;
        let remote = TestRepo::bare();
        let pusher = TestRepo::clone_of(&remote);
        pusher.commit("a.txt", "one\n");
        pusher.git(&["push", "-q", "origin", "HEAD:main"]);
        pusher.git(&["checkout", "-q", "-b", "feature/x"]);
        pusher.commit("a.txt", "two\n");
        pusher.git(&["push", "-q", "origin", "feature/x"]);
        let repo = TestRepo::clone_of(&remote);
        let runner = isolated_runner();
        let run = |args: &[String]| runner.run(repo.path(), args).unwrap();
        let graph = graph(&runner, repo.path(), 0, true).unwrap();
        let tip = graph
            .refs
            .iter()
            .find(|r| r.name == "origin/feature/x" && r.kind == RefKind::Remote)
            .unwrap()
            .hash
            .clone();
        let ways = checkouts(&graph.refs, &tip, Some("main"));
        assert_eq!(ways[0].label, "Check out origin/feature/x");
        // Local changes to a file the branch changes stop it.
        repo.write("a.txt", "mine\n");
        let out = run(&ways[0].args);
        assert!(!out.success());
        assert!(refused_for_changes(&out.stderr), "{}", out.stderr);
        assert!(run(&stash_before(&ways[0].what)).success());
        assert!(run(&ways[0].args).success());
        assert_eq!(repo.git(&["branch", "--show-current"]).trim(), "feature/x");
        let upstream = repo.git(&["rev-parse", "--abbrev-ref", "@{upstream}"]);
        assert_eq!(upstream.trim(), "origin/feature/x");
        assert_eq!(details(&runner, repo.path(), 0).unwrap().stashes.len(), 1);
        // The commit itself: on no branch.
        let commit = ways.last().unwrap();
        assert!(run(&commit.args).success());
        assert_eq!(repo.git(&["branch", "--show-current"]).trim(), "");
    }

    #[test]
    fn after_a_delete_git_says_gone_here_and_untracked_on_the_remote() {
        use crate::domain::branches::{Tint, delete_args, delete_remote_args};
        let remote = TestRepo::bare();
        let pusher = TestRepo::clone_of(&remote);
        pusher.commit("a.txt", "one\n");
        for branch in ["main", "a", "b"] {
            pusher.git(&["push", "-q", "origin", &format!("HEAD:{branch}")]);
        }
        let repo = TestRepo::clone_of(&remote);
        repo.git(&["branch", "-q", "--track", "a", "origin/a"]);
        repo.git(&["branch", "-q", "--track", "b", "origin/b"]);
        let runner = isolated_runner();
        let before = branches(&runner, repo.path()).unwrap();
        assert_eq!(before.local("a").unwrap().tint(), Tint::Green);
        assert_eq!(
            before.remote_branch("origin/b").unwrap().tint(),
            Tint::Green
        );
        // The menus' commands: `a` on the remote, `b` here.
        assert!(
            runner
                .run(repo.path(), &delete_remote_args("origin", "a"))
                .unwrap()
                .success()
        );
        assert!(
            runner
                .run(repo.path(), &delete_args("b", false))
                .unwrap()
                .success()
        );
        let after = branches(&runner, repo.path()).unwrap();
        let a = after.local("a").unwrap();
        assert!(a.gone);
        assert_eq!(a.tint(), Tint::Red);
        let b = after.remote_branch("origin/b").unwrap();
        assert_eq!(b.tracked_by, None);
        assert_eq!(b.tint(), Tint::Red);
    }

    #[test]
    fn the_tags_of_a_remote_are_asked_of_it() {
        let remote = TestRepo::bare();
        let pusher = TestRepo::clone_of(&remote);
        pusher.commit("a.txt", "one\n");
        pusher.git(&["tag", "-a", "v1", "-m", "one"]);
        pusher.git(&["push", "-q", "origin", "HEAD:main", "v1"]);
        let head = pusher.git(&["rev-parse", "HEAD"]);
        let repo = TestRepo::clone_of(&remote);
        let runner = isolated_runner();
        let tags = remote_tags(&runner, repo.path(), "origin").unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].name, "v1");
        assert_eq!(tags[0].hash, head.trim(), "the commit, not the tag object");
        assert!(remote_tags(&runner, repo.path(), "nowhere").is_err());
    }

    #[test]
    fn branches_are_read_with_upstreams_the_main_branch_and_what_is_merged() {
        let remote = TestRepo::bare();
        let pusher = TestRepo::clone_of(&remote);
        pusher.commit("a.txt", "one\n");
        pusher.git(&["push", "-q", "origin", "HEAD:main"]);
        pusher.git(&["push", "-q", "origin", "HEAD:done"]);
        pusher.git(&["checkout", "-q", "-b", "topic"]);
        pusher.commit("b.txt", "two\n");
        pusher.git(&["push", "-q", "origin", "topic"]);
        let repo = TestRepo::clone_of(&remote);
        repo.git(&["remote", "set-head", "origin", "main"]);
        repo.git(&["switch", "-q", "--track", "origin/topic"]);
        repo.commit("c.txt", "three\n");
        repo.git(&["branch", "lone"]);
        let runner = isolated_runner();
        let data = branches(&runner, repo.path()).unwrap();
        assert_eq!(data.remotes, ["origin"]);
        assert_eq!(data.main.as_deref(), Some("origin/main"));
        let topic = data.local("topic").unwrap();
        assert!(topic.current);
        assert_eq!(data.locals[0].name, "topic");
        assert_eq!((topic.ahead, topic.behind), (1, 0));
        assert_eq!(topic.upstream.as_deref(), Some("origin/topic"));
        assert!(data.local("lone").unwrap().upstream.is_none());
        let done = data.remote_branch("origin/done").unwrap();
        assert!(done.merged && done.tracked_by.is_none());
        assert!(data.remote_branch("origin/main").unwrap().main);
        assert!(!data.remote_branch("origin/topic").unwrap().merged);
        assert!(data.refs.iter().any(|r| r.name == "topic"));
        let log = branch_log(&runner, repo.path(), "origin/topic").unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].subject, "b.txt");
    }

    #[test]
    fn the_log_is_read_in_pages_and_a_merge_shows_what_it_brought() {
        let repo = TestRepo::new();
        let runner = isolated_runner();
        for i in 0..5 {
            repo.commit(&format!("f{i}.txt"), "x\n");
        }
        let subjects = |entries: Vec<LogEntry>| -> Vec<String> {
            entries.into_iter().map(|e| e.subject).collect()
        };
        let all = log(&runner, repo.path(), 0, 100).unwrap();
        assert_eq!(all.len(), 5);
        assert!(all[0].time > 1_600_000_000, "{}", all[0].time);
        assert_eq!(
            all[0].date.len(),
            "2026-11-12 20:03".len(),
            "{}",
            all[0].date
        );
        assert_eq!(
            subjects(log(&runner, repo.path(), 0, 2).unwrap()),
            ["f4.txt", "f3.txt"]
        );
        assert_eq!(
            subjects(log(&runner, repo.path(), 2, 2).unwrap()),
            ["f2.txt", "f1.txt"]
        );
        assert_eq!(
            subjects(log(&runner, repo.path(), 4, 2).unwrap()),
            ["f0.txt"]
        );
        assert!(log(&runner, repo.path(), 9, 2).unwrap().is_empty());
        // The tags on a commit are read with it; branch names are not.
        assert!(all.iter().all(|entry| entry.tags.is_empty()));
        repo.git(&["tag", "v1"]);
        repo.git(&["tag", "-a", "-m", "annotated", "v1-annotated"]);
        repo.git(&["branch", "other"]);
        let mut tagged = log(&runner, repo.path(), 0, 2).unwrap();
        tagged[0].tags.sort();
        assert_eq!(tagged[0].tags, ["v1", "v1-annotated"]);
        assert!(tagged[1].tags.is_empty());
        repo.git(&["tag", "-d", "v1", "v1-annotated"]);
        repo.git(&["branch", "-D", "other"]);
        // The lists hold as many commits as were asked for, a page at least.
        assert_eq!(details(&runner, repo.path(), 3).unwrap().commits.len(), 5);

        // A merge shows what it brought into the branch it was made on.
        repo.git(&["checkout", "-q", "-b", "side"]);
        repo.commit("side.txt", "from the side\n");
        repo.git(&["checkout", "-q", "main"]);
        repo.commit("main.txt", "on main\n");
        repo.git(&["merge", "-q", "--no-ff", "-m", "Merge side", "side"]);
        let head = repo.git(&["rev-parse", "HEAD"]);
        let raw = diff(
            &runner,
            repo.path(),
            &DiffTarget::Commit(head.trim().into()),
        )
        .unwrap();
        let merge = crate::domain::details::parse_commit(&raw).unwrap();
        assert_eq!(merge.message, "Merge side");
        let paths: Vec<_> = merge.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["side.txt"]);
        // Both parents, the first one the commit it was made on.
        assert_eq!(merge.parents.len(), 2);
        assert_eq!(merge.parents[0], repo.git(&["rev-parse", "HEAD~1"]).trim());
        assert_eq!(merge.lines.get("side.txt"), Some(&(1, 0)));
        assert_eq!(merge.total_lines(), (1, 0));
        let inside = DiffTarget::CommitFile {
            hash: head.trim().into(),
            path: "side.txt".into(),
        };
        let brought = diff(&runner, repo.path(), &inside).unwrap();
        assert!(brought.contains("+from the side"), "{brought}");
    }

    #[test]
    fn the_graph_reads_all_branches_their_names_and_leaves_old_remote_ones_out() {
        let repo = TestRepo::new();
        let runner = isolated_runner();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let empty = graph(&runner, repo.path(), now, false).unwrap();
        assert_eq!(empty, GraphData::default(), "no commit yet");

        repo.commit("a.txt", "one\n");
        repo.git(&["tag", "v1"]);
        repo.git(&["tag", "-a", "-m", "annotated", "v1-annotated"]);
        let root = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
        repo.commit("b.txt", "two\n");
        repo.git(&["checkout", "-q", "-b", "side", &root]);
        repo.commit("c.txt", "three\n");
        let side = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
        repo.git(&["checkout", "-q", "main"]);
        let main = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
        // Remote branches without a remote: names under refs/remotes.
        repo.git(&["update-ref", "refs/remotes/origin/main", &main]);
        repo.git(&["update-ref", "refs/remotes/origin/theirs", &side]);
        repo.git(&[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ]);

        let data = graph(&runner, repo.path(), now, false).unwrap();
        let hashes: HashSet<&str> = data.commits.iter().map(|c| c.hash.as_str()).collect();
        assert_eq!(hashes.len(), 3);
        assert!(hashes.contains(root.as_str()) && hashes.contains(side.as_str()));
        assert_eq!(data.commits.last().unwrap().hash, root, "parents come last");
        let of = |hash: &str| data.commits.iter().find(|c| c.hash == hash).unwrap();
        assert_eq!(of(&main).parents, std::slice::from_ref(&root));
        assert_eq!(of(&main).subject, "b.txt");
        assert_eq!(of(&main).author, "Test");
        let mut names: Vec<_> = data
            .refs
            .iter()
            .map(|r| (r.name.as_str(), r.hash.as_str()))
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                ("main", main.as_str()),
                ("origin/main", main.as_str()),
                ("origin/theirs", side.as_str()),
                ("side", side.as_str()),
                ("v1", root.as_str()),
                ("v1-annotated", root.as_str()),
            ]
        );
        assert_eq!((data.hidden, data.cut), (0, false));

        // A hundred days on, the remote branch nobody has locally is old.
        let later = now + 100 * 86_400;
        let aged = graph(&runner, repo.path(), later, false).unwrap();
        assert_eq!(aged.hidden, 1);
        assert!(aged.refs.iter().all(|r| r.name != "origin/theirs"));
        assert_eq!(aged.commits.len(), 3, "its commit is still on side");
        let all = graph(&runner, repo.path(), later, true).unwrap();
        assert_eq!(all.hidden, 1);
        assert!(all.refs.iter().any(|r| r.name == "origin/theirs"));
        // Without the local branch its commit goes with it.
        repo.git(&["branch", "-D", "side"]);
        let gone = graph(&runner, repo.path(), later, false).unwrap();
        assert_eq!(gone.commits.len(), 2);
        assert_eq!(
            graph(&runner, repo.path(), later, true)
                .unwrap()
                .commits
                .len(),
            3
        );

        let dir = tempfile::tempdir().unwrap();
        assert!(graph(&runner, dir.path(), now, false).is_err());
    }

    // A `*` cannot stand in a file name on Windows.
    #[cfg(unix)]
    #[test]
    fn a_files_sections_hold_that_file_alone_when_its_name_is_a_pattern() {
        let repo = TestRepo::new();
        let runner = isolated_runner();
        std::fs::create_dir(repo.path().join("dir")).unwrap();
        repo.commit("dir/a*.txt", "a\n");
        repo.commit("dir/ab.txt", "b\n");
        repo.write("dir/a*.txt", "a\nmore\n");
        repo.write("dir/ab.txt", "b\nother\n");
        repo.git(&["add", "--all"]);
        repo.write("dir/a*.txt", "a\nmore\nstill\n");
        repo.write("dir/ab.txt", "b\nother\nagain\n");
        let shown = diff(
            &runner,
            repo.path(),
            &file("dir/a*.txt", ChangeKind::Modified),
        )
        .unwrap();
        for section in [Section::Unstaged, Section::Staged] {
            let text = section_diff(&shown, section);
            assert_eq!(text.matches("diff --git").count(), 1, "{text}");
            assert!(
                !text.contains("ab.txt") && !text.contains("other"),
                "{text}"
            );
        }
    }

    #[test]
    fn diffs_of_files_and_commits() {
        let repo = TestRepo::new();
        let runner = isolated_runner();
        repo.commit("a.txt", "one\n");
        repo.commit("b.txt", "two\n");
        repo.write("a.txt", "one\nchanged\n");
        repo.write("b.txt", "staged\n");
        repo.git(&["add", "b.txt"]);
        repo.write("-new.txt", "brand new\n");

        // Two sections: what is not staged, and what is.
        let sections = |path: &str, kind: ChangeKind| {
            let shown = diff(&runner, repo.path(), &file(path, kind)).unwrap();
            let unstaged = section_diff(&shown, Section::Unstaged).to_owned();
            let staged = section_diff(&shown, Section::Staged).to_owned();
            (unstaged, staged)
        };
        let (unstaged, staged) = sections("a.txt", ChangeKind::Modified);
        assert!(unstaged.contains("+changed"), "{unstaged}");
        assert_eq!(staged, "");
        let (unstaged, staged) = sections("b.txt", ChangeKind::Modified);
        assert_eq!(unstaged, "");
        assert!(
            staged.contains("-two") && staged.contains("+staged"),
            "{staged}"
        );
        repo.write("b.txt", "staged\nand more\n");
        let (unstaged, staged) = sections("b.txt", ChangeKind::Modified);
        assert!(
            unstaged.contains(" staged") && unstaged.contains("+and more"),
            "{unstaged}"
        );
        assert!(!unstaged.contains("-two"), "{unstaged}");
        assert!(
            staged.contains("-two") && !staged.contains("and more"),
            "{staged}"
        );
        // A name like an option is still a file; a file git does not track
        // is all unstaged.
        let (untracked, staged) = sections("-new.txt", ChangeKind::Added);
        assert!(untracked.contains("+brand new"), "{untracked}");
        assert!(untracked.contains("new file mode"), "{untracked}");
        assert_eq!(staged, "");
        // A new file that is staged, and a deleted one.
        repo.write("added.txt", "staged new\n");
        repo.git(&["add", "added.txt"]);
        let (unstaged, added) = sections("added.txt", ChangeKind::Added);
        assert!(added.contains("+staged new"), "{added}");
        assert_eq!(unstaged, "");
        std::fs::remove_file(repo.path().join("a.txt")).unwrap();
        let (deleted, _) = sections("a.txt", ChangeKind::Deleted);
        assert!(
            deleted.contains("-one") && deleted.contains("deleted file"),
            "{deleted}"
        );
        repo.write("a.txt", "one\nchanged\n");

        let head = repo.git(&["rev-parse", "HEAD"]);
        let head = head.trim();
        let raw = diff(&runner, repo.path(), &DiffTarget::Commit(head.into())).unwrap();
        let commit = crate::domain::details::parse_commit(&raw).unwrap();
        assert_eq!(commit.hash, head);
        assert_eq!(commit.author, "Test");
        assert_eq!(commit.message, "b.txt");
        assert_eq!(commit.refs, ["main"]);
        assert_eq!(
            commit.date.len(),
            "2026-11-12 20:03".len(),
            "{}",
            commit.date
        );
        assert_eq!(
            commit.files,
            [FileChange {
                path: "b.txt".into(),
                kind: ChangeKind::Added
            }]
        );
        assert_eq!(commit.lines.get("b.txt"), Some(&(1, 0)));
        assert_eq!(commit.parents.len(), 1);
        assert_eq!(commit.committer, None, "the author committed it");
        let inside = |path: &str| DiffTarget::CommitFile {
            hash: head.into(),
            path: path.into(),
        };
        let one = diff(&runner, repo.path(), &inside("b.txt")).unwrap();
        assert!(one.contains("+two") && !one.contains("Author"), "{one}");
        assert_eq!(diff(&runner, repo.path(), &inside("a.txt")).unwrap(), "");
        let bad = DiffTarget::CommitFile {
            hash: "--output=/tmp/x".into(),
            path: "b.txt".into(),
        };
        assert!(diff(&runner, repo.path(), &bad).is_err());

        // Before the first commit a new file is compared with nothing,
        // staged or not.
        let unborn = TestRepo::new();
        unborn.write("first.txt", "hello\n");
        let first = diff(
            &runner,
            unborn.path(),
            &file("first.txt", ChangeKind::Added),
        )
        .unwrap();
        assert!(
            section_diff(&first, Section::Unstaged).contains("+hello"),
            "{first}"
        );
        unborn.git(&["add", "first.txt"]);
        unborn.write("first.txt", "hello\nagain\n");
        let first = diff(
            &runner,
            unborn.path(),
            &file("first.txt", ChangeKind::Added),
        )
        .unwrap();
        assert!(
            section_diff(&first, Section::Staged).contains("+hello"),
            "{first}"
        );
        assert!(
            section_diff(&first, Section::Unstaged).contains("+again"),
            "{first}"
        );

        for bad in ["", "--output=/tmp/x", "HEAD"] {
            assert!(
                diff(&runner, repo.path(), &DiffTarget::Commit(bad.into())).is_err(),
                "{bad}"
            );
        }
        let missing = "0123456789abcdef0123456789abcdef01234567";
        assert!(diff(&runner, repo.path(), &DiffTarget::Commit(missing.into())).is_err());

        // A first commit, committed by somebody else than its author, with
        // a binary file.
        let other = TestRepo::new();
        other.write("pic.bin", "a\0b\n");
        other.write("text.txt", "x\ny\n");
        other.git(&["add", "."]);
        other.git(&[
            "commit",
            "-q",
            "--author=Ada <ada@example.org>",
            "-m",
            "by ada",
        ]);
        let head = other.git(&["rev-parse", "HEAD"]);
        let raw = diff(
            &runner,
            other.path(),
            &DiffTarget::Commit(head.trim().into()),
        )
        .unwrap();
        let commit = crate::domain::details::parse_commit(&raw).unwrap();
        assert_eq!(commit.author, "Ada");
        assert!(
            commit
                .committer
                .as_ref()
                .is_some_and(|(name, _)| name == "Test"),
            "{:?}",
            commit.committer
        );
        assert!(commit.parents.is_empty());
        assert_eq!(commit.files.len(), 2);
        assert_eq!(commit.lines.get("text.txt"), Some(&(2, 0)));
        assert_eq!(commit.lines.get("pic.bin"), None);
    }

    /// A diff driver with a command, set for a file type by an attribute: a
    /// user's `git diff` runs it, the view does not.
    #[cfg(unix)]
    #[test]
    fn the_view_runs_no_diff_driver_command() {
        use std::os::unix::fs::PermissionsExt;
        let repo = TestRepo::new();
        let runner = isolated_runner();
        repo.commit("a.bin", "one\n");
        let git_dir = repo.path().join(".git");
        let marker = git_dir.join("driver-ran");
        let driver = git_dir.join("driver.sh");
        let text = format!("#!/bin/sh\n: > '{}'\nexit 0\n", marker.display());
        std::fs::write(&driver, text).unwrap();
        std::fs::set_permissions(&driver, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(git_dir.join("info/attributes"), "*.bin diff=drv\n").unwrap();
        repo.git(&["config", "diff.drv.command", &driver.to_string_lossy()]);
        repo.write("a.bin", "one\ntwo\n");

        runner.run(repo.path(), &["diff"]).unwrap();
        assert!(marker.exists(), "the driver did not run for a user command");
        std::fs::remove_file(&marker).unwrap();

        let head = repo.git(&["rev-parse", "HEAD"]);
        diff(&runner, repo.path(), &file("a.bin", ChangeKind::Modified)).unwrap();
        repo.git(&["add", "a.bin"]);
        diff(&runner, repo.path(), &file("a.bin", ChangeKind::Modified)).unwrap();
        repo.write("new.bin", "x\n");
        diff(&runner, repo.path(), &file("new.bin", ChangeKind::Added)).unwrap();
        diff(
            &runner,
            repo.path(),
            &DiffTarget::Commit(head.trim().into()),
        )
        .unwrap();
        let inside = DiffTarget::CommitFile {
            hash: head.trim().into(),
            path: "a.bin".into(),
        };
        assert!(
            diff(&runner, repo.path(), &inside)
                .unwrap()
                .contains("+one")
        );
        assert!(
            !marker.exists(),
            "the view ran the repository's diff driver"
        );
    }

    /// The repository names an external diff program, a textconv filter and
    /// a gpg program. A user's own `git diff` and `git log` run them; the
    /// view does not.
    #[cfg(unix)]
    #[test]
    fn the_view_runs_no_program_the_repository_names() {
        use std::os::unix::fs::PermissionsExt;
        let repo = TestRepo::new();
        let runner = isolated_runner();
        repo.commit("a.bin", "one\n");
        let git_dir = repo.path().join(".git");
        let script = |name: &str, body: &str| {
            let marker = git_dir.join(format!("{name}-ran"));
            let path = git_dir.join(format!("{name}.sh"));
            let text = format!("#!/bin/sh\n: > '{}'\n{body}\n", marker.display());
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            (path.to_string_lossy().into_owned(), marker)
        };
        let (external, external_ran) = script("external", "exit 0");
        let (textconv, textconv_ran) = script("textconv", "cat \"$1\"");
        let (gpg, gpg_ran) = script("gpg", "exit 1");

        // HEAD with a signature header, as in the probe's test.
        let plain = repo.git(&["cat-file", "commit", "HEAD"]);
        let (headers, message) = plain.split_once("\n\n").unwrap();
        let signed = format!(
            "{headers}\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n abcd\n -----END PGP SIGNATURE-----\n\n{message}"
        );
        let object = git_dir.join("signed-commit");
        std::fs::write(&object, signed).unwrap();
        let hash = repo.git(&[
            "hash-object",
            "-t",
            "commit",
            "-w",
            &object.to_string_lossy(),
        ]);
        let hash = hash.trim().to_owned();
        repo.git(&["update-ref", "refs/heads/main", &hash]);

        std::fs::write(git_dir.join("info/attributes"), "*.bin diff=conv\n").unwrap();
        repo.git(&["config", "diff.conv.textconv", &textconv]);
        repo.git(&["config", "gpg.program", &gpg]);
        repo.git(&["config", "log.showSignature", "true"]);
        repo.write("a.bin", "one\ntwo\n");

        // The settings are live: a user's commands run all three.
        runner.run(repo.path(), &["diff"]).unwrap();
        assert!(
            textconv_ran.exists(),
            "textconv did not run for a user command"
        );
        repo.git(&["config", "diff.external", &external]);
        runner.run(repo.path(), &["diff"]).unwrap();
        assert!(
            external_ran.exists(),
            "diff.external did not run for a user command"
        );
        runner.run(repo.path(), &["log", "-1"]).unwrap();
        assert!(
            gpg_ran.exists(),
            "gpg.program did not run for a user command"
        );
        for marker in [&external_ran, &textconv_ran, &gpg_ran] {
            std::fs::remove_file(marker).unwrap();
        }

        let d = details(&runner, repo.path(), 0).unwrap();
        assert_eq!(d.commits[0].hash, hash);
        let modified = diff(&runner, repo.path(), &file("a.bin", ChangeKind::Modified)).unwrap();
        assert!(modified.contains("+two"), "{modified}");
        repo.git(&["add", "a.bin"]);
        diff(&runner, repo.path(), &file("a.bin", ChangeKind::Modified)).unwrap();
        repo.write("new.bin", "x\n");
        diff(&runner, repo.path(), &file("new.bin", ChangeKind::Added)).unwrap();
        let shown = diff(&runner, repo.path(), &DiffTarget::Commit(hash.clone())).unwrap();
        assert!(shown.contains("a.bin"), "{shown}");
        let inside = DiffTarget::CommitFile {
            hash,
            path: "a.bin".into(),
        };
        assert!(
            diff(&runner, repo.path(), &inside)
                .unwrap()
                .contains("+one")
        );
        log(&runner, repo.path(), 0, 5).unwrap();
        assert_eq!(
            graph(&runner, repo.path(), 0, true).unwrap().commits.len(),
            1
        );
        for (name, marker) in [
            ("diff.external", &external_ran),
            ("textconv", &textconv_ran),
            ("gpg.program", &gpg_ran),
        ] {
            assert!(!marker.exists(), "the view ran the repository's {name}");
        }
    }
}
