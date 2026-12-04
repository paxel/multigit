//! An operation that stopped on a conflict (a rebase, merge, revert,
//! cherry-pick or `am`): what is offered to end it, what git is asked for,
//! and how a conflicted file is solved one way.

use crate::domain::staging::{FileState, literal};
use crate::domain::status::RepoState;

/// The git setting that makes a command keep the commit messages as they
/// are instead of opening an editor. The runner lets it through.
pub const KEEP_MESSAGES: &str = "core.editor=true";

/// What can be done with a stopped operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopAct {
    Continue,
    Skip,
    Abort,
}

/// The operation `state` is, as git's command and as it is named; `None`
/// when nothing is in progress.
pub fn operation(state: RepoState) -> Option<&'static str> {
    match state {
        RepoState::Normal => None,
        RepoState::Rebasing => Some("rebase"),
        RepoState::Merging => Some("merge"),
        RepoState::Reverting => Some("revert"),
        RepoState::CherryPicking => Some("cherry-pick"),
        RepoState::Applying => Some("am"),
    }
}

/// What the head line of the repository view says about `state`
/// ("rebase stopped").
pub fn stopped_text(state: RepoState) -> Option<String> {
    operation(state).map(|operation| format!("{operation} stopped"))
}

/// What is offered while the repository is in `state`. A merge has
/// nothing to skip.
pub fn stop_acts(state: RepoState) -> &'static [StopAct] {
    match state {
        RepoState::Normal => &[],
        RepoState::Merging => &[StopAct::Continue, StopAct::Abort],
        RepoState::Rebasing
        | RepoState::Reverting
        | RepoState::CherryPicking
        | RepoState::Applying => &[StopAct::Continue, StopAct::Skip, StopAct::Abort],
    }
}

impl StopAct {
    pub fn label(self) -> &'static str {
        match self {
            Self::Continue => "Continue",
            Self::Skip => "Skip",
            Self::Abort => "Abort",
        }
    }

    /// The git command that does this to the operation of `state`; `None`
    /// when it is not offered there. Continuing keeps the messages.
    pub fn args(self, state: RepoState) -> Option<Vec<String>> {
        let operation = operation(state).filter(|_| stop_acts(state).contains(&self))?;
        let args: &[&str] = match self {
            Self::Continue => &["-c", KEEP_MESSAGES, operation, "--continue"],
            Self::Skip => &[operation, "--skip"],
            Self::Abort => &[operation, "--abort"],
        };
        Some(args.iter().map(|a| (*a).to_owned()).collect())
    }
}

/// The heading and the question before the operation of `state` is
/// aborted.
pub fn abort_question(state: RepoState) -> Option<(String, String)> {
    let operation = operation(state)?;
    Some((
        format!("Abort {operation}"),
        format!("Abort the {operation}? The branch goes back to where it was."),
    ))
}

/// The side of a conflict, as git names it. In a rebase git swaps them:
/// "ours" is the branch rebased onto, "theirs" the commit that is replayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Ours,
    Theirs,
}

impl Side {
    /// As a conflicted file's menu names it while the repository is in
    /// `state`: by what is kept.
    pub fn label(self, state: RepoState) -> &'static str {
        let replays = !matches!(state, RepoState::Normal | RepoState::Merging);
        match (self, replays) {
            (Self::Ours, true) => "Take the branch's version",
            (Self::Theirs, true) => "Take the commit's version",
            (Self::Ours, false) => "Take my version",
            (Self::Theirs, false) => "Take the merged-in version",
        }
    }

    /// Whether this side has the file, by the two letters of the conflict:
    /// the first is ours, the second theirs, `D` a side that deleted it,
    /// and a file only one side added is missing on the other.
    fn has(self, state: FileState) -> bool {
        let (own, other) = match self {
            Self::Ours => (state.index, state.worktree),
            Self::Theirs => (state.worktree, state.index),
        };
        own != 'D' && !(own == 'U' && other == 'A')
    }
}

