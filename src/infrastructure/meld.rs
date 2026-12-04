//! A commit melded into its parent: one commit with the files of the later
//! one, written by the parent's author, and the rest of the branch on top.

use crate::domain::output::ProcessOutput;
use crate::domain::rewrite::{
    MeldFacts, meld_commit_args, meld_parent_args, meld_rebase_args, message_args,
    on_upstream_args, parse_meld_parent,
};
use crate::infrastructure::git::GitRunner;
use std::io;
use std::path::Path;

fn failed(message: impl Into<String>) -> ProcessOutput {
    ProcessOutput {
        exit_code: Some(1),
        stdout: String::new(),
        stderr: format!("{}\n", message.into()),
    }
}

/// The whole message of the commit `hash`.
fn message(runner: &GitRunner, dir: &Path, hash: &str) -> Option<String> {
    let out = runner.query(dir, &message_args(hash)).ok()?;
    out.success().then(|| out.stdout.trim_end().to_owned())
}

/// What is asked before the commit `hash` is melded into `parent`: both
/// messages, and whether the parent is on the upstream branch (a branch
/// without one makes git fail: the commit is on none).
pub fn meld_facts(runner: &GitRunner, dir: &Path, hash: &str, parent: &str) -> Option<MeldFacts> {
    let parent_message = message(runner, dir, parent)?;
    let message = message(runner, dir, hash)?;
    let pushed = runner
        .query(dir, &on_upstream_args(parent))
        .is_ok_and(|out| out.success());
    Some(MeldFacts {
        pushed,
        parent_message,
        message,
    })
}

