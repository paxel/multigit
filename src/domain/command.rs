//! What a command line or button runs: git arguments, or a shell line when it
//! starts with `!`.

use crate::domain::back::BackToMain;
use crate::domain::system::System;
use std::ffi::OsString;

/// A command ready for the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// Arguments after `git`.
    Git(Vec<String>),
    /// A line for `<shell> -c`.
    Shell(String),
    /// Git commands one after the other (arguments after `git`); the first
    /// that fails ends the run.
    Steps(Vec<Vec<String>>),
    /// Commit `hash` of the repository at `source` applied here.
    Apply {
        source: std::path::PathBuf,
        hash: String,
    },
    /// Commit `hash` melded into its parent, with the message in `file`.
    Meld { hash: String, file: String },
    /// Back to the main branch from a branch whose upstream is gone.
    BackToMain(BackToMain),
}

/// The git subcommands that talk to a remote.
const REMOTE_COMMANDS: [&str; 5] = ["fetch", "pull", "push", "ls-remote", "clone"];

impl Job {
    /// How many times the job talks to a remote: one for each git command
    /// in it whose subcommand is a fetch, pull, push, `ls-remote` or
    /// clone, and one for going back to main, which pulls. A shell line
    /// is not looked into.
    pub fn remote_calls(&self) -> usize {
        let remote = |args: &[String]| {
            args.first()
                .is_some_and(|a| REMOTE_COMMANDS.contains(&a.as_str()))
        };
        match self {
            Self::Git(args) => usize::from(remote(args)),
            Self::Steps(steps) => steps.iter().filter(|s| remote(s)).count(),
            Self::BackToMain(_) => 1,
            Self::Shell(_) | Self::Apply { .. } | Self::Meld { .. } => 0,
        }
    }
}

/// The text after a leading `!`, trimmed; `None` for a git line.
pub fn shell_line(line: &str) -> Option<&str> {
    line.trim_start().strip_prefix('!').map(str::trim)
}

/// How the output panel names a command: `git status`, or the shell line
/// as typed. A line starting with `#` is no command but a note, and stays
/// as it is.
pub fn display(command: &str) -> String {
    if shell_line(command).is_some() || command.starts_with('#') {
        command.trim().to_owned()
    } else {
        format!("git {command}")
    }
}

/// The shell for `!` lines: the login shell from `$SHELL`; when unset or
/// empty `sh`, and on Windows PowerShell.
pub fn shell_program(env_shell: Option<OsString>) -> OsString {
    env_shell
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| OsString::from(fallback_shell(cfg!(windows), || on_path("pwsh.exe"))))
}

/// The shell when `$SHELL` names none: `sh`, and on Windows `pwsh` when
/// `has_pwsh` finds it, otherwise the `powershell` every Windows has.
pub fn fallback_shell(windows: bool, has_pwsh: impl FnOnce() -> bool) -> &'static str {
    if !windows {
        "sh"
    } else if has_pwsh() {
        "pwsh"
    } else {
        "powershell"
    }
}

/// Whether `program` is in a folder of `$PATH`.
fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// The flag that makes `shell` run one line: `-Command` for PowerShell,
/// `/C` for cmd, `-c` for the rest.
pub fn shell_flag(shell: &OsString) -> &'static str {
    match shell_name(shell).to_ascii_lowercase().as_str() {
        "pwsh" | "powershell" => "-Command",
        "cmd" => "/C",
        _ => "-c",
    }
}