/// The git commands that solve the conflicted file at `path` with one
/// side's version and stage it. A side that has no such file deleted it,
/// or never had it: then the file goes.
pub fn take_steps(side: Side, state: FileState, path: &str) -> Vec<Vec<String>> {
    if !side.has(state) {
        return vec![literal(&["rm"], &[path])];
    }
    let flag = match side {
        Side::Ours => "--ours",
        Side::Theirs => "--theirs",
    };
    vec![
        literal(&["checkout", flag], &[path]),
        literal(&["add"], &[path]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOPPED: [RepoState; 5] = [
        RepoState::Rebasing,
        RepoState::Merging,
        RepoState::Reverting,
        RepoState::CherryPicking,
        RepoState::Applying,
    ];

    fn line(act: StopAct, state: RepoState) -> Option<String> {
        act.args(state).map(|args| args.join(" "))
    }

    #[test]
    fn every_stopped_operation_continues_and_aborts_and_all_but_a_merge_skip() {
        assert!(stop_acts(RepoState::Normal).is_empty());
        assert_eq!(stopped_text(RepoState::Normal), None);
        assert_eq!(
            stop_acts(RepoState::Merging),
            [StopAct::Continue, StopAct::Abort]
        );
        for state in STOPPED {
            if state != RepoState::Merging {
                assert_eq!(
                    stop_acts(state),
                    [StopAct::Continue, StopAct::Skip, StopAct::Abort]
                );
            }
        }
        assert_eq!(
            stopped_text(RepoState::Rebasing).as_deref(),
            Some("rebase stopped")
        );
        assert_eq!(
            stopped_text(RepoState::CherryPicking).as_deref(),
            Some("cherry-pick stopped")
        );
        assert_eq!(StopAct::Skip.label(), "Skip");
    }

    #[test]
    fn each_act_is_the_operations_own_git_command_and_continue_keeps_the_messages() {
        assert_eq!(
            line(StopAct::Continue, RepoState::Rebasing).as_deref(),
            Some("-c core.editor=true rebase --continue")
        );
        assert_eq!(
            line(StopAct::Continue, RepoState::Merging).as_deref(),
            Some("-c core.editor=true merge --continue")
        );
        assert_eq!(
            line(StopAct::Skip, RepoState::CherryPicking).as_deref(),
            Some("cherry-pick --skip")
        );
        assert_eq!(
            line(StopAct::Skip, RepoState::Applying).as_deref(),
            Some("am --skip")
        );
        assert_eq!(
            line(StopAct::Abort, RepoState::Reverting).as_deref(),
            Some("revert --abort")
        );
        assert_eq!(line(StopAct::Skip, RepoState::Merging), None);
        for act in [StopAct::Continue, StopAct::Skip, StopAct::Abort] {
            assert_eq!(line(act, RepoState::Normal), None);
        }
    }

    #[test]
    fn an_abort_asks_by_the_name_of_the_operation() {
        assert_eq!(abort_question(RepoState::Normal), None);
        let (heading, question) = abort_question(RepoState::Rebasing).unwrap();
        assert_eq!(heading, "Abort rebase");
        assert_eq!(
            question,
            "Abort the rebase? The branch goes back to where it was."
        );
        let (_, question) = abort_question(RepoState::Merging).unwrap();
        assert!(question.starts_with("Abort the merge?"), "{question}");
    }

    #[test]
    fn the_sides_are_named_by_what_is_kept() {
        for state in STOPPED {
            let (ours, theirs) = if state == RepoState::Merging {
                ("Take my version", "Take the merged-in version")
            } else {
                ("Take the branch's version", "Take the commit's version")
            };
            assert_eq!(Side::Ours.label(state), ours);
            assert_eq!(Side::Theirs.label(state), theirs);
        }
        // A conflict without an operation, as a stash leaves it.
        assert_eq!(Side::Ours.label(RepoState::Normal), "Take my version");
    }

    #[test]
    fn a_side_is_checked_out_and_staged_or_the_file_goes_when_that_side_has_none() {
        let steps = |side, letters: &str, path: &str| -> Vec<String> {
            let mut xy = letters.chars();
            let state = FileState {
                index: xy.next().unwrap(),
                worktree: xy.next().unwrap(),
            };
            take_steps(side, state, path)
                .iter()
                .map(|s| s.join(" "))
                .collect()
        };
        assert_eq!(
            steps(Side::Ours, "UU", "a*.rs"),
            [
                "--literal-pathspecs checkout --ours -- a*.rs",
                "--literal-pathspecs add -- a*.rs",
            ]
        );
        assert_eq!(
            steps(Side::Theirs, "AA", "b.rs"),
            [
                "--literal-pathspecs checkout --theirs -- b.rs",
                "--literal-pathspecs add -- b.rs",
            ]
        );
        let gone = ["--literal-pathspecs rm -- f"];
        // Deleted by them, deleted by us, deleted by both.
        assert_eq!(steps(Side::Theirs, "UD", "f"), gone);
        assert_eq!(steps(Side::Ours, "UD", "f").len(), 2);
        assert_eq!(steps(Side::Ours, "DU", "f"), gone);
        assert_eq!(steps(Side::Theirs, "DU", "f").len(), 2);
        assert_eq!(steps(Side::Ours, "DD", "f"), gone);
        assert_eq!(steps(Side::Theirs, "DD", "f"), gone);
        // Added by us, added by them.
        assert_eq!(steps(Side::Theirs, "AU", "f"), gone);
        assert_eq!(steps(Side::Ours, "AU", "f").len(), 2);
        assert_eq!(steps(Side::Ours, "UA", "f"), gone);
        assert_eq!(steps(Side::Theirs, "UA", "f").len(), 2);
        // Letters that were not read: both sides are tried.
        assert_eq!(steps(Side::Ours, ".!", "f").len(), 2);
    }
}