/// Meld the commit `hash` into its parent, with the message in `file`.
/// The melded commit is written first and nothing moves; then a rebase
/// puts the branch and the commits after `hash` on it, uncommitted changes
/// put aside and brought back. A merge is neither melded nor melded into.
pub fn meld(runner: &GitRunner, dir: &Path, hash: &str, file: &str) -> io::Result<ProcessOutput> {
    if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(failed(format!("not a commit hash: {hash}")));
    }
    let own = runner.query(dir, &["rev-list", "--parents", "-n", "1", hash])?;
    if !own.success() {
        return Ok(own);
    }
    if own.stdout.split_whitespace().count() != 2 {
        return Ok(failed("only a commit with one parent is melded into it"));
    }
    let read = runner.query(dir, &meld_parent_args(hash))?;
    if !read.success() {
        return Ok(read);
    }
    let Some(parent) = parse_meld_parent(&read.stdout) else {
        return Ok(failed(format!("cannot read the parent of {hash}")));
    };
    if parent.parents.len() > 1 {
        return Ok(failed("a commit is not melded into a merge commit"));
    }
    // git takes the author of a commit it writes from the environment.
    let author = runner
        .clone()
        .with_env("GIT_AUTHOR_NAME", &parent.author)
        .with_env("GIT_AUTHOR_EMAIL", &parent.email)
        .with_env("GIT_AUTHOR_DATE", &parent.date);
    let written = author.run(dir, &meld_commit_args(hash, &parent.parents, file))?;
    let melded = written.stdout.trim().to_owned();
    if !written.success() || melded.is_empty() {
        return Ok(written);
    }
    runner.run(dir, &meld_rebase_args(&melded, hash))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::testutil::{TestRepo, isolated_runner};

    /// A commit of one file by its own author, on its own day of 2020.
    fn commit_by(repo: &TestRepo, file: &str, author: &str, day: u8) {
        repo.write(file, &format!("{file}\n"));
        repo.git(&["add", file]);
        let author = format!("--author={author} <{author}@example.invalid>");
        let date = format!("--date=2020-01-0{day}T10:00:00+0300");
        let body = format!("Body of {file}.");
        repo.git(&["commit", "-q", &author, &date, "-m", file, "-m", &body]);
    }

    #[test]
    fn a_commit_is_melded_into_its_parent_with_the_given_message_and_the_parents_author() {
        let repo = TestRepo::new();
        commit_by(&repo, "a.txt", "Ada", 1);
        commit_by(&repo, "b.txt", "Bob", 2);
        commit_by(&repo, "c.txt", "Cy", 3);
        commit_by(&repo, "d.txt", "Dee", 4);
        // Work that is not committed: a changed file and a staged new one.
        repo.write("a.txt", "changed\n");
        repo.write("e.txt", "e\n");
        repo.git(&["add", "e.txt"]);
        let runner = isolated_runner();
        let file = repo.path().with_file_name("message.txt");
        let path = file.to_string_lossy().into_owned();
        let hash_of = |rev: &str| repo.git(&["rev-parse", rev]).trim().to_owned();
        let log = || repo.git(&["log", "--format=%an %ad %s", "--date=iso-strict"]);
        let files_of = |rev: &str| repo.git(&["show", "--format=", "--name-only", rev]);
        let read = |name: &str| std::fs::read_to_string(repo.path().join(name)).unwrap();

        // What is asked first: both whole messages; no upstream, not pushed.
        let facts = meld_facts(&runner, repo.path(), &hash_of("HEAD~1"), &hash_of("HEAD~2"));
        let facts = facts.unwrap();
        assert!(!facts.pushed);
        assert_eq!(facts.parent_message, "b.txt\n\nBody of b.txt.");
        assert_eq!(facts.message, "c.txt\n\nBody of c.txt.");
        assert_eq!(meld_facts(&runner, repo.path(), "0123abc", "0123abd"), None);

        // A commit in the middle goes into its parent, whose author and
        // date stay; the commit after it follows.
        std::fs::write(&file, "B and C\n\nBoth of them.\n").unwrap();
        let out = meld(&runner, repo.path(), &hash_of("HEAD~1"), &path).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(
            log(),
            "Dee 2020-01-04T10:00:00+03:00 d.txt\n\
             Bob 2020-01-02T10:00:00+03:00 B and C\n\
             Ada 2020-01-01T10:00:00+03:00 a.txt\n"
        );
        assert_eq!(files_of("HEAD~1"), "b.txt\nc.txt\n");
        assert_eq!(
            repo.git(&["log", "-1", "--format=%B", "HEAD~1"]),
            "B and C\n\nBoth of them.\n\n"
        );
        assert_eq!(
            repo.git(&["symbolic-ref", "--short", "HEAD"]).trim(),
            "main"
        );
        assert!(!repo.path().join(".git/rebase-merge").exists());

        // The newest commit: the branch moves to the melded commit.
        std::fs::write(&file, "B, C and D\n").unwrap();
        let out = meld(&runner, repo.path(), &hash_of("HEAD"), &path).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(
            log(),
            "Bob 2020-01-02T10:00:00+03:00 B, C and D\n\
             Ada 2020-01-01T10:00:00+03:00 a.txt\n"
        );
        assert_eq!(files_of("HEAD"), "b.txt\nc.txt\nd.txt\n");

        // Into the first commit of the repository, which has no parent.
        std::fs::write(&file, "Everything\n").unwrap();
        let out = meld(&runner, repo.path(), &hash_of("HEAD"), &path).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(log(), "Ada 2020-01-01T10:00:00+03:00 Everything\n");
        assert_eq!(repo.git(&["log", "-1", "--format=%P"]).trim(), "");
        assert_eq!(files_of("HEAD"), "a.txt\nb.txt\nc.txt\nd.txt\n");

        // The local changes came back each time.
        assert_eq!(read("a.txt"), "changed\n");
        assert_eq!(read("e.txt"), "e\n");
        assert_eq!(repo.git(&["status", "--porcelain"]), " M a.txt\nA  e.txt\n");

        // The first commit has no parent to go into, and what is no hash
        // is not handed to git.
        let head = hash_of("HEAD");
        let out = meld(&runner, repo.path(), &head, &path).unwrap();
        assert!(!out.success());
        assert!(out.stderr.contains("one parent"), "{out:?}");
        let out = meld(&runner, repo.path(), "HEAD; rm", &path).unwrap();
        assert!(out.stderr.contains("not a commit hash"), "{out:?}");
        assert_eq!(hash_of("HEAD"), head);
    }

    #[test]
    fn a_merge_is_neither_melded_nor_melded_into() {
        let repo = TestRepo::new();
        repo.commit("a.txt", "a\n");
        repo.git(&["checkout", "-q", "-b", "side"]);
        repo.commit("b.txt", "b\n");
        repo.git(&["checkout", "-q", "main"]);
        repo.commit("c.txt", "c\n");
        repo.git(&["merge", "-q", "--no-ff", "-m", "Merge side", "side"]);
        repo.commit("d.txt", "d\n");
        let runner = isolated_runner();
        let file = repo.path().with_file_name("message.txt");
        std::fs::write(&file, "Melded\n").unwrap();
        let path = file.to_string_lossy().into_owned();
        let hash_of = |rev: &str| repo.git(&["rev-parse", rev]).trim().to_owned();
        let head = hash_of("HEAD");

        let out = meld(&runner, repo.path(), &head, &path).unwrap();
        assert!(!out.success());
        assert!(out.stderr.contains("into a merge commit"), "{out:?}");
        let out = meld(&runner, repo.path(), &hash_of("HEAD~1"), &path).unwrap();
        assert!(!out.success());
        assert!(out.stderr.contains("one parent"), "{out:?}");
        assert_eq!(hash_of("HEAD"), head);
    }

    #[test]
    fn the_parent_of_a_meld_is_on_the_upstream_branch_once_it_was_pushed() {
        let remote = TestRepo::bare();
        let repo = TestRepo::clone_of(&remote);
        repo.commit("a.txt", "a\n");
        repo.git(&["push", "-q", "-u", "origin", "HEAD"]);
        repo.commit("b.txt", "b\n");
        repo.commit("c.txt", "c\n");
        let runner = isolated_runner();
        let hash_of = |rev: &str| repo.git(&["rev-parse", rev]).trim().to_owned();
        let pushed = |hash: &str, parent: &str| {
            meld_facts(&runner, repo.path(), &hash_of(hash), &hash_of(parent))
                .unwrap()
                .pushed
        };
        assert!(pushed("HEAD~1", "HEAD~2"));
        assert!(!pushed("HEAD", "HEAD~1"));
    }
}
