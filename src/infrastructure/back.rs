//! Back to the main branch from a branch whose upstream is gone: the git
//! commands of it, and what is decided between them.

use crate::domain::back::{
    BackToMain, LocalChanges, ask_head_args, changes_args, delete_args, force_delete_args,
    head_args, is_main_line, kept_line, local_args, merged_args, not_merged_tip_line, parse_head,
    pull_args, skipped_line, stopped_line, switch_args, tip_args, unknown_line,
};
use crate::domain::checkout::{refused_for_changes, stash_before};
use crate::domain::naming::title;
use crate::domain::output::ProcessOutput;
use crate::infrastructure::git::GitRunner;
use std::io;
use std::path::Path;

/// Everything the commands of one way back printed, and how it ended.
struct Printed(ProcessOutput);

impl Printed {
    fn new() -> Self {
        Self(ProcessOutput {
            exit_code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
        })
    }

    /// Run a command of the way back; `false` when it failed, which ends
    /// the way with its exit code.
    fn step(&mut self, runner: &GitRunner, dir: &Path, args: &[String]) -> io::Result<bool> {
        let out = runner.run(dir, args)?;
        self.0.stdout.push_str(&out.stdout);
        self.0.stderr.push_str(&out.stderr);
        if !out.success() {
            self.0.exit_code = out.exit_code;
        }
        Ok(out.success())
    }

    /// The way ends here as failed, with `line` as the reason.
    fn failed(mut self, line: &str) -> ProcessOutput {
        if self.0.success() {
            self.0.exit_code = Some(1);
        }
        self.0.stderr.push_str(line);
        self.0.stderr.push('\n');
        self.0
    }
}

/// The default branch of `remote` as the clone knows it.
fn known_main(runner: &GitRunner, dir: &Path, remote: &str) -> io::Result<Option<String>> {
    let out = runner.query(dir, &head_args(remote))?;
    Ok(out
        .success()
        .then(|| parse_head(&out.stdout, remote))
        .flatten())
}

