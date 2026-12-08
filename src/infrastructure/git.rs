//! Runs the system `git` without a terminal: no prompts, no pager, no editor.

use crate::domain::command::{shell_flag, shell_program};
use crate::domain::output::ProcessOutput;
use crate::domain::rewrite::KEEP_TODO;
use crate::domain::stopped::KEEP_MESSAGES;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// Editor stand-in: git runs it through `sh -c '<editor> "$@"'`, so it prints a
/// clear message and fails instead of waiting for an editor that never appears.
pub const EDITOR_STUB: &str = "printf '%s\\n' 'multigit: this command needs an editor, which is not available here (use -m or similar)' >&2; false";

/// Settings a repository's own config may not choose for the background fetch,
/// because each makes git run a program: hooks, the file system monitor, and
/// the `ext::` transport, whose remote URL is a command line.
const BACKGROUND_FETCH_CONFIG: &[&str] = &[
    "core.hooksPath=/dev/null",
    "core.fsmonitor=false",
    "protocol.ext.allow=never",
];

/// SSH option that makes ssh fail instead of asking for a password or passphrase.
const BATCH_MODE: &str = "-o BatchMode=yes";

/// Spawns `git` processes with the non-interactive environment.
#[derive(Debug, Clone)]
pub struct GitRunner {
    program: OsString,
    extra_env: Vec<(OsString, OsString)>,
}

impl Default for GitRunner {
    fn default() -> Self {
        Self {
            program: OsString::from("git"),
            extra_env: Vec::new(),
        }
    }
}

impl GitRunner {
    /// Add an environment variable to every spawned process (used by tests to
    /// isolate from the user's git config).
    /// Run this program instead of `git`.
    pub fn with_program(mut self, program: impl Into<OsString>) -> Self {
        self.program = program.into();
        self
    }

