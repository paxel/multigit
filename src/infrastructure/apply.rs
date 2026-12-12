//! A commit of one repository applied to another as a patch: the same
//! message and author, on the branch the other has checked out.

use crate::domain::output::ProcessOutput;
use crate::infrastructure::git::GitRunner;
use std::io;
use std::path::{Path, PathBuf};

fn failed(message: impl Into<String>) -> ProcessOutput {
    ProcessOutput {
        exit_code: Some(1),
        stdout: String::new(),
        stderr: format!("{}\n", message.into()),
    }
}

/// The folder git keeps a running `am` or `rebase` in, in `dir`.
fn git_path(runner: &GitRunner, dir: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    let out = runner.query(dir, &["rev-parse", "--git-path", name])?;
    if !out.success() {
        return Ok(None);
    }
    Ok(Some(dir.join(out.stdout.trim())))
}

/// Apply commit `hash` of the repository at `source` to the one at `dir`:
/// `git format-patch` there, `git am --3way` here. When it does not apply,
/// the `am` is aborted and the repository is as it was. A repository in
/// the middle of an `am` or a rebase is left alone, and a merge commit,
/// which has no patch, is not applied.
pub fn apply_commit(
    runner: &GitRunner,
    dir: &Path,
    source: &Path,
    hash: &str,
) -> io::Result<ProcessOutput> {
    if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(failed(format!("not a commit hash: {hash}")));
    }
    let parents = runner.query(source, &["rev-list", "--parents", "-n", "1", hash])?;
    if parents.stdout.split_whitespace().count() > 2 {
        return Ok(failed("a merge commit has no patch to apply"));
    }
    let patch = runner.query(
        source,
        &["format-patch", "-1", "--stdout", "--no-signature", hash],
    )?;
    if !patch.success() || patch.stdout.trim().is_empty() {
        let why = patch.stderr.trim();
        return Ok(failed(format!("cannot make a patch of {hash}: {why}")));
    }
    for busy in ["rebase-apply", "rebase-merge"] {
        if git_path(runner, dir, busy)?.is_some_and(|p| p.exists()) {
            return Ok(failed("an am or a rebase is in progress here: left alone"));
        }
    }
    let Some(file) = git_path(runner, dir, "multigit-apply.patch")? else {
        return Ok(failed("not a git repository"));
    };
    std::fs::write(&file, &patch.stdout)?;
    let file_arg = file.to_string_lossy().into_owned();
    let applied = runner.run(dir, &["am", "--3way", "--quiet", &file_arg]);
    let _ = std::fs::remove_file(&file);
    let mut applied = applied?;
    if !applied.success() {
        // Nothing was in progress before, so a session now is this am's.
        // Without one (a dirty index stops `am` before it starts) there is
        // nothing to abort, and nothing was touched.
        let started = git_path(runner, dir, "rebase-apply")?.is_some_and(|p| p.exists());
        let note = if !started {
            "does not apply: the repository is as it was"
        } else if runner.run(dir, &["am", "--abort"])?.success() {
            "does not apply: aborted, the repository is as it was"
        } else {
            "does not apply, and `git am --abort` failed too"
        };
        applied.stderr.push_str(&format!("{note}\n"));
    }
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::details::{ChangeKind, DiffTarget, FileChange};
    use crate::domain::patch::{changed_lines, hunk_lines};
    use crate::domain::staging::{LinesAct, Section, section_diff};
    use crate::infrastructure::details::diff;
    use crate::infrastructure::testutil::{TestRepo, isolated_runner};
    use std::collections::BTreeSet;

    #[test]
    fn a_commit_lands_elsewhere_with_its_message_and_author_or_not_at_all() {
        let runner = isolated_runner();
        let source = TestRepo::new();
        source.commit("a.txt", "one\ntwo\nthree\n");
        source.write("a.txt", "one\nTWO\nthree\n");
        source.git(&["commit", "-q", "-am", "Fix two"]);
        let hash = source.git(&["rev-parse", "HEAD"]).trim().to_owned();

        // A repository with the same file takes it.
        let target = TestRepo::new();
        target.commit("a.txt", "one\ntwo\nthree\n");
        let out = apply_commit(&runner, target.path(), source.path(), &hash).unwrap();
        assert!(out.success(), "{}", out.stderr);
        assert_eq!(
            target.git(&["log", "-1", "--format=%s %an"]).trim(),
            "Fix two Test"
        );
        assert!(!target.path().join(".git/multigit-apply.patch").exists());

        // One whose file differs too much is left as it was.
        let other = TestRepo::new();
        other.commit("a.txt", "something else\n");
        let before = other.git(&["rev-parse", "HEAD"]);
        let out = apply_commit(&runner, other.path(), source.path(), &hash).unwrap();
        assert!(!out.success());
        assert!(out.stderr.contains("aborted"), "{}", out.stderr);
        assert_eq!(other.git(&["rev-parse", "HEAD"]), before);
        assert!(!other.path().join(".git/rebase-apply").exists());
        assert_eq!(other.git(&["status", "--porcelain"]), "");

        // Local changes to the patched file, staged, unstaged and new,
        // are all still there after it did not apply.
        let dirty = TestRepo::new();
        dirty.commit("a.txt", "one\ntwo\nthree\n");
        dirty.write("a.txt", "one\nstaged\nthree\n");
        dirty.git(&["add", "a.txt"]);
        dirty.write("a.txt", "one\nstaged\nthree\nunstaged\n");
        dirty.write("new.txt", "untracked\n");
        let status = dirty.git(&["status", "--porcelain"]);
        let out = apply_commit(&runner, dirty.path(), source.path(), &hash).unwrap();
        assert!(!out.success());
        assert_eq!(dirty.git(&["status", "--porcelain"]), status);
        assert!(!dirty.git(&["diff", "--cached", "--stat"]).is_empty());
        let worktree = std::fs::read_to_string(dirty.path().join("a.txt")).unwrap();
        assert_eq!(worktree, "one\nstaged\nthree\nunstaged\n");
        assert!(dirty.path().join("new.txt").exists());
        assert!(!dirty.path().join(".git/rebase-apply").exists());

        // One in the middle of an am is not touched.
        std::fs::create_dir(other.path().join(".git/rebase-apply")).unwrap();
        let out = apply_commit(&runner, other.path(), source.path(), &hash).unwrap();
        assert!(out.stderr.contains("left alone"), "{}", out.stderr);
        assert!(other.path().join(".git/rebase-apply").exists());

        // A merge commit has no patch.
        source.git(&["checkout", "-q", "-b", "side", "HEAD~1"]);
        source.commit("b.txt", "b\n");
        source.git(&["checkout", "-q", "-"]);
        source.git(&["merge", "-q", "--no-edit", "side"]);
        let merge = source.git(&["rev-parse", "HEAD"]).trim().to_owned();
        let out = apply_commit(&runner, target.path(), source.path(), &merge).unwrap();
        assert!(out.stderr.contains("merge commit"), "{}", out.stderr);
    }

    /// The numbers from 1 to 20, one a line, `changes` applied: a number
    /// and what stands there instead (nothing takes it away).
    fn numbers(changes: &[(usize, &[&str])]) -> String {
        let mut text = String::new();
        for n in 1..=20 {
            match changes.iter().find(|(at, _)| *at == n) {
                Some((_, instead)) => instead
                    .iter()
                    .for_each(|l| text.push_str(&format!("{l}\n"))),
                None => text.push_str(&format!("{n}\n")),
            }
        }
        text
    }

    /// Lines of the file at `path` in the Files tab's `section` acted on
    /// as the pane does: the lines that read `picks`, or with `hunk` the
    /// hunk of the first of them. Returns whether git took it.
    fn act_on(
        runner: &GitRunner,
        repo: &TestRepo,
        path: &str,
        kind: ChangeKind,
        act: LinesAct,
        picks: &[&str],
        hunk: bool,
    ) -> ProcessOutput {
        let shown = diff(
            runner,
            repo.path(),
            &DiffTarget::File(FileChange {
                path: path.to_owned(),
                kind,
            }),
        )
        .unwrap();
        let diff = section_diff(&shown, act.section());
        let places: Vec<usize> = diff
            .lines()
            .enumerate()
            .filter(|(_, line)| picks.contains(line))
            .map(|(at, _)| at)
            .collect();
        assert_eq!(places.len(), picks.len(), "{picks:?} in {diff}");
        let picked: BTreeSet<usize> = if hunk {
            hunk_lines(diff, places[0]).into_iter().collect()
        } else {
            places.into_iter().collect()
        };
        let patch = act.patch(path, diff, &picked).unwrap();
        let file = repo.path().join(".git/lines.patch");
        std::fs::write(&file, patch).unwrap();
        let mut out = None;
        for step in act.steps(&file.to_string_lossy()) {
            out = Some(runner.run(repo.path(), &step).unwrap());
        }
        out.unwrap()
    }

    #[test]
    fn single_lines_and_hunks_are_staged_unstaged_and_discarded() {
        let runner = isolated_runner();
        let repo = TestRepo::new();
        repo.commit("f.txt", &numbers(&[]));
        // Three hunks: the first changes a line, the one in the middle adds
        // one, the last takes one away.
        let worktree = numbers(&[(2, &["two"]), (10, &["10", "10b"]), (18, &[])]);
        repo.write("f.txt", &worktree);
        let index = || repo.git(&["show", ":f.txt"]);
        let read = || std::fs::read_to_string(repo.path().join("f.txt")).unwrap();
        let act = |act: LinesAct, picks: &[&str], hunk: bool| {
            let out = act_on(
                &runner,
                &repo,
                "f.txt",
                ChangeKind::Modified,
                act,
                picks,
                hunk,
            );
            assert!(out.success(), "{act:?} {picks:?}: {}", out.stderr);
        };

        // An added line alone, next to the removed one it replaces: that
        // one stays.
        act(LinesAct::Stage, &["+two"], false);
        assert_eq!(index(), numbers(&[(2, &["2", "two"])]));
        assert_eq!(read(), worktree);
        // The last hunk, after the staged line moved the index's lines.
        act(LinesAct::Stage, &["-18"], true);
        assert_eq!(index(), numbers(&[(2, &["2", "two"]), (18, &[])]));
        assert_eq!(read(), worktree);
        // Unstaging the added line takes it out of the index alone.
        act(LinesAct::Unstage, &["+two"], false);
        assert_eq!(index(), numbers(&[(18, &[])]));
        assert_eq!(read(), worktree);
        // The removed and the added line together.
        act(LinesAct::Stage, &["-2", "+two"], false);
        assert_eq!(index(), numbers(&[(2, &["two"]), (18, &[])]));
        // Unstaging the first hunk whole.
        act(LinesAct::Unstage, &["-2"], true);
        assert_eq!(index(), numbers(&[(18, &[])]));
        assert_eq!(read(), worktree);

        // Discarding the line the middle hunk added: the index stays.
        act(LinesAct::Discard, &["+10b"], false);
        let worktree = numbers(&[(2, &["two"]), (18, &[])]);
        assert_eq!(read(), worktree);
        assert_eq!(index(), numbers(&[(18, &[])]));
        // Discarding a removed line brings it back before its replacement.
        act(LinesAct::Discard, &["-2"], false);
        assert_eq!(read(), numbers(&[(2, &["2", "two"]), (18, &[])]));
        // The first hunk whole: the file is as staged.
        act(LinesAct::Discard, &["+two"], true);
        assert_eq!(read(), index());
        assert_eq!(repo.git(&["diff", "--stat"]), "");

        // A patch that no longer fits changes nothing.
        repo.write("f.txt", &numbers(&[(5, &["five"])]));
        let shown = diff(
            &runner,
            repo.path(),
            &DiffTarget::File(FileChange {
                path: "f.txt".into(),
                kind: ChangeKind::Modified,
            }),
        )
        .unwrap();
        let unstaged = section_diff(&shown, Section::Unstaged).to_owned();
        repo.write("f.txt", &numbers(&[(5, &["FIVE"])]));
        let picked: BTreeSet<usize> = changed_lines(&unstaged).into_iter().collect();
        let patch = LinesAct::Discard
            .patch("f.txt", &unstaged, &picked)
            .unwrap();
        let file = repo.path().join(".git/lines.patch");
        std::fs::write(&file, patch).unwrap();
        let before = index();
        let out = runner
            .run(
                repo.path(),
                &LinesAct::Discard.steps(&file.to_string_lossy())[0],
            )
            .unwrap();
        assert!(!out.success());
        assert_eq!(read(), numbers(&[(5, &["FIVE"])]));
        assert_eq!(index(), before);
    }

    #[test]
    fn lines_of_an_untracked_file_are_staged_as_a_new_file_with_just_them() {
        let runner = isolated_runner();
        let repo = TestRepo::new();
        repo.commit("kept.txt", "kept\n");
        repo.write("new.txt", "a\nb\nc\n");
        let act = |act: LinesAct, picks: &[&str], hunk: bool| {
            let out = act_on(
                &runner,
                &repo,
                "new.txt",
                ChangeKind::Added,
                act,
                picks,
                hunk,
            );
            assert!(out.success(), "{act:?} {picks:?}: {}", out.stderr);
        };
        act(LinesAct::Stage, &["+b"], false);
        assert_eq!(repo.git(&["show", ":new.txt"]), "b\n");
        let read = || std::fs::read_to_string(repo.path().join("new.txt")).unwrap();
        assert_eq!(read(), "a\nb\nc\n");
        // Now tracked, the rest is unstaged as any change.
        act(LinesAct::Stage, &["+c"], false);
        assert_eq!(repo.git(&["show", ":new.txt"]), "b\nc\n");
        act(LinesAct::Unstage, &["+b", "+c"], false);
        assert_eq!(repo.git(&["ls-files", "new.txt"]), "", "untracked again");
        assert_eq!(read(), "a\nb\nc\n");
        // Discarding a line of a file git does not track.
        act(LinesAct::Discard, &["+b"], false);
        assert_eq!(read(), "a\nc\n");
        // All of it: the file goes.
        act(LinesAct::Discard, &["+a"], true);
        assert!(!repo.path().join("new.txt").exists());
    }

    #[test]
    fn lines_of_a_deleted_file_are_staged_and_the_whole_file_deletes_it() {
        let runner = isolated_runner();
        let repo = TestRepo::new();
        repo.commit("gone.txt", "a\nb\nc\n");
        std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
        let act = |act: LinesAct, picks: &[&str], hunk: bool| {
            let out = act_on(
                &runner,
                &repo,
                "gone.txt",
                ChangeKind::Deleted,
                act,
                picks,
                hunk,
            );
            assert!(out.success(), "{act:?} {picks:?}: {}", out.stderr);
        };
        act(LinesAct::Stage, &["-b"], false);
        assert_eq!(repo.git(&["show", ":gone.txt"]), "a\nc\n");
        act(LinesAct::Stage, &["-a"], true);
        assert_eq!(repo.git(&["ls-files", "gone.txt"]), "");
        assert!(!repo.path().join("gone.txt").exists());
    }
}