/// Take the repository at `dir` back to the main branch, the default
/// branch of the remote: switch to it, pull fast-forward only, and delete
/// the branch that was left when git sees it as merged. A clone that does
/// not know the main branch asks the remote once. Every failure ends the
/// way where it is; a branch that is not merged stays, which is none.
pub fn back_to_main(
    runner: &GitRunner,
    dir: &Path,
    back: &BackToMain,
) -> io::Result<ProcessOutput> {
    let remote = back.remote.as_str();
    let mut printed = Printed::new();
    let mut main = known_main(runner, dir, remote)?;
    if main.is_none() {
        // What git says when the remote cannot be asked stays in the output.
        printed.step(runner, dir, &ask_head_args(remote))?;
        main = known_main(runner, dir, remote)?;
    }
    let Some(main) = main else {
        return Ok(printed.failed(&unknown_line(remote)));
    };
    if main == back.old {
        return Ok(printed.failed(&is_main_line(&back.old, remote)));
    }
    if back.changes == LocalChanges::Stash && !printed.step(runner, dir, &stash_before(&main))? {
        return Ok(printed.0);
    }
    let local = runner.query(dir, &local_args(&main))?.success();
    if !printed.step(runner, dir, &switch_args(&main, remote, local))? {
        // git says why in the user's language: a failure while there are
        // local changes counts as stopped by them too.
        let changes = refused_for_changes(&printed.0.stderr)
            || !runner.query(dir, &changes_args())?.stdout.trim().is_empty();
        return Ok(match back.changes {
            LocalChanges::Stop if changes => printed.failed(&stopped_line(&main)),
            LocalChanges::Skip if changes => ProcessOutput {
                exit_code: Some(0),
                stdout: format!("{}\n", skipped_line(&title(dir))),
                stderr: String::new(),
            },
            LocalChanges::Stop | LocalChanges::Stash | LocalChanges::Skip => printed.0,
        });
    }
    if !printed.step(runner, dir, &pull_args())? {
        return Ok(printed.0);
    }
    // A merged pull request that ends on the branch's tip proves it merged,
    // a squash merge too; a tip past it has commits -D would lose.
    if let Some(head) = &back.merged_head {
        let tip = runner.query(dir, &tip_args(&back.old))?;
        if tip.success() && tip.stdout.trim() == head {
            printed.step(runner, dir, &force_delete_args(&back.old))?;
            return Ok(printed.0);
        }
        printed.0.stdout.push_str(&not_merged_tip_line(&back.old));
        printed.0.stdout.push('\n');
    }
    // Only a branch git does not see as merged is kept without a failure.
    let merged = runner.query(dir, &merged_args(&back.old))?;
    if merged.exit_code == Some(1) {
        printed.0.stdout.push_str(&kept_line(&back.old));
        printed.0.stdout.push('\n');
        return Ok(printed.0);
    }
    printed.step(runner, dir, &delete_args(&back.old))?;
    Ok(printed.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::testutil::{TestRepo, isolated_runner};

    /// A remote with `main`, and a clone of it on the branch `topic`,
    /// which has a commit of its own and is pushed. The third repository
    /// is the other clone, where the pull requests are merged.
    fn scene() -> (TestRepo, TestRepo, TestRepo) {
        let remote = TestRepo::bare();
        let other = TestRepo::clone_of(&remote);
        other.commit("a.txt", "a\n");
        other.git(&["push", "-q", "-u", "origin", "main"]);
        let work = TestRepo::clone_of(&remote);
        work.git(&["switch", "-q", "-c", "topic"]);
        work.commit("topic.txt", "topic\n");
        work.git(&["push", "-q", "-u", "origin", "topic"]);
        (remote, other, work)
    }

    /// The pull request of `topic` is merged on the remote, as a merge
    /// or squashed, and its branch deleted there; `work` has fetched.
    fn merge_on_remote(other: &TestRepo, work: &TestRepo, squash: bool) {
        other.git(&["fetch", "-q"]);
        if squash {
            other.git(&["merge", "-q", "--squash", "origin/topic"]);
            other.git(&["commit", "-q", "-m", "topic, squashed"]);
        } else {
            other.git(&[
                "merge",
                "-q",
                "--no-ff",
                "-m",
                "Merge topic",
                "origin/topic",
            ]);
        }
        other.git(&["push", "-q", "origin", "main", ":topic"]);
        work.git(&["fetch", "-q", "--prune"]);
    }

    fn back(changes: LocalChanges) -> BackToMain {
        BackToMain {
            remote: "origin".into(),
            old: "topic".into(),
            changes,
            merged_head: None,
        }
    }

    fn branch(repo: &TestRepo) -> String {
        repo.git(&["branch", "--show-current"]).trim().to_owned()
    }

    fn has_topic(repo: &TestRepo) -> bool {
        !repo.git(&["branch", "--list", "topic"]).trim().is_empty()
    }

    fn hash(repo: &TestRepo, rev: &str) -> String {
        repo.git(&["rev-parse", rev]).trim().to_owned()
    }

    #[test]
    fn a_merged_branch_is_left_for_the_pulled_main_and_deleted() {
        let (_remote, other, work) = scene();
        merge_on_remote(&other, &work, false);
        let runner = isolated_runner();
        let out = back_to_main(&runner, work.path(), &back(LocalChanges::Stop)).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(branch(&work), "main");
        assert_eq!(hash(&work, "HEAD"), hash(&other, "HEAD"), "pulled");
        assert!(!has_topic(&work));
        assert!(!out.stdout.contains("is kept"), "{out:?}");
    }

    #[test]
    fn a_branch_git_does_not_see_as_merged_is_kept_without_a_failure() {
        // Squashed on the remote: its commits are not in main.
        let (_remote, other, work) = scene();
        merge_on_remote(&other, &work, true);
        let runner = isolated_runner();
        let out = back_to_main(&runner, work.path(), &back(LocalChanges::Stop)).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(branch(&work), "main");
        assert_eq!(hash(&work, "HEAD"), hash(&other, "HEAD"), "pulled");
        assert!(has_topic(&work));
        assert!(out.stdout.contains(&kept_line("topic")), "{out:?}");
    }

    #[test]
    fn a_squashed_pull_request_that_ends_on_the_tip_deletes_the_branch() {
        let (_remote, other, work) = scene();
        let tip = hash(&work, "topic");
        merge_on_remote(&other, &work, true);
        let runner = isolated_runner();
        let merged = BackToMain {
            merged_head: Some(tip),
            ..back(LocalChanges::Stop)
        };
        let out = back_to_main(&runner, work.path(), &merged).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(branch(&work), "main");
        assert!(!has_topic(&work), "deleted with -D: {out:?}");
    }

    #[test]
    fn commits_after_the_merged_pull_request_keep_the_branch() {
        let (_remote, other, work) = scene();
        let tip = hash(&work, "topic");
        work.commit("later.txt", "later\n");
        merge_on_remote(&other, &work, true);
        let runner = isolated_runner();
        let merged = BackToMain {
            merged_head: Some(tip),
            ..back(LocalChanges::Stop)
        };
        let out = back_to_main(&runner, work.path(), &merged).unwrap();
        assert!(out.success(), "{out:?}");
        assert!(has_topic(&work), "the later commit stays: {out:?}");
        assert!(
            out.stdout.contains(&not_merged_tip_line("topic")),
            "{out:?}"
        );
        assert!(out.stdout.contains(&kept_line("topic")), "{out:?}");
    }

    #[test]
    fn local_changes_that_stop_the_switch_stop_it_are_skipped_or_stashed() {
        let (_remote, other, work) = scene();
        merge_on_remote(&other, &work, false);
        // The local main has no topic.txt yet: the change cannot go along.
        work.write("topic.txt", "changed\n");
        work.write("new.txt", "new\n");
        let runner = isolated_runner();

        let out = back_to_main(&runner, work.path(), &back(LocalChanges::Stop)).unwrap();
        assert!(!out.success(), "{out:?}");
        assert!(out.stderr.contains(&stopped_line("main")), "{out:?}");
        assert_eq!(branch(&work), "topic");

        let out = back_to_main(&runner, work.path(), &back(LocalChanges::Skip)).unwrap();
        assert!(out.success(), "{out:?}");
        let name = title(work.path());
        assert_eq!(out.stdout, format!("{name}: local changes, skipped\n"));
        assert!(out.stderr.is_empty(), "{out:?}");
        assert_eq!(branch(&work), "topic");
        assert!(work.git(&["stash", "list"]).is_empty());

        let out = back_to_main(&runner, work.path(), &back(LocalChanges::Stash)).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(branch(&work), "main");
        assert_eq!(hash(&work, "HEAD"), hash(&other, "HEAD"), "pulled");
        assert!(!has_topic(&work));
        let stashes = work.git(&["stash", "list"]);
        assert_eq!(stashes.lines().count(), 1, "{stashes}");
        assert!(stashes.contains("multigit: before checking out main"));
        assert!(!work.path().join("new.txt").exists(), "stashed too");
        assert!(work.git(&["status", "--porcelain"]).is_empty());
    }

    #[test]
    fn a_main_with_commits_of_its_own_stops_the_way_and_the_branch_stays() {
        let (_remote, other, work) = scene();
        merge_on_remote(&other, &work, false);
        work.git(&["switch", "-q", "main"]);
        work.commit("own.txt", "own\n");
        let own = hash(&work, "HEAD");
        work.git(&["switch", "-q", "topic"]);
        let runner = isolated_runner();
        let out = back_to_main(&runner, work.path(), &back(LocalChanges::Stop)).unwrap();
        assert!(!out.success(), "{out:?}");
        assert!(!out.stderr.trim().is_empty(), "git says why");
        assert_eq!(branch(&work), "main");
        assert_eq!(hash(&work, "HEAD"), own, "nothing was pulled");
        assert!(has_topic(&work));
        // Not stopped by local changes: nothing to offer a stash for.
        assert!(!out.stderr.contains(&stopped_line("main")), "{out:?}");
    }

    #[test]
    fn a_clone_that_does_not_know_the_main_branch_asks_the_remote_once() {
        let (remote, other, work) = scene();
        merge_on_remote(&other, &work, false);
        // No note of the remote's default branch, no local main, and a
        // second remote that has a main as well.
        work.git(&["symbolic-ref", "-d", "refs/remotes/origin/HEAD"]);
        work.git(&["branch", "-q", "-D", "main"]);
        let url = remote.path().to_string_lossy().into_owned();
        work.git(&["remote", "add", "fork", &url]);
        work.git(&["fetch", "-q", "fork"]);
        let runner = isolated_runner();

        // The branch to leave is the main branch: nothing happens.
        let on_main = BackToMain {
            old: "main".into(),
            ..back(LocalChanges::Stop)
        };
        let out = back_to_main(&runner, work.path(), &on_main).unwrap();
        assert!(!out.success(), "{out:?}");
        assert!(out.stderr.contains(&is_main_line("main", "origin")));
        assert_eq!(branch(&work), "topic");
        // The remote was asked: the clone knows its main branch now.
        assert_eq!(
            work.git(&["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
                .trim(),
            "origin/main"
        );

        work.git(&["symbolic-ref", "-d", "refs/remotes/origin/HEAD"]);
        let out = back_to_main(&runner, work.path(), &back(LocalChanges::Stop)).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(branch(&work), "main");
        assert_eq!(hash(&work, "HEAD"), hash(&other, "HEAD"));
        assert_eq!(
            work.git(&["rev-parse", "--abbrev-ref", "main@{upstream}"])
                .trim(),
            "origin/main"
        );
        assert!(!has_topic(&work));
    }

    #[test]
    fn a_main_branch_nobody_knows_stops_the_way_before_anything_moves() {
        let (_remote, other, work) = scene();
        merge_on_remote(&other, &work, false);
        work.git(&["symbolic-ref", "-d", "refs/remotes/origin/HEAD"]);
        let nowhere = work.path().with_file_name("nowhere.git");
        work.git(&["remote", "set-url", "origin", &nowhere.to_string_lossy()]);
        let runner = isolated_runner();
        let out = back_to_main(&runner, work.path(), &back(LocalChanges::Stop)).unwrap();
        assert!(!out.success(), "{out:?}");
        assert!(out.stderr.contains(&unknown_line("origin")), "{out:?}");
        assert_eq!(branch(&work), "topic");
        assert!(has_topic(&work));
    }
}