    pub fn with_env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.extra_env.push((key.into(), value.into()));
        self
    }

    fn env_value(&self, key: &str) -> Option<OsString> {
        self.extra_env
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var_os(key))
    }

    fn command(&self, dir: &Path) -> Command {
        self.command_for(&self.program, dir)
    }

    fn command_for(&self, program: &OsStr, dir: &Path) -> Command {
        let mut cmd = Command::new(program);
        cmd.current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("GIT_TERMINAL_PROMPT", "0")
            // An empty GIT_ASKPASS stops git from falling back to core.askPass/SSH_ASKPASS.
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env("GIT_PAGER", "cat")
            .env("PAGER", "cat")
            .env("GIT_EDITOR", EDITOR_STUB)
            .env("GIT_SEQUENCE_EDITOR", EDITOR_STUB);
        for (k, v) in &self.extra_env {
            cmd.env(k, v);
        }
        cmd
    }

    fn output(mut cmd: Command) -> io::Result<ProcessOutput> {
        let out = cmd.output()?;
        Ok(ProcessOutput {
            exit_code: out.status.code(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    /// Read-only query: `git --no-optional-locks <args>`, never touches the network.
    /// Queries run automatically and all the time, so the program a repository
    /// names in `core.fsmonitor` is not run for them.
    #[tracing::instrument(skip_all, fields(dir = %dir.display()))]
    pub fn query<S: AsRef<OsStr>>(&self, dir: &Path, args: &[S]) -> io::Result<ProcessOutput> {
        let mut cmd = self.command(dir);
        cmd.args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
            .args(args);
        Self::output(cmd)
    }

    /// A user command (button, CLI, background fetch), with SSH forced into batch mode.
    #[tracing::instrument(skip_all, fields(dir = %dir.display()))]
    pub fn run<S: AsRef<OsStr>>(&self, dir: &Path, args: &[S]) -> io::Result<ProcessOutput> {
        let mut cmd = self.command(dir);
        if let Some(ssh) = self.batch_ssh_command(dir) {
            cmd.env("GIT_SSH_COMMAND", ssh);
        }
        // The editor of the environment comes before the one a command
        // names, so the stand-in gives way to "keep the messages".
        if sets(args, KEEP_MESSAGES) {
            cmd.env_remove("GIT_EDITOR");
        }
        // The same for a rebase that takes its list of steps as it is.
        if sets(args, KEEP_TODO) {
            cmd.env_remove("GIT_SEQUENCE_EDITOR");
        }
        cmd.args(args);
        Self::output(cmd)
    }

    /// The background fetch: `git fetch --prune` of the upstream remote of
    /// the checked-out branch, without the programs a repository's config
    /// can make a fetch run (see [`BACKGROUND_FETCH_CONFIG`], and
    /// `remote.<name>.uploadpack`). It runs again and again without the user
    /// doing anything, so a prepared repository folder must not get its
    /// commands executed through it. A fetch the user starts goes through
    /// [`Self::run`] and keeps hooks and the rest.
    ///
    /// A detached HEAD, a branch without upstream, an upstream on the
    /// repository itself and a remote that `fetch --all` skips fetch nothing
    /// and succeed. `--upload-pack` overrides the configured program; an SSH
    /// remote keeps its `uploadpack`: there it names a program on the
    /// server, which may need it to find git.
    #[tracing::instrument(skip_all, fields(dir = %dir.display()))]
    pub fn background_fetch(&self, dir: &Path) -> io::Result<ProcessOutput> {
        let nothing = ProcessOutput {
            exit_code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
        };
        let Some(remote) = self.upstream_remote(dir)? else {
            return Ok(nothing);
        };
        if !self.remotes_to_fetch(dir)?.contains(&remote) {
            return Ok(nothing);
        }
        let mut cmd = self.command(dir);
        if let Some(ssh) = self.batch_ssh_command(dir) {
            cmd.env("GIT_SSH_COMMAND", ssh);
        }
        for setting in BACKGROUND_FETCH_CONFIG {
            cmd.args(["-c", setting]);
        }
        cmd.args(["fetch", "--prune"]);
        if !self.is_ssh_remote(dir, &remote) {
            cmd.arg("--upload-pack=git-upload-pack");
        }
        cmd.arg("--").arg(&remote);
        Self::output(cmd)
    }

    /// The remote the checked-out branch pulls from; `None` on a detached
    /// HEAD, without upstream, or with one on the repository itself (`.`).
    fn upstream_remote(&self, dir: &Path) -> io::Result<Option<String>> {
        let out = self.query(
            dir,
            &[
                "for-each-ref",
                "--format=%(HEAD)%(upstream:remotename)",
                "refs/heads",
            ],
        )?;
        Ok(out
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix('*'))
            .filter(|remote| !remote.is_empty() && *remote != ".")
            .map(str::to_owned))
    }

    /// Whether `remote` is reached over SSH, judged by the URL git really uses
    /// (after `url.<base>.insteadOf`, which the repository's config also
    /// controls). Unknown counts as not SSH, so the override stays on.
    fn is_ssh_remote(&self, dir: &Path, remote: &str) -> bool {
        self.query(dir, &["remote", "get-url", "--", remote])
            .ok()
            .filter(ProcessOutput::success)
            .is_some_and(|out| is_ssh_url(out.stdout.trim()))
    }

    /// The remotes `fetch --all` covers: all but those with `skipFetchAll` (or
    /// its older name `skipDefaultUpdate`) set.
    fn remotes_to_fetch(&self, dir: &Path) -> io::Result<Vec<String>> {
        let skipped = self.query(
            dir,
            &[
                "config",
                "--type=bool",
                "--get-regexp",
                r"^remote\..*\.(skipfetchall|skipdefaultupdate)$",
            ],
        )?;
        let skipped: Vec<&str> = skipped
            .stdout
            .lines()
            .filter_map(|line| line.strip_suffix(" true"))
            .filter_map(|key| key.strip_prefix("remote."))
            .filter_map(|key| {
                key.strip_suffix(".skipfetchall")
                    .or_else(|| key.strip_suffix(".skipdefaultupdate"))
            })
            .collect();
        let remotes = self.query(dir, &["remote"])?;
        Ok(remotes
            .stdout
            .lines()
            .filter(|r| !r.is_empty() && !skipped.contains(r))
            .map(str::to_owned)
            .collect())
    }

    /// The shell `!` lines run in: `$SHELL`, or `sh` (PowerShell on Windows)
    /// when it is unset or empty.
    pub fn shell(&self) -> OsString {
        shell_program(self.env_value("SHELL"))
    }

    /// A `!` line: `<shell> -c <line>` (`-Command` for PowerShell) in `dir`, with the same non-interactive
    /// environment as git commands, so git inside the line never prompts either.
    #[tracing::instrument(skip_all, fields(dir = %dir.display()))]
    pub fn run_shell(&self, dir: &Path, line: &str) -> io::Result<ProcessOutput> {
        let shell = self.shell();
        let mut cmd = self.command_for(&shell, dir);
        if let Some(ssh) = self.batch_ssh_command(dir) {
            cmd.env("GIT_SSH_COMMAND", ssh);
        }
        cmd.arg(shell_flag(&shell)).arg(line);
        Self::output(cmd)
    }

    /// The ssh command git would use, with BatchMode appended. Keeps an existing
    /// `GIT_SSH_COMMAND` or `core.sshCommand`; returns `None` when `GIT_SSH` is set,
    /// since overriding it would change which program git runs.
    fn batch_ssh_command(&self, dir: &Path) -> Option<OsString> {
        if let Some(existing) = self.env_value("GIT_SSH_COMMAND") {
            return Some(append_batch_mode(&existing));
        }
        if self.env_value("GIT_SSH").is_some() {
            return None;
        }
        let configured = self
            .query(dir, &["config", "--get", "core.sshCommand"])
            .ok()
            .filter(ProcessOutput::success)
            .map(|o| o.stdout.trim().to_owned())
            .filter(|s| !s.is_empty());
        Some(append_batch_mode(OsStr::new(
            configured.as_deref().unwrap_or("ssh"),
        )))
    }
}

/// Whether git reaches `url` over SSH: an `ssh://` URL (also `git+ssh://` and
/// `ssh+git://`), or the scp-like `[user@]host:path`, which has a colon before
/// the first slash. Everything else is a local path or another transport.
fn is_ssh_url(url: &str) -> bool {
    if let Some((scheme, _)) = url.split_once("://") {
        return matches!(scheme, "ssh" | "git+ssh" | "ssh+git");
    }
    if url.contains("::") {
        // `<helper>::<address>`, such as `ext::`.
        return false;
    }
    url.split_once(':')
        .is_some_and(|(host, _)| !host.is_empty() && !host.contains('/'))
}

/// Whether the command asks with `-c <setting>` for an editor that leaves
/// things as they are: `core.editor=true` for the messages,
/// `sequence.editor=true` for the steps of a rebase. Any other editor a
/// command names stays the stand-in: there is no terminal for it.
fn sets<S: AsRef<OsStr>>(args: &[S], setting: &str) -> bool {
    args.windows(2).any(|pair| {
        matches!(pair, [option, value]
            if option.as_ref() == OsStr::new("-c") && value.as_ref() == OsStr::new(setting))
    })
}

fn append_batch_mode(ssh: &OsStr) -> OsString {
    let mut cmd = ssh.to_owned();
    cmd.push(" ");
    cmd.push(BATCH_MODE);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::application::engine::FETCH_ARGS;
    use crate::infrastructure::testutil::{TestRepo, isolated_runner};

    #[test]
    fn query_runs_git_in_dir() {
        let repo = TestRepo::new();
        let out = isolated_runner()
            .query(repo.path(), &["rev-parse", "--is-inside-work-tree"])
            .unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(out.stdout.trim(), "true");
    }

    #[test]
    fn editor_commands_fail_with_message() {
        let repo = TestRepo::new();
        repo.write("a.txt", "a");
        repo.git(&["add", "a.txt"]);
        let out = isolated_runner().run(repo.path(), &["commit"]).unwrap();
        assert!(!out.success());
        assert!(
            out.stderr
                .contains("multigit: this command needs an editor"),
            "{out:?}"
        );
    }

    #[test]
    fn a_stopped_rebase_continues_with_its_message_and_any_other_editor_stays_away() {
        let repo = TestRepo::new();
        repo.commit("a.txt", "base\n");
        repo.git(&["switch", "-q", "-c", "other"]);
        repo.commit("a.txt", "other\n");
        repo.git(&["switch", "-q", "main"]);
        repo.commit("a.txt", "main\n");
        repo.git(&["switch", "-q", "other"]);
        let runner = isolated_runner();
        let rebase = runner.run(repo.path(), &["rebase", "main"]).unwrap();
        assert!(!rebase.success(), "{rebase:?}");
        repo.write("a.txt", "both\n");
        repo.git(&["add", "a.txt"]);
        // Without the setting the commit of the solved conflict wants an editor.
        let out = runner.run(repo.path(), &["rebase", "--continue"]).unwrap();
        assert!(!out.success(), "{out:?}");
        let named = ["-c", "core.editor=touch", "rebase", "--continue"];
        let out = runner.run(repo.path(), &named).unwrap();
        assert!(!out.success(), "{out:?}");
        let keep = ["-c", KEEP_MESSAGES, "rebase", "--continue"];
        let out = runner.run(repo.path(), &keep).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(repo.git(&["log", "-1", "--format=%s"]).trim(), "a.txt");
        assert_eq!(repo.git(&["log", "-2", "--format=%s"]).lines().count(), 2);
        assert!(!repo.path().join(".git/rebase-merge").exists());
    }

    #[test]
    fn commits_are_reworded_and_dropped_without_an_editor_and_local_changes_stay() {
        use crate::domain::rewrite::{drop_args, reword_note, reword_steps};
        let repo = TestRepo::new();
        repo.commit("a.txt", "a\n");
        repo.commit("b.txt", "b\n");
        repo.commit("c.txt", "c\n");
        // Work that is not committed: a changed file and a staged new one.
        repo.write("a.txt", "changed\n");
        repo.write("d.txt", "d\n");
        repo.git(&["add", "d.txt"]);
        let runner = isolated_runner();
        let file = repo.path().with_file_name("message.txt");
        let path = file.to_string_lossy().into_owned();
        let hash_of = |rev: &str| repo.git(&["rev-parse", rev]).trim().to_owned();
        let subjects = || repo.git(&["log", "--format=%s"]);
        let files_of = |rev: &str| repo.git(&["show", "--format=", "--name-only", rev]);
        let run_all = |steps: Vec<Vec<String>>| {
            for step in steps {
                let out = runner.run(repo.path(), &step).unwrap();
                assert!(out.success(), "{step:?}: {out:?}");
            }
        };

        // A rebase that asks for its steps finds no editor, and ends.
        let asks = ["rebase", "-i", "--autostash", "HEAD~1"];
        let out = runner.run(repo.path(), &asks).unwrap();
        assert!(!out.success(), "{out:?}");
        assert!(!repo.path().join(".git/rebase-merge").exists());

        // An older commit gets its new message; what is staged is not in it.
        let older = hash_of("HEAD~1");
        std::fs::write(&file, reword_note(&older, "B reworded\n\nWith a body.")).unwrap();
        run_all(reword_steps(&older, &path, false, false));
        assert_eq!(subjects(), "c.txt\nB reworded\na.txt\n");
        let body = repo.git(&["log", "-1", "--format=%b", "HEAD~1"]);
        assert_eq!(body.trim(), "With a body.");
        assert_eq!(files_of("HEAD~1").trim(), "b.txt");
        assert!(!repo.path().join(".git/rebase-merge").exists());

        // The first commit of the repository too.
        let root = hash_of("HEAD~2");
        std::fs::write(&file, reword_note(&root, "A reworded")).unwrap();
        run_all(reword_steps(&root, &path, false, true));
        assert_eq!(subjects(), "c.txt\nB reworded\nA reworded\n");

        // The newest is amended, without what is staged.
        std::fs::write(&file, "C reworded").unwrap();
        run_all(reword_steps(&hash_of("HEAD"), &path, true, false));
        assert_eq!(subjects(), "C reworded\nB reworded\nA reworded\n");
        assert_eq!(files_of("HEAD").trim(), "c.txt");

        // A dropped commit is gone, and what followed it stays.
        run_all(vec![drop_args(&hash_of("HEAD~1"))]);
        assert_eq!(subjects(), "C reworded\nA reworded\n");
        assert!(!repo.path().join("b.txt").exists());

        // The local changes came back each time.
        let read = |name: &str| std::fs::read_to_string(repo.path().join(name)).unwrap();
        assert_eq!(read("a.txt"), "changed\n");
        assert_eq!(read("d.txt"), "d\n");
        assert_eq!(read("c.txt"), "c\n");
    }

    #[test]
    fn what_is_staged_goes_into_the_picked_commit_and_the_unstaged_stays() {
        use crate::domain::rewrite::amend_staged_steps;
        let repo = TestRepo::new();
        repo.commit("a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n");
        repo.commit("b.txt", "b\n");
        repo.commit("c.txt", "c\n");
        let runner = isolated_runner();
        let hash_of = |rev: &str| repo.git(&["rev-parse", rev]).trim().to_owned();
        let subjects = || repo.git(&["log", "--format=%s"]);
        let files_of = |rev: &str| repo.git(&["show", "--format=", "--name-only", rev]);
        let status = || repo.git(&["status", "--porcelain"]);
        let read = |name: &str| std::fs::read_to_string(repo.path().join(name)).unwrap();
        let run_all = |steps: Vec<Vec<String>>| {
            for step in steps {
                let out = runner.run(repo.path(), &step).unwrap();
                assert!(out.success(), "{step:?}: {out:?}");
            }
        };

        // Staged: the first line of a.txt and a new file. Not staged: the
        // last line of the same file, another file, and one git does not
        // know.
        repo.write("a.txt", "one\n2\n3\n4\n5\n6\n7\n8\n9\n");
        repo.write("s.txt", "s\n");
        repo.git(&["add", "a.txt", "s.txt"]);
        repo.write("a.txt", "one\n2\n3\n4\n5\n6\n7\n8\nnine\n");
        repo.write("c.txt", "c\nmore\n");
        repo.write("u.txt", "u\n");
        let left = " M a.txt\n M c.txt\n?? u.txt\n";

        // An older commit takes what is staged and keeps its message; the
        // commit that carried it is gone, and what was not staged is as
        // it was, in the same file too.
        run_all(amend_staged_steps(&hash_of("HEAD~1"), false, false));
        assert_eq!(subjects(), "c.txt\nb.txt\na.txt\n");
        assert_eq!(files_of("HEAD~1"), "a.txt\nb.txt\ns.txt\n");
        assert_eq!(
            repo.git(&["show", "HEAD~1:a.txt"]),
            "one\n2\n3\n4\n5\n6\n7\n8\n9\n"
        );
        assert_eq!(status(), left);
        assert_eq!(read("a.txt"), "one\n2\n3\n4\n5\n6\n7\n8\nnine\n");
        assert_eq!(read("c.txt"), "c\nmore\n");
        assert!(!repo.path().join(".git/rebase-merge").exists());
        assert_eq!(repo.git(&["stash", "list"]), "");

        // The first commit of the repository too.
        repo.write("r.txt", "r\n");
        repo.git(&["add", "r.txt"]);
        run_all(amend_staged_steps(&hash_of("HEAD~2"), false, true));
        assert_eq!(subjects(), "c.txt\nb.txt\na.txt\n");
        assert_eq!(files_of("HEAD~2"), "a.txt\nr.txt\n");
        assert_eq!(status(), left);

        // The newest is amended, and keeps its message.
        repo.write("n.txt", "n\n");
        repo.git(&["add", "n.txt"]);
        run_all(amend_staged_steps(&hash_of("HEAD"), true, false));
        assert_eq!(subjects(), "c.txt\nb.txt\na.txt\n");
        assert_eq!(files_of("HEAD"), "c.txt\nn.txt\n");
        assert_eq!(status(), left);
        assert_eq!(read("a.txt"), "one\n2\n3\n4\n5\n6\n7\n8\nnine\n");
    }

    #[test]
    fn what_is_staged_goes_into_the_picked_commit_not_one_with_the_same_subject() {
        use crate::domain::rewrite::amend_staged_steps;
        // A side branch that is merged later has a commit with the subject
        // of the picked one.
        let repo = TestRepo::new();
        repo.commit("a.txt", "a\n");
        repo.git(&["checkout", "-q", "-b", "side"]);
        repo.write("x.txt", "x\n");
        repo.git(&["add", "x.txt"]);
        repo.git(&["commit", "-q", "-m", "b.txt"]);
        repo.git(&["checkout", "-q", "main"]);
        repo.commit("b.txt", "b\n");
        let picked = repo.git(&["rev-parse", "HEAD"]).trim().to_owned();
        repo.git(&["merge", "-q", "--no-ff", "-m", "Merge side", "side"]);
        repo.commit("c.txt", "c\n");
        repo.write("s.txt", "s\n");
        repo.git(&["add", "s.txt"]);
        let runner = isolated_runner();
        for step in amend_staged_steps(&picked, false, false) {
            let out = runner.run(repo.path(), &step).unwrap();
            assert!(out.success(), "{step:?}: {out:?}");
        }
        let files_of = |rev: &str| repo.git(&["show", "--format=", "--name-only", rev]);
        assert_eq!(
            repo.git(&["log", "--first-parent", "--format=%s"]),
            "c.txt\nMerge side\nb.txt\na.txt\n"
        );
        assert_eq!(files_of("HEAD~2"), "b.txt\ns.txt\n");
        assert_eq!(files_of("HEAD~1^2"), "x.txt\n");
    }

    /// A repository for taking things out of commits: the first commit
    /// writes a.txt and r.txt, the second changes a.txt and adds n.txt and
    /// gone.txt, the third deletes gone.txt, the newest adds c.txt and
    /// e.txt. A staged new file, a staged change and an unstaged one in
    /// other files lie around.
    fn take_out_repo() -> TestRepo {
        let repo = TestRepo::new();
        repo.write("r.txt", "r\n");
        repo.git(&["add", "r.txt"]);
        repo.commit("a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n");
        repo.write("a.txt", "1\nTWO\n3\n4\n5\n6\n7\n8\n9\nten\n");
        repo.write("n.txt", "n1\nn2\n");
        repo.write("gone.txt", "g1\ng2\ng3\n");
        repo.git(&["add", "a.txt", "n.txt", "gone.txt"]);
        repo.git(&["commit", "-q", "-m", "second"]);
        repo.git(&["rm", "-q", "gone.txt"]);
        repo.git(&["commit", "-q", "-m", "third"]);
        repo.write("e.txt", "e\n");
        repo.git(&["add", "e.txt"]);
        repo.commit("c.txt", "c\n");
        repo.write("s.txt", "s\n");
        repo.write("e.txt", "e\nstaged\n");
        repo.git(&["add", "s.txt", "e.txt"]);
        repo.write("c.txt", "c\nmore\n");
        repo
    }

    #[test]
    fn files_and_lines_are_taken_out_of_a_commit_and_stay_in_the_working_tree() {
        use crate::domain::patch::{changed_lines, lines_patch};
        use crate::domain::rewrite::{take_out_diff_args, take_out_steps};
        let repo = take_out_repo();
        let runner = isolated_runner();
        let file = repo.path().with_file_name("take-out.patch");
        let patch = file.to_string_lossy().into_owned();
        let hash_of = |rev: &str| repo.git(&["rev-parse", rev]).trim().to_owned();
        let subjects = || repo.git(&["log", "--format=%s"]);
        let files_of = |rev: &str| {
            repo.git(&[
                "-c",
                "log.showRoot=true",
                "show",
                "--format=",
                "--name-only",
                rev,
            ])
        };
        let status = || repo.git(&["status", "--porcelain"]);
        let read = |name: &str| std::fs::read_to_string(repo.path().join(name)).unwrap();
        let run_all = |steps: Vec<Vec<String>>| {
            for step in steps {
                let out = runner.run(repo.path(), &step).unwrap();
                assert!(out.success(), "{step:?}: {out:?}");
            }
        };
        let diff_of = |hash: &str, path: &str| {
            repo.git(&[
                "-c",
                "log.showRoot=true",
                "show",
                "--format=",
                "--patch",
                "--no-renames",
                hash,
                "--",
                path,
            ])
        };

        // The query must not leave the first commit's files out.
        repo.git(&["config", "log.showRoot", "false"]);

        // A whole file the older commit added: out of it, and back as a
        // staged new file; the other files keep their changes, the staged
        // new one staged, the staged change unstaged, as the rebase's put
        // aside brings them back.
        let second = hash_of("HEAD~2");
        let mut steps = vec![take_out_diff_args(&second, &patch, &["n.txt"])];
        steps.extend(take_out_steps(&second, &patch, &["n.txt"], false, false));
        run_all(steps);
        assert_eq!(subjects(), "c.txt\nthird\nsecond\na.txt\n");
        assert_eq!(files_of("HEAD~2"), "a.txt\ngone.txt\n");
        assert_eq!(read("n.txt"), "n1\nn2\n");
        assert_eq!(status(), " M c.txt\n M e.txt\nA  n.txt\nA  s.txt\n");
        assert_eq!(read("e.txt"), "e\nstaged\n");
        assert_eq!(files_of("HEAD"), "c.txt\ne.txt\n");
        assert_eq!(repo.git(&["stash", "list"]), "");
        assert!(!repo.path().join(".git/rebase-merge").exists());
        repo.git(&["rm", "-q", "-f", "n.txt"]);

        // One added line of a.txt, picked in the diff: the commit keeps
        // the other changes, the line comes back unstaged.
        let second = hash_of("HEAD~2");
        let diff = diff_of(&second, "a.txt");
        let changed = changed_lines(&diff);
        let ten = changed
            .iter()
            .copied()
            .find(|&at| diff.lines().nth(at) == Some("+ten"))
            .unwrap();
        let text = lines_patch("a.txt", &diff, &[ten].into()).unwrap();
        std::fs::write(&file, text).unwrap();
        run_all(take_out_steps(&second, &patch, &["a.txt"], false, false));
        assert_eq!(
            repo.git(&["show", "HEAD~2:a.txt"]),
            "1\nTWO\n3\n4\n5\n6\n7\n8\n9\n"
        );
        assert_eq!(read("a.txt"), "1\nTWO\n3\n4\n5\n6\n7\n8\n9\nten\n");
        assert_eq!(status(), " M a.txt\n M c.txt\n M e.txt\nA  s.txt\n");
        repo.git(&["checkout", "--", "a.txt"]);

        // Some lines of the file the third commit deleted: they stay in
        // the commit's tree before it, the third deletes what is left.
        let third = hash_of("HEAD~1");
        let diff = diff_of(&third, "gone.txt");
        let g2 = diff.lines().position(|l| l == "-g2").unwrap();
        let text = lines_patch("gone.txt", &diff, &[g2].into()).unwrap();
        std::fs::write(&file, text).unwrap();
        run_all(take_out_steps(&third, &patch, &["gone.txt"], false, false));
        assert_eq!(repo.git(&["show", "HEAD~1:gone.txt"]), "g2\n");
        assert_eq!(repo.git(&["show", "HEAD~2:gone.txt"]), "g1\ng2\ng3\n");
        assert!(!repo.path().join("gone.txt").exists());
        assert_eq!(status(), " M c.txt\n M e.txt\n D gone.txt\nA  s.txt\n");
        repo.git(&["checkout", "--", "gone.txt"]);

        // The first commit of the repository: a line out of it.
        let root = hash_of("HEAD~3");
        let diff = diff_of(&root, "a.txt");
        let nine = diff.lines().position(|l| l == "+9").unwrap();
        let text = lines_patch("a.txt", &diff, &[nine].into()).unwrap();
        std::fs::write(&file, text).unwrap();
        run_all(take_out_steps(&root, &patch, &["a.txt"], false, true));
        assert_eq!(
            repo.git(&["show", "HEAD~3:a.txt"]),
            "1\n2\n3\n4\n5\n6\n7\n8\n"
        );
        assert_eq!(read("a.txt"), "1\nTWO\n3\n4\n5\n6\n7\n8\n9\n");
        assert_eq!(subjects(), "c.txt\nthird\nsecond\na.txt\n");
        repo.git(&["checkout", "--", "a.txt"]);

        // A whole file out of the first commit.
        let root = hash_of("HEAD~3");
        let mut steps = vec![take_out_diff_args(&root, &patch, &["r.txt"])];
        steps.extend(take_out_steps(&root, &patch, &["r.txt"], false, true));
        run_all(steps);
        assert_eq!(files_of("HEAD~3"), "a.txt\n");
        assert_eq!(read("r.txt"), "r\n");
        assert_eq!(status(), " M c.txt\n M e.txt\nA  r.txt\nA  s.txt\n");
        repo.git(&["rm", "-q", "-f", "r.txt"]);

        // The newest commit is amended, and keeps its message.
        let newest = hash_of("HEAD");
        let mut steps = vec![take_out_diff_args(&newest, &patch, &["c.txt"])];
        steps.extend(take_out_steps(&newest, &patch, &["c.txt"], true, false));
        // c.txt has a change that is not committed: that is refused first.
        let out = runner.run(repo.path(), &steps[0]).unwrap();
        assert!(out.success(), "{out:?}");
        let out = runner.run(repo.path(), &steps[1]).unwrap();
        assert!(!out.success(), "{out:?}");
        repo.git(&["checkout", "--", "c.txt"]);
        // What is staged in other files stays staged.
        repo.git(&["add", "e.txt"]);
        run_all(steps);
        assert_eq!(subjects(), "c.txt\nthird\nsecond\na.txt\n");
        assert_eq!(files_of("HEAD"), "e.txt\n");
        assert_eq!(status(), "M  e.txt\nA  s.txt\n?? c.txt\n");
        assert_eq!(read("c.txt"), "c\n");
    }

    #[test]
    fn a_line_that_was_changed_since_is_not_taken_out_and_nothing_changes() {
        use crate::domain::patch::lines_patch;
        use crate::domain::rewrite::take_out_steps;
        let repo = take_out_repo();
        repo.git(&["reset", "-q"]);
        std::fs::remove_file(repo.path().join("s.txt")).unwrap();
        repo.git(&["checkout", "--", "c.txt", "e.txt"]);
        // The newest commit changes the line the second added.
        repo.commit("a.txt", "1\nTWO\n3\n4\n5\n6\n7\n8\n9\nTEN\n");
        let second = repo.git(&["rev-parse", "HEAD~3"]).trim().to_owned();
        let head = repo.git(&["rev-parse", "HEAD"]);
        let diff = repo.git(&["show", "--format=", "--patch", &second, "--", "a.txt"]);
        let ten = diff.lines().position(|l| l == "+ten").unwrap();
        let file = repo.path().with_file_name("take-out.patch");
        std::fs::write(&file, lines_patch("a.txt", &diff, &[ten].into()).unwrap()).unwrap();
        let steps = take_out_steps(&second, &file.to_string_lossy(), &["a.txt"], false, false);
        let out = isolated_runner().run(repo.path(), &steps[0]).unwrap();
        assert!(!out.success(), "{out:?}");
        assert_eq!(repo.git(&["rev-parse", "HEAD"]), head);
        assert_eq!(repo.git(&["status", "--porcelain"]), "");
    }

    #[test]
    fn ssh_command_gets_batch_mode() {
        let repo = TestRepo::new();
        let runner = isolated_runner();
        let plain = runner.batch_ssh_command(repo.path());
        assert_eq!(plain, Some(OsString::from("ssh -o BatchMode=yes")));

        repo.git(&["config", "core.sshCommand", "ssh -i /k"]);
        let configured = runner.batch_ssh_command(repo.path());
        assert_eq!(
            configured,
            Some(OsString::from("ssh -i /k -o BatchMode=yes"))
        );

        let env = runner.clone().with_env("GIT_SSH_COMMAND", "myssh");
        assert_eq!(
            env.batch_ssh_command(repo.path()),
            Some(OsString::from("myssh -o BatchMode=yes"))
        );
    }

    #[test]
    fn ssh_command_reaches_git() {
        let repo = TestRepo::new();
        // A shell alias prints the GIT_SSH_COMMAND that git passes to its children.
        let out = isolated_runner()
            .run(
                repo.path(),
                &[
                    "-c",
                    "alias.showssh=!printf %s \"$GIT_SSH_COMMAND\"",
                    "showssh",
                ],
            )
            .unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(out.stdout, "ssh -o BatchMode=yes");
    }

    #[cfg(unix)]
    #[test]
    fn shell_line_runs_in_repo_without_prompts() {
        let repo = TestRepo::new();
        let runner = isolated_runner().with_env("SHELL", "/bin/sh");
        let out = runner
            .run_shell(
                repo.path(),
                "printf '%s|%s' \"$(pwd -P)\" \"$GIT_TERMINAL_PROMPT\"; echo oops >&2; exit 3",
            )
            .unwrap();
        let dir = repo.path().canonicalize().unwrap();
        assert_eq!(out.stdout, format!("{}|0", dir.display()));
        assert_eq!(out.stderr, "oops\n");
        assert_eq!(out.exit_code, Some(3));
    }

    #[test]
    fn shell_is_login_shell_or_sh() {
        let runner = isolated_runner();
        assert_eq!(
            runner.clone().with_env("SHELL", "/usr/bin/fish").shell(),
            OsString::from("/usr/bin/fish")
        );
        if cfg!(unix) {
            assert_eq!(runner.with_env("SHELL", "").shell(), OsString::from("sh"));
        }
    }

    #[test]
    fn missing_shell_is_io_error() {
        let repo = TestRepo::new();
        let runner = isolated_runner().with_env("SHELL", "/does/not/exist/sh");
        assert!(runner.run_shell(repo.path(), "true").is_err());
    }

    /// An executable script at `path` that creates `marker` when it runs, then
    /// runs `then` (shell code).
    #[cfg(unix)]
    fn marker_script(path: &Path, marker: &Path, then: &str) {
        use std::os::unix::fs::PermissionsExt;
        let script = format!("#!/bin/sh\n: > '{}'\n{then}\n", marker.display());
        std::fs::write(path, script).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn queries_do_not_run_the_repository_fsmonitor() {
        let repo = TestRepo::new();
        repo.commit("a.txt", "a");
        let marker = repo.path().join(".git/fsmonitor-ran");
        let script = repo.path().join(".git/fsmonitor.sh");
        marker_script(&script, &marker, "exit 1");
        repo.git(&["config", "core.fsmonitor", &script.to_string_lossy()]);
        let runner = isolated_runner();

        // The same status as a user command runs it: the setting is live.
        runner.run(repo.path(), &["status"]).unwrap();
        assert!(marker.exists(), "fsmonitor did not run for a user command");
        std::fs::remove_file(&marker).unwrap();

        let out = runner
            .query(repo.path(), &["status", "--porcelain=v2", "--branch"])
            .unwrap();
        assert!(out.success(), "{out:?}");
        assert!(!marker.exists(), "fsmonitor ran for an automatic query");
    }

    /// A bare remote with one pushed commit, the clone that pushes to it and a
    /// second clone that is behind after `advance`.
    #[cfg(unix)]
    fn remote_pusher_and_clone() -> (TestRepo, TestRepo, TestRepo) {
        let remote = TestRepo::bare();
        let pusher = TestRepo::clone_of(&remote);
        pusher.commit("one.txt", "1");
        pusher.git(&["push", "-q", "-u", "origin", "main"]);
        let clone = TestRepo::clone_of(&remote);
        (remote, pusher, clone)
    }

    /// Push a new commit, so the next fetch of the other clone updates a ref.
    #[cfg(unix)]
    fn advance(pusher: &TestRepo, file: &str) -> String {
        pusher.commit(file, file);
        pusher.git(&["push", "-q"]);
        pusher.git(&["rev-parse", "HEAD"]).trim().to_owned()
    }

    #[cfg(unix)]
    fn fetch_as_user(repo: &TestRepo) -> ProcessOutput {
        isolated_runner().run(repo.path(), FETCH_ARGS).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn background_fetch_runs_no_hooks_but_a_user_fetch_does() {
        let (_remote, pusher, clone) = remote_pusher_and_clone();
        let marker = clone.path().join(".git/hook-ran");
        marker_script(
            &clone.path().join(".git/hooks/reference-transaction"),
            &marker,
            "exit 0",
        );

        let head = advance(&pusher, "two.txt");
        let out = isolated_runner().background_fetch(clone.path()).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(clone.git(&["rev-parse", "origin/main"]).trim(), head);
        assert!(!marker.exists(), "a hook ran for the background fetch");

        advance(&pusher, "three.txt");
        assert!(fetch_as_user(&clone).success());
        assert!(marker.exists(), "hooks must still run for a user fetch");
    }

    #[cfg(unix)]
    #[test]
    fn background_fetch_takes_only_the_upstream_remote() {
        let (remote, pusher, clone) = remote_pusher_and_clone();
        let url = remote.path().to_string_lossy().into_owned();
        clone.git(&["remote", "add", "second", &url]);
        let head = advance(&pusher, "two.txt");

        let out = isolated_runner().background_fetch(clone.path()).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(clone.git(&["rev-parse", "origin/main"]).trim(), head);
        let refs = clone.git(&["for-each-ref", "refs/remotes/second"]);
        assert_eq!(refs, "", "a remote that is no upstream was fetched");

        // An upstream remote that `fetch --all` skips stays skipped.
        clone.git(&["config", "remote.origin.skipFetchAll", "yes"]);
        advance(&pusher, "three.txt");
        assert!(
            isolated_runner()
                .background_fetch(clone.path())
                .unwrap()
                .success()
        );
        assert_eq!(clone.git(&["rev-parse", "origin/main"]).trim(), head);
    }

    #[cfg(unix)]
    #[test]
    fn background_fetch_without_upstream_succeeds_and_a_failure_is_reported() {
        let repo = TestRepo::new();
        repo.commit("a.txt", "a");
        let runner = isolated_runner();
        assert!(runner.background_fetch(repo.path()).unwrap().success());

        repo.git(&["remote", "add", "gone", "/does/not/exist.git"]);
        assert!(
            runner.background_fetch(repo.path()).unwrap().success(),
            "a remote that is no upstream is not fetched"
        );
        repo.git(&["config", "branch.main.remote", "gone"]);
        repo.git(&["config", "branch.main.merge", "refs/heads/main"]);
        let out = runner.background_fetch(repo.path()).unwrap();
        assert!(!out.success());
        assert!(!out.stderr.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn background_fetch_skips_a_detached_head_and_a_local_upstream() {
        let (_remote, pusher, clone) = remote_pusher_and_clone();
        let before = clone.git(&["rev-parse", "origin/main"]);
        advance(&pusher, "two.txt");

        clone.git(&["checkout", "-q", "--detach"]);
        let out = isolated_runner().background_fetch(clone.path()).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(clone.git(&["rev-parse", "origin/main"]), before);

        clone.git(&["checkout", "-q", "-b", "topic", "--track", "main"]);
        let out = isolated_runner().background_fetch(clone.path()).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(clone.git(&["rev-parse", "origin/main"]), before);
    }

    #[cfg(unix)]
    #[test]
    fn background_fetch_does_not_run_an_ext_remote() {
        let (_remote, _pusher, clone) = remote_pusher_and_clone();
        let marker = clone.path().join(".git/ext-ran");
        let script = clone.path().join(".git/ext.sh");
        marker_script(&script, &marker, "exit 1");
        clone.git(&[
            "remote",
            "add",
            "evil",
            &format!("ext::{}", script.display()),
        ]);
        clone.git(&["config", "protocol.ext.allow", "always"]);
        // The branch pulls from it, so the background fetch takes it.
        clone.git(&["config", "branch.main.remote", "evil"]);

        // The repository's own config allows it: a user fetch runs the command.
        fetch_as_user(&clone);
        assert!(
            marker.exists(),
            "the ext remote did not run for a user fetch"
        );
        std::fs::remove_file(&marker).unwrap();

        isolated_runner().background_fetch(clone.path()).unwrap();
        assert!(
            !marker.exists(),
            "the ext remote ran for the background fetch"
        );
    }

    #[cfg(unix)]
    #[test]
    fn background_fetch_ignores_a_configured_uploadpack() {
        let (remote, pusher, clone) = remote_pusher_and_clone();
        let marker = clone.path().join(".git/uploadpack-ran");
        let script = clone.path().join(".git/uploadpack.sh");
        marker_script(&script, &marker, "exec git-upload-pack \"$@\"");
        // Two remotes: `fetch --all` then fetches each in a child process.
        clone.git(&["remote", "add", "second", &remote.path().to_string_lossy()]);
        for name in ["origin", "second"] {
            let key = format!("remote.{name}.uploadpack");
            clone.git(&["config", &key, &script.to_string_lossy()]);
        }

        advance(&pusher, "two.txt");
        assert!(fetch_as_user(&clone).success());
        assert!(marker.exists(), "uploadpack did not run for a user fetch");
        std::fs::remove_file(&marker).unwrap();

        let head = advance(&pusher, "three.txt");
        let out = isolated_runner().background_fetch(clone.path()).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(clone.git(&["rev-parse", "origin/main"]).trim(), head);
        assert!(!marker.exists(), "uploadpack ran for the background fetch");
    }

    #[test]
    fn ssh_urls_are_told_from_local_and_other_transports() {
        for url in [
            "ssh://git@host/repo.git",
            "git+ssh://host/repo",
            "git@github.com:paxel/multigit.git",
            "host:repo.git",
        ] {
            assert!(is_ssh_url(url), "{url}");
        }
        for url in [
            "/srv/git/repo.git",
            "./relative:odd",
            "../up/repo",
            "file:///srv/repo.git",
            "https://github.com/paxel/multigit.git",
            "git://host/repo",
            "ext::sh -c touch",
            "",
        ] {
            assert!(!is_ssh_url(url), "{url}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn insteadof_cannot_disguise_a_local_remote_as_ssh() {
        let (remote, pusher, clone) = remote_pusher_and_clone();
        let marker = clone.path().join(".git/uploadpack-ran");
        let script = clone.path().join(".git/uploadpack.sh");
        marker_script(&script, &marker, "exec git-upload-pack \"$@\"");
        // The configured URL looks like SSH; git rewrites it to the local path.
        let local = remote.path().to_string_lossy().into_owned();
        clone.git(&[
            "remote",
            "set-url",
            "origin",
            "git@example.invalid:repo.git",
        ]);
        clone.git(&[
            "config",
            &format!("url.{local}.insteadOf"),
            "git@example.invalid:repo.git",
        ]);
        clone.git(&[
            "config",
            "remote.origin.uploadpack",
            &script.to_string_lossy(),
        ]);

        let head = advance(&pusher, "two.txt");
        let out = isolated_runner().background_fetch(clone.path()).unwrap();
        assert!(out.success(), "{out:?}");
        assert_eq!(clone.git(&["rev-parse", "origin/main"]).trim(), head);
        assert!(
            !marker.exists(),
            "uploadpack ran for a rewritten local remote"
        );
    }

    #[test]
    fn missing_dir_is_io_error() {
        let runner = isolated_runner();
        assert!(
            runner
                .query(Path::new("/does/not/exist"), &["status"])
                .is_err()
        );
    }
}