/// Short shell name for the UI (`/usr/bin/fish` → `fish`, `pwsh.exe` → `pwsh`).
pub fn shell_name(program: &OsString) -> String {
    let path = std::path::Path::new(program);
    let name = match path.extension() {
        Some(ext) if ext.eq_ignore_ascii_case("exe") => path.file_stem(),
        _ => path.file_name(),
    };
    name.map_or_else(|| program.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}

/// Stands for the repository's folder in a terminal command.
pub const DIR_PLACEHOLDER: &str = "{dir}";

/// Terminals tried in this order when none is configured, each started in
/// the repository's folder; the ones that need it get the folder as an
/// argument too.
const KNOWN_TERMINALS: &[&[&str]] = &[
    &["xdg-terminal-exec"],
    &["konsole", "--workdir", DIR_PLACEHOLDER],
    &["gnome-terminal", "--working-directory={dir}"],
    &["xfce4-terminal", "--working-directory={dir}"],
    &["kitty", "--directory", DIR_PLACEHOLDER],
    &["alacritty", "--working-directory", DIR_PLACEHOLDER],
    &["foot", "--working-directory={dir}"],
    &["wezterm", "start", "--cwd", DIR_PLACEHOLDER],
    &["xterm"],
];

/// The command lines to try, in order, to open a terminal in `dir`: the
/// first whose program exists is the one. `configured` is the command from
/// the settings and the only one tried when it is not blank; otherwise
/// Terminal.app on macOS, Windows Terminal or a PowerShell console on
/// Windows, and elsewhere `$TERMINAL` and the known terminals.
/// `{dir}` in an argument stands for the folder.
pub fn terminal_commands(
    configured: &str,
    env_terminal: Option<&str>,
    system: System,
    dir: &str,
) -> Result<Vec<Vec<String>>, String> {
    let fill = |args: Vec<String>| -> Vec<String> {
        args.iter()
            .map(|a| a.replace(DIR_PLACEHOLDER, dir))
            .collect()
    };
    let split = |line: &str| {
        shell_words::split(line).map_err(|e| format!("Cannot parse terminal command: {e}"))
    };
    if !configured.trim().is_empty() {
        return Ok(vec![fill(split(configured)?)]);
    }
    let words = |words: &[&str]| fill(words.iter().map(|s| (*s).to_owned()).collect());
    match system {
        System::MacOs => return Ok(vec![words(&["open", "-a", "Terminal", DIR_PLACEHOLDER])]),
        // `start` gives the console a window of its own; it opens in the
        // folder the command starts in.
        System::Windows => {
            return Ok(vec![
                words(&["wt.exe", "-d", DIR_PLACEHOLDER]),
                words(&["cmd", "/C", "start", "", "powershell", "-NoExit"]),
            ]);
        }
        System::Linux => {}
    }
    let mut commands = Vec::new();
    if let Some(terminal) = env_terminal.filter(|t| !t.trim().is_empty()) {
        commands.push(fill(split(terminal)?));
    }
    for known in KNOWN_TERMINALS {
        commands.push(fill(known.iter().map(|s| (*s).to_owned()).collect()));
    }
    commands.retain(|c| !c.is_empty());
    Ok(commands)
}

/// The command line that edits `file`: the editor setting `configured`
/// with `{file}` replaced, or the file after it; without a setting the
/// editor of the environment (`$VISUAL`, then `$EDITOR`). `None` when
/// neither is set; an error when the setting cannot be split into words.
pub fn editor_command(
    configured: &str,
    environment: Option<&str>,
    file: &str,
) -> Result<Option<Vec<String>>, String> {
    let line = match (configured.trim(), environment.map(str::trim)) {
        (set, _) if !set.is_empty() => set,
        (_, Some(env)) if !env.is_empty() => env,
        _ => return Ok(None),
    };
    let mut words = shell_words::split(line).map_err(|e| format!("editor command: {e}"))?;
    if words.is_empty() {
        return Ok(None);
    }
    if words.iter().any(|w| w.contains("{file}")) {
        for word in &mut words {
            *word = word.replace("{file}", file);
        }
    } else {
        words.push(file.to_owned());
    }
    Ok(Some(words))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_calls_count_the_commands_that_talk_to_a_remote() {
        let git = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        for line in [
            "fetch --all --prune",
            "pull --ff-only",
            "push",
            "ls-remote",
            "clone x",
        ] {
            assert_eq!(Job::Git(git(line)).remote_calls(), 1, "{line}");
        }
        for line in ["status", "log -5", "commit -m fetch"] {
            assert_eq!(Job::Git(git(line)).remote_calls(), 0, "{line}");
        }
        let steps = Job::Steps(vec![git("fetch"), git("rebase"), git("push")]);
        assert_eq!(steps.remote_calls(), 2);
        assert_eq!(Job::Shell("git fetch".to_owned()).remote_calls(), 0);
    }

    #[test]
    fn the_editor_command_takes_the_file_where_it_says_or_at_its_end() {
        let words = |configured, env| editor_command(configured, env, "/r/a b.rs").unwrap();
        assert_eq!(
            words("hx", None),
            Some(vec!["hx".into(), "/r/a b.rs".into()])
        );
        assert_eq!(
            words("code -g {file}:1", Some("vi")),
            Some(vec!["code".into(), "-g".into(), "/r/a b.rs:1".into()])
        );
        assert_eq!(
            words("", Some("nano")),
            Some(vec!["nano".into(), "/r/a b.rs".into()])
        );
        assert_eq!(words(" ", None), None);
        assert!(editor_command("vi 'x", None, "f").is_err());
    }

    #[test]
    fn configured_terminal_is_the_only_one_tried() {
        let commands = terminal_commands(
            " foot -D '{dir}' ",
            Some("kitty"),
            System::Windows,
            "/my repo",
        )
        .unwrap();
        assert_eq!(commands, vec![vec!["foot", "-D", "/my repo"]]);
        assert!(terminal_commands("foot 'x", None, System::Linux, "/r").is_err());
    }

    #[test]
    fn without_a_setting_the_terminal_is_detected() {
        let mac = terminal_commands("", Some("kitty"), System::MacOs, "/r").unwrap();
        assert_eq!(mac, vec![vec!["open", "-a", "Terminal", "/r"]]);

        let linux = terminal_commands("  ", Some("my-term --here"), System::Linux, "/r").unwrap();
        assert_eq!(linux[0], ["my-term", "--here"]);
        assert_eq!(linux[1], ["xdg-terminal-exec"]);
        assert!(linux.contains(&vec!["konsole".into(), "--workdir".into(), "/r".into()]));
        assert!(linux.contains(&vec![
            "gnome-terminal".to_owned(),
            "--working-directory=/r".to_owned()
        ]));
        assert_eq!(linux.last().unwrap(), &["xterm"]);

        let none = terminal_commands("", None, System::Linux, "/r").unwrap();
        assert_eq!(none[0], ["xdg-terminal-exec"]);
        assert_eq!(none.len(), linux.len() - 1);
        assert!(
            terminal_commands("", Some(" "), System::Linux, "/r")
                .unwrap()
                .len()
                == none.len()
        );

        let windows = terminal_commands("", Some("kitty"), System::Windows, "/r").unwrap();
        assert_eq!(windows[0], ["wt.exe", "-d", "/r"]);
        assert_eq!(
            windows[1],
            ["cmd", "/C", "start", "", "powershell", "-NoExit"]
        );
        assert_eq!(windows.len(), 2);
    }

    #[test]
    fn bang_lines_are_shell_lines() {
        assert_eq!(shell_line("!ls -la"), Some("ls -la"));
        assert_eq!(shell_line("  ! make test "), Some("make test"));
        assert_eq!(shell_line("!"), Some(""));
        assert_eq!(shell_line("status"), None);
        assert_eq!(shell_line("log --grep=!x"), None);
    }

    #[test]
    fn display_names_git_and_shell_commands() {
        assert_eq!(display("status -s"), "git status -s");
        assert_eq!(display("!ls | wc -l"), "!ls | wc -l");
        assert_eq!(display("# Publish: skipped"), "# Publish: skipped");
    }

    #[test]
    fn shell_comes_from_env_with_sh_fallback() {
        assert_eq!(
            shell_program(Some("/usr/bin/fish".into())),
            OsString::from("/usr/bin/fish")
        );
        if !cfg!(windows) {
            assert_eq!(shell_program(Some("".into())), OsString::from("sh"));
        }
        if !cfg!(windows) {
            assert_eq!(shell_program(None), OsString::from("sh"));
        }
        assert_eq!(shell_name(&"/usr/bin/fish".into()), "fish");
        assert_eq!(shell_name(&"sh".into()), "sh");
    }

    #[test]
    fn windows_falls_back_to_powershell() {
        assert_eq!(fallback_shell(false, || true), "sh");
        assert_eq!(fallback_shell(true, || true), "pwsh");
        assert_eq!(fallback_shell(true, || false), "powershell");
        assert_eq!(shell_name(&"powershell.EXE".into()), "powershell");
    }

    #[test]
    fn each_shell_gets_its_flag_for_one_line() {
        assert_eq!(shell_flag(&"pwsh".into()), "-Command");
        assert_eq!(shell_flag(&"powershell.exe".into()), "-Command");
        assert_eq!(shell_flag(&"cmd.exe".into()), "/C");
        assert_eq!(shell_flag(&"/usr/bin/fish".into()), "-c");
        assert_eq!(shell_flag(&"sh".into()), "-c");
    }
}
