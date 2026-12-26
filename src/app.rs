//! Board state and the actions a front end triggers on it: no drawing and
//! no toolkit here. The egui window and the terminal both drive an [`App`].

mod branches;
mod config_watch;
mod parents;
mod tags;

pub use branches::{BranchColumn, BranchPick, BranchesView, NamePrompt};
pub use tags::TagPrompt;

use crate::application::desktop::Desktop;
use crate::application::engine::{Backend, Engine, Event, FETCH_ARGS, Notify, ProbeCause};
use crate::application::music::Music;
use crate::application::schedule::{Admit, Due, FetchCap, Schedule};
use crate::domain::audio::{self, SAMPLE_RATE, Sound};
use crate::domain::back::{
    BackToMain, LocalChanges, back_line, back_skip, can_go_back, known_main, stopped_in, way_back,
};
use crate::domain::board::{SortKey, Sorted, compare, is_ahead, matches_filter};
use crate::domain::checkout::{
    Checkout, STASH_AND_CHECK_OUT, checkouts, refused_for_changes, stash_before, stash_question,
};
use crate::domain::command::{Job, display, shell_line};
use crate::domain::commit_message::{finish, prefill};
use crate::domain::completion::{RepoValues, Vocabulary, strip_git_prefix};
use crate::domain::config::{Config, Theme};
use crate::domain::critters::{News, Troupe};
use crate::domain::destructive::is_destructive;
use crate::domain::details::{
    ChangeKind, CommitDetail, Details, DiffTarget, FileChange, LineKind, LogEntry, Place, RepoTab,
    Trail, TreeRow, file_lines_at, file_rows, parse_commit, was_cut,
};
use crate::domain::favorites::{FavoriteDraft, active_after_delete, forget};
use crate::domain::graph::GraphData;
use crate::domain::history::History;
use crate::domain::kawaii;
use crate::domain::naming::{board_order, title};
use crate::domain::output::{OutputLog, ProcessOutput, SectionState, skipped_line, skipped_title};
use crate::domain::patch::{changed_lines, hunk_lines, lines_patch};
use crate::domain::remote::host_and_path;
use crate::domain::repo::{FetchError, ProbeError, Snapshot};
use crate::domain::rewrite::{
    MELDING, MeldFacts, MeldKeep, ResetMode, RewriteAct, TakeOut, amend_staged_question,
    amend_staged_steps, can_rewrite, commit_args, drop_args, drop_question, hard_reset_question,
    meld_both, meld_line, meld_parent, meld_title, on_upstream, revert_args, reword_note,
    reword_steps, reword_title, take_out_diff_args, take_out_question, take_out_steps,
    uncommitted_note, upstream_warning,
};
use crate::domain::services::{ChipQuery, MergedPr, ServiceChip};
use crate::domain::songs::{STYLES, styles_on};
use crate::domain::staging::{
    FileAct, FileState, LinesAct, Section, Staged, StashAct, file_steps, files_of, section_diff,
    section_lines, staged, stash_push, states_of,
};
use crate::domain::status::{Head, RepoState, Upstream};
use crate::domain::stopped::{Side, StopAct, abort_question, take_steps};
use crate::domain::sync::{
    Pull, Push, RECONCILE_TITLE, Reconcile, both_moved, can_publish, force_push_args,
    force_push_question, publish_args, publish_title, publish_unasked, pull_args, pull_way,
    push_args, push_way,
};
use crate::domain::teach::{self, Lesson};
use crate::infrastructure::audio::decode;
use crate::infrastructure::desktop::{scratch_dir, write_scratch_file};
use crate::infrastructure::scan::{is_repo, scan};
use crate::infrastructure::store::{self, Paths};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// How long a toast stays on screen.
const TOAST_DURATION: Duration = Duration::from_secs(4);

/// One repository on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub path: PathBuf,
    /// `None` until the first probe returns.
    pub probe: Option<Result<Snapshot, ProbeError>>,
    /// The last failed background fetch; replaced by every fetch result and
    /// taken off by a click on it.
    pub fetch_error: Option<FetchError>,
    /// Outcome of the last command run on this card.
    pub last_command: Option<bool>,
    /// The PR and CI chips, as last read.
    pub chips: Vec<ServiceChip>,
    /// The merged pull request of the branch on GitHub, as last read: the
    /// card says `merged #12` and Back to main deletes the branch.
    pub merged: Option<MergedPr>,
    /// What the chips were last read for; a new branch or remote reads
    /// them again.
    pub chips_for: Option<ChipQuery>,
}

impl Card {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            probe: None,
            fetch_error: None,
            last_command: None,
            chips: Vec::new(),
            merged: None,
            chips_for: None,
        }
    }

    /// The merged pull request the card shows as `merged #12`: only where
    /// it takes the branch back to main, so never on the main branch.
    pub fn shown_merged(&self) -> Option<&MergedPr> {
        let merged = self.merged.as_ref()?;
        let snap = self.snapshot()?;
        can_go_back(snap, Some(merged)).then_some(merged)
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.probe.as_ref().and_then(|p| p.as_ref().ok())
    }

    /// As sorting sees the card.
    fn sorted(&self) -> Sorted<'_> {
        Sorted {
            path: &self.path,
            snapshot: self.snapshot(),
        }
    }

    /// Has changes or an operation in progress.
    pub fn is_dirty(&self) -> bool {
        self.snapshot()
            .is_some_and(|s| !s.status.counts.is_clean() || s.state != RepoState::Normal)
    }

    /// Has unpushed commits.
    pub fn is_ahead(&self) -> bool {
        self.snapshot().is_some_and(is_ahead)
    }

    /// Has unpulled commits.
    pub fn is_behind(&self) -> bool {
        self.snapshot().is_some_and(
            |s| matches!(s.status.upstream, Upstream::Tracking { behind, .. } if behind > 0),
        )
    }
}

/// A command waiting for confirmation: a destructive git command on several
/// repositories, or any shell line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRun {
    /// As typed (without a leading `git`); a shell line keeps its `!`.
    pub command: String,
    pub job: Job,
    pub repos: Vec<PathBuf>,
    /// The heading and the question of the confirmation, when the run is
    /// not a typed command but something picked in the repository view.
    pub ask: Option<(String, String)>,
    /// The commit dialog opens when it is confirmed.
    pub commit_after: bool,
    /// The Commits tab waits for the commit to amend into when it is
    /// confirmed.
    pub pick_after: bool,
    /// The built-in action it is, whose teach box comes first in teach
    /// mode; `None` for a typed line or a card button.
    pub lesson: Option<Lesson>,
}

/// The teach box: the git commands a built-in action runs, each with what
/// it does, before it runs ([mgit-1065](https://github.com/paxel/multigit/issues/148)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeachAsk {
    pub lesson: Lesson,
    /// Each git command, as shown, and what it does.
    pub commands: Vec<(String, String)>,
    /// The repositories it runs in.
    pub repos: Vec<PathBuf>,
    /// What runs on Run, and what follows when each ends.
    runs: Vec<(PendingRun, Option<AfterRun>)>,
}

/// What follows when a run started from the repository view ends.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AfterRun {
    /// The view is read again.
    Refresh,
    /// The same, and the commit dialog closes, or shows the error.
    Commit,
    /// The same; when local changes stopped the checkout, the offer to
    /// stash them and check out.
    Checkout(Checkout),
    /// The same; when git says that both sides moved, the question how to
    /// pull.
    Pull,
    /// The way back to main: when local changes stopped the switch, the
    /// offer to stash them and go.
    Back(BackToMain),
    /// The same; when git refused to delete this local branch because it
    /// is not merged, the offer to delete it anyway.
    Delete(String),
}

/// A question whose every answer is a git command in one repository: how
/// to pull when both sides moved, or the remote a branch is published on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAsk {
    /// The repository the answer runs in.
    pub repo: PathBuf,
    /// What stands over the question.
    pub title: String,
    /// The entries: the label and the git arguments.
    pub choices: Vec<(String, Vec<String>)>,
    /// The entry the keys are on; one past the last is Cancel.
    pub selected: usize,
}

/// Why Pull and Push do nothing before the repository was read.
const NOT_READ: &str = "The repository is not read yet";

/// The commit dialog of the repository view: one box whose first line is
/// the subject.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitDialog {
    pub text: String,
    /// The commit replaces the last one instead of following it.
    pub amend: bool,
    /// The commit with this hash gets the message; nothing is committed.
    pub reword: Option<String>,
    /// The first commit is melded into the second, its parent, and the
    /// melded commit gets the message; nothing else is committed.
    pub meld: Option<(String, String)>,
    /// What is said over the box: the commit is already on the upstream
    /// branch.
    pub warning: Option<String>,
    /// git's error from the last try; the message stays.
    pub error: Option<String>,
    /// The commit runs as this run of the output panel.
    pub running: Option<u64>,
    /// The earlier messages Shift+Up and Shift+Down step through.
    pub history: crate::domain::commit_message::MessageHistory,
}

impl CommitDialog {
    /// What stands over the box.
    pub fn title(&self) -> String {
        if let Some((hash, parent)) = &self.meld {
            return meld_title(hash, parent);
        }
        match &self.reword {
            Some(hash) => reword_title(hash),
            None if self.amend => "Amend the last commit".to_owned(),
            None => "Commit".to_owned(),
        }
    }
}

/// The question which message the commit keeps that a commit and its
/// parent are melded into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeldAsk {
    /// The full hash of the commit, and of its parent.
    pub hash: String,
    pub parent: String,
    /// The subject of the commit, and of its parent.
    pub subject: String,
    pub parent_subject: String,
    /// The whole message of the commit, and of its parent.
    pub message: String,
    pub parent_message: String,
    /// What is said when the parent is already on the upstream branch.
    pub warning: Option<String>,
    /// The entry the keys are on, counted in [`MeldKeep::ALL`].
    pub selected: usize,
}

impl MeldAsk {
    /// What stands over the question.
    pub fn title(&self) -> String {
        meld_title(&self.hash, &self.parent)
    }

    /// The entries, in their order.
    pub fn labels(&self) -> [String; 3] {
        MeldKeep::ALL.map(|keep| keep.label(&self.parent_subject, &self.subject))
    }
}

/// A commit that is to be reworded or dropped once git said whether it is
/// on the upstream branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewriteWanted {
    pub act: RewriteAct,
    /// The full hash of the commit.
    pub hash: String,
    /// Whether it is on the upstream branch; `None` while that is read.
    pub pushed: Option<bool>,
    /// What is taken out of the commit, for [`RewriteAct::TakeOut`].
    pub take_out: Option<TakeOut>,
}

/// The lines picked in the diff of a file of the picked commit, to be
/// taken out of it ([mgit-1064](https://github.com/paxel/multigit/issues/147)).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedLines {
    /// The file's path.
    pub path: String,
    /// The section of the Files tab's pane they are in; `None` for a
    /// commit's file ([mgit-1091](https://github.com/paxel/multigit/issues/176)).
    pub section: Option<Section>,
    /// The places of the lines in the file's diff.
    pub lines: BTreeSet<usize>,
    /// Where a range picked with Shift starts.
    pub anchor: usize,
}

/// A commit on its way to other repositories: the board shows it in a bar
/// while the repositories it goes to are marked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyMode {
    /// The repository the commit is in.
    pub source: PathBuf,
    /// Its full hash.
    pub hash: String,
    /// Its short hash and subject, for the bar.
    pub title: String,
}

/// The question for the message of a stash of a file or folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashPrompt {
    /// The file, or the folder with its `/`.
    pub path: String,
    pub message: String,
}

/// `git <args>` in `repo`, in the output panel like a card button, as the
/// built-in action `lesson`.
fn git_run(repo: PathBuf, args: Vec<String>, lesson: Option<Lesson>) -> PendingRun {
    PendingRun {
        command: shell_words::join(&args),
        job: Job::Git(args),
        repos: vec![repo],
        ask: None,
        commit_after: false,
        pick_after: false,
        lesson,
    }
}

/// The built-in action of a lines act.
fn lines_lesson(act: LinesAct) -> Lesson {
    match act {
        LinesAct::Stage => Lesson::StageLines,
        LinesAct::Unstage => Lesson::UnstageLines,
        LinesAct::Discard => Lesson::DiscardLines,
    }
}

/// The built-in action of a file act.
fn file_lesson(act: FileAct) -> Lesson {
    match act {
        FileAct::Stage => Lesson::Stage,
        FileAct::Unstage => Lesson::Unstage,
        FileAct::DiscardAll => Lesson::DiscardAll,
        FileAct::DiscardUnstaged => Lesson::DiscardUnstaged,
    }
}

/// What a failed command said, for a dialog: its error lines, or its
/// output when it wrote none.
fn first_error(out: &ProcessOutput) -> String {
    let text = if out.stderr.trim().is_empty() {
        &out.stdout
    } else {
        &out.stderr
    };
    let text = text.trim();
    if text.is_empty() {
        "git failed".to_owned()
    } else {
        text.to_owned()
    }
}

/// The open read-only view of one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoView {
    pub repo: PathBuf,
    /// The tab that is shown.
    pub tab: RepoTab,
    /// The lists; `None` until they were read the first time.
    pub details: Option<Result<Details, String>>,
    /// The file or commit picked in the shown tab; its diff is shown.
    pub selected: Option<DiffTarget>,
    /// What is picked in the tabs that are not shown.
    pub kept: HashMap<RepoTab, DiffTarget>,
    /// What Back and Forward step through.
    pub trail: Trail<Place>,
    /// The folders of the file tree that are folded, by path.
    pub closed: HashSet<String>,
    /// The file lists are a tree of folders, not a flat list (the setting
    /// of the same name, kept here for the lists).
    pub tree: bool,
    /// The folders of the picked commit's file tree that are folded, by
    /// path; they open again when another commit is picked.
    pub commit_closed: HashSet<String>,
    /// The files of the picked commit that are unfolded, by path, each
    /// with its diff; `None` while it is read.
    pub unfolded: HashMap<String, Option<Result<String, String>>>,
    /// The lines picked in an unfolded diff, to be taken out of the commit.
    pub picked_lines: Option<PickedLines>,
    /// The graph of all branches; `None` until the Graph tab asked for it.
    pub graph: Option<Result<GraphData, String>>,
    /// The folded runs of the graph that were unfolded, each by the hash
    /// of its newest commit.
    pub graph_open: HashSet<String>,
    /// The graph draws the old remote branches too.
    pub with_old: bool,
    /// The Branches tab.
    pub branches: BranchesView,
    /// The history goes on after the commits the list holds.
    pub more_commits: bool,
    /// The next page of commits is being read.
    pub loading_commits: bool,
    /// The commit gone to, whose row the shown list is to put its mark on
    /// once it holds it; the frontend takes it then
    /// ([mgit-1095](https://github.com/paxel/multigit/issues/180)).
    pub reveal: Option<String>,
    /// The parent the Commits tab reads on for, with how many more pages
    /// it may read.
    pub seek: Option<(String, usize)>,
    /// The diff of `selected`; `None` while it is read.
    pub diff: Option<Result<String, String>>,
    /// The newest commit is to be amended once it is read: the commit box
    /// opens with its whole message.
    pub amend_wanted: bool,
    /// The commit that waits to be reworded or dropped.
    pub rewrite_wanted: Option<RewriteWanted>,
    /// The commit that waits to be melded into its parent, by its hash,
    /// until git said what the question about the message needs.
    pub meld_wanted: Option<String>,
    /// "Amend into…": the Commits tab waits for the commit that takes
    /// what is staged.
    pub amend_picking: bool,
}

impl RepoView {
    /// Whether what was read still has `target`: a file among the changed
    /// ones, a commit in the list or in the graph.
    pub fn holds(&self, target: &DiffTarget) -> bool {
        let listed = matches!(&self.details, Some(Ok(details)) if details.holds(target));
        let drawn = match (target, &self.graph) {
            (DiffTarget::Commit(hash), Some(Ok(graph))) => graph.holds(hash),
            _ => false,
        };
        let branched = match target {
            DiffTarget::Commit(hash) => self.branches.holds(hash),
            _ => false,
        };
        listed || drawn || branched
    }

    /// Take off the picks that what was read no longer has, in the shown
    /// tab and in the others.
    fn drop_what_is_gone(&mut self) {
        if self.selected.as_ref().is_some_and(|t| !self.holds(t)) {
            self.selected = None;
            self.reveal = None;
            self.amend_wanted = false;
            self.rewrite_wanted = None;
            self.diff = None;
            self.unfolded.clear();
            self.picked_lines = None;
            self.commit_closed.clear();
        }
        let mut kept = std::mem::take(&mut self.kept);
        kept.retain(|_, target| self.holds(target));
        self.kept = kept;
    }
}

/// Whether the commit menu of the Commits tab is offered in `tab`: there,
/// and on a commit of the Branches tab's middle column
/// ([mgit-1093](https://github.com/paxel/multigit/issues/178)).
fn commit_menu_tab(tab: RepoTab) -> bool {
    matches!(tab, RepoTab::Commits | RepoTab::Branches)
}

/// What the settings window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    Settings,
    About,
    Licenses,
}

/// The open dialog that makes a favorite or changes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriteDialog {
    pub draft: FavoriteDraft,
    /// The favorite that is changed; `None` makes a new one.
    pub editing: Option<usize>,
    /// The repositories a new favorite starts with.
    pub repos: Vec<PathBuf>,
}

/// A text of the app that a "Copy all" copies whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextOf {
    /// The message of the picked commit.
    Message,
    /// What the right pane of the repository view shows under its header:
    /// a diff, a file, or the files of a commit with the unfolded diffs.
    Pane,
    /// What a command printed in one repository: the run and the folder.
    Output(u64, PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub text: String,
    pub until: Instant,
}

/// What a mark button of the toolbar stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkBy {
    All,
    Dirty,
    Behind,
    Ahead,
    /// On a branch without upstream that can be published.
    New,
    /// On a branch whose upstream is gone, which is not the main branch.
    Gone,
}

impl MarkBy {
    pub const EACH: [MarkBy; 6] = [
        MarkBy::All,
        MarkBy::Dirty,
        MarkBy::Behind,
        MarkBy::Ahead,
        MarkBy::New,
        MarkBy::Gone,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MarkBy::All => "all",
            MarkBy::Dirty => "dirty",
            MarkBy::Behind => "behind",
            MarkBy::Ahead => "ahead",
            MarkBy::New => "new",
            MarkBy::Gone => "gone",
        }
    }

    /// The repositories it is about, for a hover text.
    pub fn what(self) -> &'static str {
        match self {
            MarkBy::All => "all repositories",
            MarkBy::Dirty => "the repositories with changes or an operation in progress",
            MarkBy::Behind => "the repositories with unpulled commits",
            MarkBy::Ahead => "the repositories with unpushed commits",
            MarkBy::New => "the repositories whose branch has no upstream",
            MarkBy::Gone => {
                "the repositories whose upstream is gone or whose pull request is merged"
            }
        }
    }

    pub fn fits(self, card: &Card) -> bool {
        match self {
            MarkBy::All => true,
            MarkBy::Dirty => card.is_dirty(),
            MarkBy::Behind => card.is_behind(),
            MarkBy::Ahead => card.is_ahead(),
            MarkBy::New => card.snapshot().is_some_and(can_publish),
            MarkBy::Gone => card
                .snapshot()
                .is_some_and(|snap| can_go_back(snap, card.merged.as_ref())),
        }
    }
}

/// Git commands one after the other as the output panel names them.
fn steps_line(steps: &[Vec<String>]) -> String {
    steps
        .iter()
        .map(shell_words::join)
        .collect::<Vec<_>>()
        .join(" && git ")
}

/// The whole application state.
/// The rows under the header of `commit`: its files, each with the lines
/// of its diff when it is unfolded.
pub fn commit_rows<'a>(commit: &'a CommitDetail, view: &'a RepoView) -> Vec<CommitRow<'a>> {
    let mut rows = Vec::new();
    for entry in file_rows(&commit.files, &view.commit_closed, view.tree) {
        let Some(file) = commit.files.iter().find(|f| f.path == entry.path) else {
            rows.push(CommitRow::Folder(entry));
            continue;
        };
        let diff = view.unfolded.get(&file.path);
        let lines = commit.lines.get(&file.path).copied();
        rows.push(CommitRow::File(
            CommitFile {
                file,
                depth: entry.depth,
                name: entry.name,
            },
            diff.is_some(),
            lines,
        ));
        match diff {
            None => {}
            Some(None) => rows.push(CommitRow::Note("loading")),
            Some(Some(Err(error))) => rows.push(CommitRow::Note(error)),
            Some(Some(Ok(diff))) => {
                let lines = file_lines_at(file.kind, diff);
                if lines.is_empty() {
                    rows.push(CommitRow::Note("nothing to show"));
                }
                let changed: HashSet<usize> = changed_lines(diff).into_iter().collect();
                rows.extend(lines.into_iter().map(|(at, kind, line)| {
                    let place = changed.contains(&at).then_some((file.path.as_str(), at));
                    CommitRow::Line(kind, line, place)
                }));
            }
        }
    }
    rows
}

/// What the right pane shows as one text, for `Copy all`.
impl RepoView {
    pub fn text_of(&self, text: &TextOf) -> Option<String> {
        let Some(Ok(diff)) = &self.diff else {
            return None;
        };
        match (text, self.selected.as_ref()?) {
            (TextOf::Message, DiffTarget::Commit(_)) => Some(parse_commit(diff)?.message),
            (TextOf::Pane, DiffTarget::File(_)) => {
                let lines: Vec<&str> = section_lines(diff).into_iter().map(|l| l.text).collect();
                Some(lines.join("\n"))
            }
            (TextOf::Pane, DiffTarget::Commit(_)) => {
                let commit = parse_commit(diff)?;
                let lines: Vec<String> = commit_rows(&commit, self)
                    .into_iter()
                    .map(|row| match row {
                        CommitRow::Folder(folder) => {
                            format!("{}{}/", "  ".repeat(folder.depth), folder.name)
                        }
                        CommitRow::File(row, ..) => format!(
                            "{}{} {}",
                            "  ".repeat(row.depth),
                            row.file.kind.letter(),
                            row.name
                        ),
                        CommitRow::Line(_, line, _) => line.to_owned(),
                        CommitRow::Note(note) => note.to_owned(),
                    })
                    .collect();
                Some(lines.join("\n"))
            }
            _ => None,
        }
    }
}

/// A file among the files of a commit, where it stands in their list.
pub struct CommitFile<'a> {
    pub file: &'a FileChange,
    /// How deep it sits in the tree; 0 in the flat list.
    pub depth: usize,
    /// What the row shows: its name in the tree, its path in the flat list.
    pub name: String,
}

/// A row under the header of a commit.
pub enum CommitRow<'a> {
    /// A folder of the tree of its files.
    Folder(TreeRow),
    /// A file, whether its diff is unfolded, and its lines added and taken
    /// away (a binary file has none).
    File(CommitFile<'a>, bool, Option<(u32, u32)>),
    /// A line of a file's diff; one the commit added or took away has
    /// the file's path and its place in the diff, by which it is picked.
    Line(LineKind, &'a str, Option<(&'a str, usize)>),
    Note(&'a str),
}

/// `G` is what only one front end keeps (egui's widget state, say).
pub struct App<G = ()> {
    pub config: Config,
    saved_config: Config,
    /// Set when the config file could not be read; saving is then disabled so a
    /// hand-edited file is never overwritten.
    pub config_error: Option<String>,
    /// When `config.toml` was last looked at for changes made outside.
    config_checked: Option<Instant>,
    paths: Option<Paths>,
    pub cards: Vec<Card>,
    /// Marks of all cards, also of the ones the filter hides.
    pub marked: BTreeSet<PathBuf>,
    /// The filter button the board is filtered by: only the cards that fit
    /// it are shown. Never `All`, which is `None`; not saved.
    pub status_filter: Option<MarkBy>,
    /// When the chips of all cards are read next.
    chips_due: Option<Instant>,
    /// Runs that push: the chips of their repositories are read when they
    /// end.
    push_runs: BTreeSet<u64>,
    /// Text of the filter field; not saved.
    pub filter: String,
    /// What the board is sorted by; not saved.
    pub sort: SortKey,
    /// The favorite whose repositories alone are shown, by its position in
    /// the config; not saved.
    pub active_favorite: Option<usize>,
    pub favorite_dialog: Option<FavoriteDialog>,
    pub repo_view: Option<RepoView>,
    engine: Engine,
    desktop: Arc<dyn Desktop>,
    /// Where files for other programs are written; removed on exit.
    pub scratch: PathBuf,
    events: Receiver<Event>,
    schedule: Schedule,
    /// The fetches of the last hour, and the pause of the automatic fetch.
    fetch_cap: FetchCap,
    applied_concurrency: usize,
    pub log: OutputLog,
    /// The last run the open output panel showed.
    output_seen: Option<u64>,
    pub history: History,
    pub vocab: Vocabulary,
    builtins: HashSet<String>,
    options_requested: HashSet<String>,
    commands_requested: bool,
    pub toasts: Vec<Toast>,
    /// The clock of the Kawaii theme's motion, in seconds; it runs only
    /// while the window has focus.
    pub kawaii_clock: f64,
    /// The bunnies and cats of the Kawaii theme.
    pub critters: Troupe,
    /// Bursts of confetti that are in the air: the card each comes out of
    /// and the clock time it started at.
    pub bursts: Vec<(PathBuf, f64)>,
    /// Seconds a change in a repository still keeps the Kawaii theme moving
    /// in a window without focus.
    kawaii_awake: f32,
    /// Cards that swing because they were just marked, with the clock time
    /// of the mark.
    wobbles: HashMap<PathBuf, f64>,
    pub confirm: Option<PendingRun>,
    /// The open teach box.
    pub teach: Option<TeachAsk>,
    /// Runs started from the repository view: the view is read again when
    /// each ends.
    view_runs: HashMap<u64, AfterRun>,
    /// The open commit dialog of the repository view.
    pub commit_dialog: Option<CommitDialog>,
    /// The open question which message a meld keeps.
    pub meld: Option<MeldAsk>,
    /// The open question how to pull, or where to publish.
    pub run_ask: Option<RunAsk>,
    /// The window's question for the message of a stash.
    pub stash_prompt: Option<StashPrompt>,
    /// The window's question for a branch's new name or a new remote.
    pub name_prompt: Option<NamePrompt>,
    /// The window's question for a new tag.
    pub tag_prompt: Option<TagPrompt>,
    /// The board picks the repositories a commit goes to.
    pub apply: Option<ApplyMode>,
    pub settings_open: bool,
    pub settings_page: SettingsPage,
    notify: Notify,
    /// Folder dialog running on its own thread; yields the picked folder.
    picker: Option<Receiver<Option<PathBuf>>>,
    /// File dialog for a sound, running on its own thread.
    sound_picker: Option<(Sound, Receiver<Option<PathBuf>>)>,
    /// When each sound last played.
    sound_played: HashMap<Sound, Instant>,
    /// For each sound, the file and volume its WAV in the scratch folder
    /// was made from.
    sound_made: HashMap<Sound, (Option<PathBuf>, u8)>,
    /// The missing player was reported already.
    player_missing_said: bool,
    /// The Kawaii theme's music while it plays.
    music: Option<Music>,
    /// A mouse button is down. A volume slider that is still dragged does
    /// not retune the music; the volume is taken when it is let go.
    pub pointer_held: bool,
    /// The music ended with an error; it is not started again until it was
    /// switched off once.
    music_failed: bool,
    /// Sounds and music never play: set by a front end that has no
    /// speakers of its own, such as the terminal over SSH.
    pub silent: bool,
    /// What only the front end that drives this app keeps.
    pub gui: G,
}

impl<G: Default> App<G> {
    /// `config` is the result of loading the config file.
    pub fn new(
        config: Result<Config, String>,
        paths: Option<Paths>,
        history: History,
        backend: Arc<dyn Backend>,
        desktop: Arc<dyn Desktop>,
        notify: Notify,
    ) -> Self {
        let (config, config_error) = match config {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(e)),
        };
        let (engine, events) = Engine::new(backend, config.effective_concurrency(), notify.clone());
        let mut cards: Vec<Card> = config.repos.iter().cloned().map(Card::new).collect();
        cards.sort_by(|a, b| board_order(&a.path, &b.path));
        Self {
            applied_concurrency: config.effective_concurrency(),
            saved_config: config.clone(),
            config,
            config_error,
            config_checked: None,
            paths,
            cards,
            marked: BTreeSet::new(),
            status_filter: None,
            chips_due: None,
            push_runs: BTreeSet::new(),
            filter: String::new(),
            sort: SortKey::default(),
            active_favorite: None,
            favorite_dialog: None,
            repo_view: None,
            engine,
            desktop,
            scratch: scratch_dir(),
            events,
            schedule: Schedule::default(),
            fetch_cap: FetchCap::default(),
            log: OutputLog::default(),
            output_seen: None,
            history,
            vocab: Vocabulary::default(),
            builtins: HashSet::new(),
            options_requested: HashSet::new(),
            commands_requested: false,
            toasts: Vec::new(),
            kawaii_clock: 0.0,
            critters: Troupe::default(),
            bursts: Vec::new(),
            kawaii_awake: 0.0,
            wobbles: HashMap::new(),
            confirm: None,
            teach: None,
            view_runs: HashMap::new(),
            commit_dialog: None,
            meld: None,
            run_ask: None,
            stash_prompt: None,
            name_prompt: None,
            tag_prompt: None,
            apply: None,
            settings_open: false,
            settings_page: SettingsPage::default(),
            notify,
            picker: None,
            sound_picker: None,
            sound_played: HashMap::new(),
            sound_made: HashMap::new(),
            player_missing_said: false,
            music: None,
            pointer_held: false,
            music_failed: false,
            silent: false,
            gui: G::default(),
        }
    }

    /// Run a (blocking) folder dialog on its own thread so the board keeps
    /// refreshing. Ignored while a dialog is already open.
    pub fn open_folder_picker<F>(&mut self, pick: F)
    where
        F: FnOnce() -> Option<PathBuf> + Send + 'static,
    {
        if self.picker.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let notify = self.notify.clone();
        std::thread::spawn(move || {
            let _ = tx.send(pick());
            notify();
        });
        self.picker = Some(rx);
    }

    /// The folder picked in the dialog, once it closed with a choice.
    pub fn take_picked_folder(&mut self) -> Option<PathBuf> {
        let result = self.picker.as_ref()?.try_recv();
        match result {
            Ok(folder) => {
                self.picker = None;
                folder
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.picker = None;
                None
            }
        }
    }

    /// Run a (blocking) file dialog for the user's own `sound` on its own
    /// thread. Ignored while one is open.
    pub fn open_sound_picker<F>(&mut self, sound: Sound, pick: F)
    where
        F: FnOnce() -> Option<PathBuf> + Send + 'static,
    {
        if self.sound_picker.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let notify = self.notify.clone();
        std::thread::spawn(move || {
            let _ = tx.send(pick());
            notify();
        });
        self.sound_picker = Some((sound, rx));
    }

    /// Take the file picked in the sound dialog, once it closed, as that
    /// sound's file.
    pub fn take_picked_sound(&mut self) {
        let Some((sound, rx)) = &self.sound_picker else {
            return;
        };
        let sound = *sound;
        match rx.try_recv() {
            Ok(file) => {
                self.sound_picker = None;
                if file.is_some() {
                    self.config.set_sound_file(sound, file);
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.sound_picker = None,
        }
    }

    pub fn music_plays(&self) -> bool {
        self.music.is_some()
    }

    /// The volume the playing music was last given.
    pub fn music_volume_playing(&self) -> Option<u8> {
        self.music.as_ref().map(Music::volume)
    }

    /// Start, stop or tune the music so it fits the settings: it plays in
    /// the Kawaii theme with music switched on, and nowhere else.
    pub fn sync_music(&mut self) {
        if self.silent || !(self.is_kawaii() && self.config.music) {
            self.music = None;
            self.music_failed = false;
            return;
        }
        let themes = styles_on(&STYLES, &self.config.music_off);
        match &self.music {
            Some(music) => {
                music.set_themes(&themes);
                if !self.pointer_held {
                    music.set_volume(self.config.music_volume);
                }
                if let Some(error) = music.take_error() {
                    self.music = None;
                    self.music_failed = true;
                    self.toast(format!("Cannot play music: {error}"));
                }
            }
            None if !self.music_failed => {
                let dir = self.scratch.clone();
                let write = Arc::new(move |wav: &[u8]| write_scratch_file(&dir, "music.wav", wav));
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(1, |d| d.as_nanos() as u64);
                let volume = self.config.music_volume;
                self.music = Some(Music::start(
                    self.desktop.clone(),
                    write,
                    volume,
                    themes,
                    seed,
                ));
            }
            None => {}
        }
    }

    /// The WAV of `sound` in the scratch folder, made again when the
    /// user's file or the volume changed. A file that cannot be read is
    /// said once and the app's own tone is used.
    fn sound_wav(&mut self, sound: Sound) -> std::io::Result<PathBuf> {
        let made_from = (
            self.config.sound_file(sound).cloned(),
            self.config.sound_volume,
        );
        let file = self.scratch.join(sound.file_name());
        if self.sound_made.get(&sound) == Some(&made_from) && file.exists() {
            return Ok(file);
        }
        let (samples, rate) = match made_from.0.as_deref().map(decode) {
            Some(Ok(decoded)) => (decoded.samples, decoded.rate),
            Some(Err(e)) => {
                let name = made_from.0.as_deref().map(title).unwrap_or_default();
                self.toast(format!("Cannot read {name}: {e}"));
                (sound.default_samples(), SAMPLE_RATE)
            }
            None => (sound.default_samples(), SAMPLE_RATE),
        };
        let wav = audio::wav_bytes(&samples, rate, made_from.1);
        let file = write_scratch_file(&self.scratch, sound.file_name(), wav)?;
        self.sound_made.insert(sound, made_from);
        Ok(file)
    }

    /// Play `sound` now (the play button in Settings, and news on a card).
    pub fn play_sound(&mut self, sound: Sound) {
        let played = self
            .sound_wav(sound)
            .and_then(|file| self.desktop.play(&file));
        if let Err(e) = played
            && !std::mem::replace(&mut self.player_missing_said, true)
        {
            self.toast(format!("Cannot play sounds: {e}"));
        }
    }

    /// News on a card at `now`: play each of `sounds` unless it played a
    /// moment ago. Nothing while sounds are switched off.
    pub fn sound_news(&mut self, sounds: &[Sound], now: Instant) {
        if self.silent || !self.config.sounds {
            return;
        }
        for &sound in sounds {
            let last = self.sound_played.get(&sound);
            let since = last.map(|last| now.saturating_duration_since(*last).as_secs_f64());
            if audio::may_play(since) {
                self.sound_played.insert(sound, now);
                self.play_sound(sound);
            }
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast {
            text: text.into(),
            until: Instant::now()
                .checked_add(TOAST_DURATION)
                .unwrap_or_else(Instant::now),
        });
    }

    fn sync_repos_to_config(&mut self) {
        self.config.repos = self.cards.iter().map(|c| c.path.clone()).collect();
    }

    /// The whole text behind `text`, as the menu's `Copy all` copies it;
    /// `None` when it is not there any more.
    pub fn text_of(&self, text: &TextOf) -> Option<String> {
        match text {
            TextOf::Message | TextOf::Pane => self.repo_view.as_ref()?.text_of(text),
            TextOf::Output(run, repo) => {
                let run = self.log.run(*run)?;
                let section = run.sections.iter().find(|s| &s.repo == repo)?;
                match &section.state {
                    SectionState::Done(out) => {
                        let parts = [out.stdout.trim_end(), out.stderr.trim_end()];
                        let parts: Vec<&str> =
                            parts.into_iter().filter(|part| !part.is_empty()).collect();
                        Some(parts.join("\n"))
                    }
                    SectionState::SpawnFailed(error) => Some(error.clone()),
                    SectionState::Queued | SectionState::Running => None,
                }
            }
        }
    }

    /// (+): add a repository, or every repository found below a folder.
    pub fn add_folder(&mut self, folder: &Path) {
        let found = scan(folder, self.config.scan_depth);
        if found.is_empty() {
            self.toast(format!("No git repository found in {}", folder.display()));
            return;
        }
        // Picking a hidden repository itself, not a folder above it, asks
        // for it by name: that unhides it.
        let picked_itself = found.len() == 1 && is_repo(folder);
        let (mut duplicates, mut hidden) = (0usize, 0usize);
        for path in found {
            if self.cards.iter().any(|c| c.path == path) {
                duplicates = duplicates.saturating_add(1);
            } else if self.config.hidden.contains(&path) && !picked_itself {
                hidden = hidden.saturating_add(1);
            } else {
                self.config.hidden.retain(|h| *h != path);
                self.put_on_board(path);
            }
        }
        self.sync_repos_to_config();
        if duplicates > 0 {
            self.toast(format!("{duplicates} already on board"));
        }
        if hidden > 0 {
            self.toast(format!("{hidden} hidden, left out (Settings unhides)"));
        }
    }

    /// A new card for `path`, in board order, probed at once.
    fn put_on_board(&mut self, path: PathBuf) {
        self.engine.poll(&path);
        self.cards.push(Card::new(path));
        self.cards.sort_by(|a, b| board_order(&a.path, &b.path));
    }

    /// Take the cards of `paths` off the board for good: nothing on disk
    /// changes, and favorites forget them.
    pub fn remove_cards(&mut self, paths: &[PathBuf]) {
        self.cards.retain(|c| !paths.contains(&c.path));
        self.marked.retain(|p| !paths.contains(p));
        forget(&mut self.config.favorites, paths);
        self.sync_repos_to_config();
    }

    /// Take the cards of `paths` off the board but remember them: a scan of
    /// their parent folder leaves them out, nothing runs on them, and they
    /// keep their favorites.
    pub fn hide_cards(&mut self, paths: &[PathBuf]) {
        self.cards.retain(|c| !paths.contains(&c.path));
        self.marked.retain(|p| !paths.contains(p));
        for path in paths {
            if !self.config.hidden.contains(path) {
                self.config.hidden.push(path.clone());
            }
        }
        self.config.hidden.sort();
        self.sync_repos_to_config();
    }

    /// Put a hidden repository back on the board.
    pub fn unhide(&mut self, path: &Path) {
        if !self.config.hidden.iter().any(|h| h == path) {
            return;
        }
        self.config.hidden.retain(|h| h != path);
        if !self.cards.iter().any(|c| c.path == path) {
            self.put_on_board(path.to_path_buf());
        }
        self.sync_repos_to_config();
    }

    pub fn unhide_all(&mut self) {
        for path in std::mem::take(&mut self.config.hidden) {
            if !self.cards.iter().any(|c| c.path == path) {
                self.put_on_board(path);
            }
        }
        self.sync_repos_to_config();
    }

    /// Open the read-only view of `repo` and read its lists. It opens on
    /// the changes of a repository that has some, else on its branches.
    pub fn open_repo_view(&mut self, repo: &Path) {
        let dirty = self
            .cards
            .iter()
            .find(|c| c.path == repo)
            .and_then(Card::snapshot)
            .is_some_and(|s| !s.status.counts.is_clean());
        let tab = RepoTab::opening(dirty);
        self.repo_view = Some(RepoView {
            repo: repo.to_path_buf(),
            tab,
            details: None,
            selected: None,
            kept: HashMap::new(),
            trail: Trail::new((tab, None)),
            closed: HashSet::new(),
            tree: self.config.file_tree,
            commit_closed: HashSet::new(),
            unfolded: HashMap::new(),
            picked_lines: None,
            graph: None,
            graph_open: HashSet::new(),
            with_old: false,
            branches: BranchesView::default(),
            more_commits: true,
            loading_commits: false,
            reveal: None,
            seek: None,
            diff: None,
            amend_wanted: false,
            rewrite_wanted: None,
            meld_wanted: None,
            amend_picking: false,
        });
        self.engine.load_details(repo.to_path_buf(), 0);
        if tab == RepoTab::Branches {
            self.engine.load_branches(repo.to_path_buf());
        }
    }

    pub fn close_repo_view(&mut self) {
        self.repo_view = None;
        self.meld = None;
        self.run_ask = None;
    }

    /// Read the lists of the open view again.
    pub fn refresh_repo_view(&mut self) {
        if let Some(view) = &self.repo_view {
            // As many commits as the list holds, so it does not shrink.
            let commits = view
                .details
                .as_ref()
                .and_then(|d| d.as_ref().ok())
                .map_or(0, |d| d.commits.len());
            self.engine.load_details(view.repo.clone(), commits);
            if view.graph.is_some() || view.tab == RepoTab::Graph {
                self.engine.load_graph(view.repo.clone(), view.with_old);
            }
            if view.branches.data.is_some() || view.tab == RepoTab::Branches {
                self.engine.load_branches(view.repo.clone());
            }
        }
    }

    /// **Refresh** in the repository view: its lists, and the chips of its
    /// card.
    pub fn refresh_repo_view_and_chips(&mut self) {
        self.refresh_repo_view();
        self.load_remote_tags();
        if let Some(repo) = self.repo_view.as_ref().map(|v| v.repo.clone()) {
            self.read_chips(&[repo]);
        }
    }

    /// What the chips of a card are read for: the host and repository of
    /// the remote the branch tracks (or `origin`) and the branch there.
    /// `None` without a branch, a remote on a code host, or a service
    /// switched on.
    fn chip_query(&self, card: &Card) -> Option<ChipQuery> {
        let (github, gitlab, bitbucket) = (
            self.config.chips_github,
            self.config.chips_gitlab,
            self.config.chips_bitbucket,
        );
        if !github && !gitlab && !bitbucket {
            return None;
        }
        let snap = card.snapshot()?;
        let remote = snap.remote()?;
        let (host, path) = host_and_path(&remote.url)?;
        let tracked = snap
            .status
            .tracking
            .as_deref()
            .and_then(|t| t.strip_prefix(remote.name.as_str()))
            .and_then(|t| t.strip_prefix('/'));
        let branch = match (&snap.status.head, tracked) {
            (_, Some(tracked)) => tracked.to_owned(),
            (Head::Branch(b), None) => b.clone(),
            _ => return None,
        };
        Some(ChipQuery {
            host,
            path,
            branch,
            github,
            gitlab,
            bitbucket,
        })
    }

    /// Read the chips of these cards again; a card with nothing to read
    /// them for loses its chips.
    fn read_chips(&mut self, repos: &[PathBuf]) {
        let mut load = Vec::new();
        for repo in repos {
            let query = self
                .cards
                .iter()
                .find(|c| &c.path == repo)
                .and_then(|c| self.chip_query(c));
            let Some(card) = self.card_mut(repo) else {
                continue;
            };
            if card.chips_for != query {
                // A merged pull request of another branch says nothing here.
                card.merged = None;
            }
            card.chips_for = query.clone();
            match query {
                Some(query) => load.push((repo.clone(), query)),
                None => card.chips.clear(),
            }
        }
        self.engine.load_chips(load);
    }

    /// A card was probed: its chips are read when they were never read for
    /// what it is on now (its first probe, another branch), or when a
    /// fetch brought news.
    fn chips_after_probe(&mut self, repo: &Path, fetched_news: bool) {
        let Some(card) = self.cards.iter().find(|c| c.path == repo) else {
            return;
        };
        if fetched_news || self.chip_query(card) != card.chips_for {
            self.read_chips(&[repo.to_path_buf()]);
        }
    }

    /// Show `place` in the open view: its tab, and its pick with the diff.
    /// A pick the lists no longer hold is left out.
    fn show_place(&mut self, (tab, target): Place) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        if let Some(old) = view.selected.take() {
            view.kept.insert(view.tab, old);
        }
        view.kept.remove(&tab);
        let held = target.filter(|t| view.holds(t));
        view.tab = tab;
        if tab == RepoTab::Graph && view.graph.is_none() {
            self.engine.load_graph(view.repo.clone(), view.with_old);
        }
        if tab == RepoTab::Branches && view.branches.data.is_none() {
            self.engine.load_branches(view.repo.clone());
        }
        view.selected = held.clone();
        view.amend_wanted = false;
        view.rewrite_wanted = None;
        view.reveal = None;
        view.seek = None;
        // Picking the commit to amend into is done in the Commits tab.
        view.amend_picking &= tab == RepoTab::Commits;
        view.diff = None;
        view.unfolded.clear();
        view.picked_lines = None;
        view.commit_closed.clear();
        if let Some(target) = held {
            self.engine.load_diff(view.repo.clone(), target);
        }
    }

    /// A click on a file or commit in the view: show its diff.
    pub fn select_in_repo_view(&mut self, target: DiffTarget) {
        if let Some(view) = &mut self.repo_view {
            let place = (view.tab, Some(target.clone()));
            view.trail.visit(place);
            view.selected = Some(target.clone());
            view.amend_wanted = false;
            view.rewrite_wanted = None;
            view.reveal = None;
            view.seek = None;
            view.diff = None;
            view.unfolded.clear();
            view.picked_lines = None;
            view.commit_closed.clear();
            self.engine.load_diff(view.repo.clone(), target);
        }
    }

    /// A click on a file of the picked commit: unfold its diff, or fold it.
    pub fn toggle_commit_file(&mut self, path: &str) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        let Some(DiffTarget::Commit(hash)) = &view.selected else {
            return;
        };
        if view.picked_lines.as_ref().is_some_and(|p| p.path == path) {
            view.picked_lines = None;
        }
        if view.unfolded.remove(path).is_some() {
            return;
        }
        view.unfolded.insert(path.to_owned(), None);
        let target = DiffTarget::CommitFile {
            hash: hash.clone(),
            path: path.to_owned(),
        };
        self.engine.load_diff(view.repo.clone(), target);
    }

    /// The commit list was scrolled to its end: read the next page, once.
    pub fn load_more_commits(&mut self) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        let Some(Ok(details)) = &view.details else {
            return;
        };
        if view.more_commits && !view.loading_commits {
            view.loading_commits = true;
            self.engine
                .load_log(view.repo.clone(), details.commits.len());
        }
    }

    /// A page of commits was read: it goes to the end of the list when it
    /// is the page that follows it.
    fn commits_loaded(
        &mut self,
        repo: &Path,
        skip: usize,
        result: Result<Vec<LogEntry>, String>,
        more: bool,
    ) {
        let Some(view) = self.repo_view.as_mut().filter(|v| v.repo == repo) else {
            return;
        };
        let Some(Ok(details)) = &mut view.details else {
            return;
        };
        if details.commits.len() != skip {
            return;
        }
        view.loading_commits = false;
        match result {
            Ok(page) => {
                details.commits.extend(page);
                view.more_commits = more;
            }
            Err(error) => {
                view.more_commits = false;
                self.toast(format!("Cannot read more commits: {error}"));
            }
        }
        self.seek_on();
    }

    /// The graph of the open view was read.
    fn graph_loaded(&mut self, repo: &Path, result: Result<GraphData, String>) {
        let Some(view) = self.repo_view.as_mut().filter(|v| v.repo == repo) else {
            return;
        };
        view.graph = Some(result);
        view.drop_what_is_gone();
        self.unfold_reveal();
    }

    /// A click on a folded run of the graph: show its commits.
    pub fn unfold_graph_run(&mut self, first: &str) {
        if let Some(view) = &mut self.repo_view {
            view.graph_open.insert(first.to_owned());
        }
    }

    /// A click on the line that counts the old remote branches left out of
    /// the graph: draw them too.
    pub fn show_old_branches(&mut self) {
        if let Some(view) = &mut self.repo_view
            && !view.with_old
        {
            view.with_old = true;
            self.engine.load_graph(view.repo.clone(), true);
        }
    }

    /// A click on a folder of the file tree: fold it, or unfold it.
    pub fn toggle_repo_folder(&mut self, path: &str) {
        if let Some(view) = &mut self.repo_view
            && !view.closed.remove(path)
        {
            view.closed.insert(path.to_owned());
        }
    }

    /// A click on a folder of the picked commit's file tree: fold it, or
    /// unfold it.
    pub fn toggle_commit_folder(&mut self, path: &str) {
        if let Some(view) = &mut self.repo_view
            && !view.commit_closed.remove(path)
        {
            view.commit_closed.insert(path.to_owned());
        }
    }

    /// The switch of the file lists: a tree of folders, or a flat list.
    /// The choice is a setting, saved with the others.
    pub fn toggle_file_tree(&mut self) {
        self.config.file_tree = !self.config.file_tree;
        if let Some(view) = &mut self.repo_view {
            view.tree = self.config.file_tree;
        }
    }

    /// The switch of the window's board: cards, or compact rows. The choice
    /// is a setting, saved with the others.
    pub fn toggle_compact(&mut self) {
        self.config.compact = !self.config.compact;
    }

    /// A click on a tab of the view: show it, with what was picked in it.
    pub fn switch_repo_tab(&mut self, tab: RepoTab) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        if view.tab == tab {
            return;
        }
        let place = (tab, view.kept.get(&tab).cloned());
        view.trail.visit(place.clone());
        self.show_place(place);
    }

    /// Back in the view: the place looked at before this one.
    pub fn repo_view_back(&mut self) {
        let place = self
            .repo_view
            .as_mut()
            .and_then(|v| v.trail.back().cloned());
        if let Some(place) = place {
            self.show_place(place);
        }
    }

    /// Forward in the view: the place Back was pressed on.
    pub fn repo_view_forward(&mut self) {
        let place = self
            .repo_view
            .as_mut()
            .and_then(|v| v.trail.forward().cloned());
        if let Some(place) = place {
            self.show_place(place);
        }
    }

    /// The lists of the open view were read. A selection the lists no
    /// longer hold goes; one they still hold gets its diff read again, and
    /// the old diff stays on screen until the new one is there.
    fn repo_view_loaded(&mut self, repo: &Path, result: Result<Details, String>) {
        let Some(view) = self.repo_view.as_mut().filter(|v| v.repo == repo) else {
            return;
        };
        view.details = Some(result);
        view.drop_what_is_gone();
        // A page asked for before this reload no longer fits the list, nor
        // does reading on for a parent.
        view.loading_commits = false;
        view.seek = None;
        if let Some(Ok(details)) = &view.details {
            let page = crate::domain::details::LOG_PAGE;
            view.more_commits = details.commits.len() >= page && details.commits.len() % page == 0;
        }
        if let Some(target) = view.selected.clone() {
            self.engine.load_diff(repo.to_path_buf(), target);
        }
    }

    /// A run started from the repository view ended, with git's error
    /// when it failed.
    fn after_view_run(&mut self, after: AfterRun, repo: &Path, error: Option<String>) {
        // git says why in the user's language: a failure while there are
        // local changes gets the offer too.
        let dirty = self
            .repo_view
            .as_ref()
            .and_then(|v| v.details.as_ref())
            .and_then(|d| d.as_ref().ok())
            .is_some_and(|d| !d.files.is_empty());
        let refused = error.as_deref().is_some_and(refused_for_changes);
        if let AfterRun::Checkout(way) = &after
            && error.is_some()
            && (refused || dirty)
        {
            let why = if refused {
                format!("Local changes stop the checkout of {}.", way.what)
            } else {
                format!(
                    "The checkout of {} failed while there are local changes.",
                    way.what
                )
            };
            let steps = vec![stash_before(&way.what), way.args.clone()];
            self.confirm = Some(PendingRun {
                command: steps_line(&steps),
                job: Job::Steps(steps),
                repos: vec![repo.to_path_buf()],
                ask: Some((STASH_AND_CHECK_OUT.to_owned(), stash_question(&why))),
                commit_after: false,
                pick_after: false,
                lesson: Some(Lesson::StashAndCheckout),
            });
        }
        // The same offer on the way back to main, which says itself when
        // local changes stopped its switch.
        if let AfterRun::Back(back) = &after
            && back.changes == LocalChanges::Stop
            && let Some(why) = error.as_deref().and_then(stopped_in)
        {
            let back = BackToMain {
                changes: LocalChanges::Stash,
                ..back.clone()
            };
            let main = self
                .cards
                .iter()
                .find(|card| card.path == repo)
                .and_then(Card::snapshot)
                .and_then(known_main);
            self.confirm = Some(PendingRun {
                command: back_line(main, &back),
                job: Job::BackToMain(back),
                repos: vec![repo.to_path_buf()],
                ask: Some((STASH_AND_CHECK_OUT.to_owned(), stash_question(why))),
                commit_after: false,
                pick_after: false,
                lesson: Some(Lesson::StashAndCheckout),
            });
        }
        if let AfterRun::Delete(name) = &after {
            self.after_delete(name, error.as_deref());
        }
        // The numbers Pull went by were old: the upstream moved meanwhile.
        if after == AfterRun::Pull
            && error.as_deref().is_some_and(both_moved)
            && self.repo_view.as_ref().is_some_and(|v| v.repo == repo)
        {
            self.ask_how_to_pull();
        }
        if matches!(after, AfterRun::Commit)
            && let Some(dialog) = &mut self.commit_dialog
        {
            dialog.running = None;
            match error {
                None => self.commit_dialog = None,
                Some(error) => dialog.error = Some(error),
            }
        }
        // What was done in the view shows in its lists, a remote's tags
        // too.
        if self.repo_view.as_ref().is_some_and(|v| v.repo == repo) {
            self.refresh_repo_view();
            self.load_remote_tags();
        }
    }

    pub fn is_kawaii(&self) -> bool {
        self.config.theme == Theme::Kawaii
    }

    /// A click on a card: mark it, or take the mark off. In the Kawaii theme
    /// a card that gets its mark swings.
    pub fn toggle_mark(&mut self, path: PathBuf) {
        if self.marked.remove(&path) {
            return;
        }
        if self.apply.as_ref().is_some_and(|a| a.source == path) {
            self.toast("The commit comes from this repository");
            return;
        }
        if self.is_kawaii() {
            self.wobbles.insert(path.clone(), self.kawaii_clock);
        }
        self.marked.insert(path);
    }

    /// One frame of the Kawaii theme's clock; `true` while it runs: with
    /// focus, and for a few seconds after a repository changed.
    pub fn advance_kawaii(&mut self, dt: f32, focused: bool) -> bool {
        if !self.is_kawaii() {
            self.wobbles.clear();
            self.critters = Troupe::default();
            self.bursts.clear();
            self.kawaii_awake = 0.0;
            return false;
        }
        let running = focused || self.kawaii_awake > 0.0;
        self.kawaii_clock = kawaii::advance(self.kawaii_clock, dt, running);
        self.kawaii_awake = kawaii::awake_after(self.kawaii_awake, dt, focused);
        let clock = self.kawaii_clock;
        self.wobbles
            .retain(|_, marked_at| kawaii::wobble(clock, *marked_at).is_some());
        self.bursts
            .retain(|(_, started)| kawaii::burst(clock, *started).is_some());
        running
    }

    /// Something on a card changed: the Kawaii theme moves for a while, also
    /// in a window without focus.
    fn wake_kawaii(&mut self) {
        if self.is_kawaii() {
            self.kawaii_awake = kawaii::WAKE_SECS;
            self.critters.stir(self.kawaii_clock);
        }
    }

    /// The paths of the cards the board shows, in its order.
    fn board_order(&self) -> Vec<PathBuf> {
        self.shown_cards().iter().map(|c| c.path.clone()).collect()
    }

    /// One frame of the critters: as many as the shown cards have, each on
    /// a shown card, now and then one hopping.
    pub fn tend_critters(&mut self) {
        if self.is_kawaii() {
            let shown = self.board_order();
            self.critters.sync(&shown, self.kawaii_clock);
            self.critters.tick(&shown, self.kawaii_clock);
        }
    }

    /// Tell the critters what happened on the card of `repo`.
    fn critter_news(&mut self, news: News, repo: &Path) {
        if self.is_kawaii() {
            let shown = self.board_order();
            self.critters.news(news, repo, &shown, self.kawaii_clock);
            self.kawaii_awake = kawaii::WAKE_SECS;
        }
    }

    /// A click on the critter at this position: it jumps, with a heart.
    pub fn pet_critter(&mut self, index: usize) {
        if self.is_kawaii() {
            self.critters.pet(index, self.kawaii_clock);
            self.kawaii_awake = kawaii::WAKE_SECS;
        }
    }

    /// How far the Kawaii theme moves the card at position `index` of the
    /// board right now: right and down, in points. Nothing in other themes.
    pub fn card_offset(&self, path: &Path, index: usize) -> (f32, f32) {
        if !self.is_kawaii() {
            return (0.0, 0.0);
        }
        let swing = self
            .wobbles
            .get(path)
            .and_then(|marked_at| kawaii::wobble(self.kawaii_clock, *marked_at));
        (swing.unwrap_or(0.0), kawaii::bob(self.kawaii_clock, index))
    }

    /// What a right click on the card of `clicked` acts on: that card, or,
    /// when it is marked, all marked cards the board shows.
    pub fn menu_targets(&self, clicked: &Path) -> Vec<PathBuf> {
        if self.marked.contains(clicked) {
            self.marked_repos()
        } else {
            vec![clicked.to_path_buf()]
        }
    }

    pub fn add_to_favorite(&mut self, index: usize, repos: &[PathBuf]) {
        if let Some(favorite) = self.config.favorites.get_mut(index) {
            favorite.add(repos);
        }
    }

    pub fn remove_from_favorite(&mut self, index: usize, repos: &[PathBuf]) {
        if let Some(favorite) = self.config.favorites.get_mut(index) {
            favorite.remove(repos);
        }
    }

    /// Open the dialog for a new favorite of `repos`.
    pub fn new_favorite(&mut self, repos: Vec<PathBuf>) {
        self.favorite_dialog = Some(FavoriteDialog {
            draft: FavoriteDraft::default(),
            editing: None,
            repos,
        });
    }

    /// Open the dialog that changes the favorite at `index`.
    pub fn edit_favorite(&mut self, index: usize) {
        if let Some(favorite) = self.config.favorites.get(index) {
            self.favorite_dialog = Some(FavoriteDialog {
                draft: FavoriteDraft::of(favorite),
                editing: Some(index),
                repos: Vec::new(),
            });
        }
    }

    /// Save of the favorite dialog; a draft without a name keeps it open.
    pub fn save_favorite(&mut self) {
        let Some(dialog) = self.favorite_dialog.take_if(|d| d.draft.is_valid()) else {
            return;
        };
        match dialog.editing {
            Some(index) => {
                if let Some(favorite) = self.config.favorites.get_mut(index) {
                    dialog.draft.apply(favorite);
                }
            }
            None => self
                .config
                .favorites
                .push(dialog.draft.create(dialog.repos)),
        }
    }

    /// Delete the favorite at `index`; its repositories stay on the board.
    pub fn delete_favorite(&mut self, index: usize) {
        if index < self.config.favorites.len() {
            self.config.favorites.remove(index);
            self.active_favorite = active_after_delete(self.active_favorite, index);
        }
    }

    /// A click on a favorite's button: show only its repositories, or all
    /// again when it was the active one.
    pub fn toggle_favorite(&mut self, index: usize) {
        self.active_favorite = (self.active_favorite != Some(index)).then_some(index);
    }

    /// Whether the board shows this card.
    pub fn shows(&self, card: &Card) -> bool {
        let fits = self.status_filter.is_none_or(|by| by.fits(card));
        fits && self.shows_besides_status(card)
    }

    /// The active favorite and the name filter leave the card on the board.
    fn shows_besides_status(&self, card: &Card) -> bool {
        let in_active = self
            .active_favorite
            .and_then(|i| self.config.favorites.get(i))
            .is_none_or(|f| f.contains(&card.path));
        in_active && matches_filter(&card.path, &self.filter)
    }

    /// The cards the board shows, in the order of the sort key. Everything that acts on
    /// "the marked cards" acts on the marked ones among these: a hidden card
    /// keeps its mark but is never run in, marked, unmarked or removed.
    pub fn shown_cards(&self) -> Vec<&Card> {
        let mut shown: Vec<&Card> = self.cards.iter().filter(|c| self.shows(c)).collect();
        // `cards` is in name order already.
        if self.sort != SortKey::Name {
            shown.sort_by(|a, b| compare(self.sort, a.sorted(), b.sorted()));
        }
        shown
    }

    fn shown_paths(&self) -> BTreeSet<PathBuf> {
        self.shown_cards().iter().map(|c| c.path.clone()).collect()
    }

    /// A click on a card's fetch error: its whole output for the clipboard;
    /// the error leaves the card until a fetch fails again.
    pub fn take_fetch_error(&mut self, path: &Path) -> Option<String> {
        let error = self.card_mut(path)?.fetch_error.take()?;
        Some(error.output)
    }

    fn mark_where(&mut self, keep: impl Fn(&Card) -> bool) {
        let shown = self.shown_paths();
        let picked: Vec<PathBuf> = self
            .shown_cards()
            .into_iter()
            .filter(|c| keep(c))
            .map(|c| c.path.clone())
            .collect();
        self.marked.retain(|p| !shown.contains(p));
        self.marked.extend(picked);
        // The repository a commit comes from takes no mark while it goes.
        if let Some(apply) = &self.apply {
            self.marked.remove(&apply.source);
        }
    }

    /// "Apply to repositories…" on a commit of the view: back to the
    /// board, where the repositories it goes to are marked.
    pub fn start_apply(&mut self, hash: &str) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let details = view.details.as_ref().and_then(|d| d.as_ref().ok());
        let listed = details.and_then(|d| {
            d.commits
                .iter()
                .find(|c| c.hash == hash)
                .map(|c| c.subject.clone())
                .or_else(|| {
                    d.reflog
                        .iter()
                        .find(|r| r.hash == hash)
                        .map(|r| r.message.clone())
                })
        });
        let drawn = match &view.graph {
            Some(Ok(graph)) => graph
                .commits
                .iter()
                .find(|c| c.hash == hash)
                .map(|c| c.subject.clone()),
            _ => None,
        };
        let subject = listed.or(drawn).unwrap_or_default();
        let short: String = hash.chars().take(7).collect();
        let source = view.repo.clone();
        self.marked.remove(&source);
        self.apply = Some(ApplyMode {
            source,
            hash: hash.to_owned(),
            title: format!("{short} {subject}").trim_end().to_owned(),
        });
        self.close_repo_view();
    }

    /// Apply in the bar: the commit goes to every marked repository, as a
    /// commit with its message and author; where it does not apply, the
    /// output panel says why.
    pub fn apply_to_marked(&mut self) {
        let Some(apply) = self.apply.clone() else {
            return;
        };
        let targets: Vec<PathBuf> = self
            .marked_repos()
            .into_iter()
            .filter(|r| *r != apply.source)
            .collect();
        if targets.is_empty() {
            self.toast("Mark the repositories the commit goes to");
            return;
        }
        self.apply = None;
        let short: String = apply.hash.chars().take(7).collect();
        let run = PendingRun {
            command: format!("am --3way {short} (from {})", title(&apply.source)),
            job: Job::Apply {
                source: apply.source.clone(),
                hash: apply.hash.clone(),
            },
            repos: targets,
            ask: None,
            commit_after: false,
            pick_after: false,
            lesson: Some(Lesson::Apply),
        };
        self.start(run, None);
    }

    /// Cancel in the bar: the commit goes nowhere.
    pub fn cancel_apply(&mut self) {
        self.apply = None;
    }

    /// A filter button: show only the cards that fit it, as they fit it
    /// now and later; `All` shows all. Like radio buttons, the same one
    /// again changes nothing. All but `All` mark the cards they show and
    /// unmark the ones they hide; `All` leaves the marks alone.
    pub fn filter_by(&mut self, by: MarkBy) {
        if self.filtered_by() == by {
            return;
        }
        self.status_filter = (by != MarkBy::All).then_some(by);
        if by != MarkBy::All {
            let hidden: BTreeSet<PathBuf> = self
                .cards
                .iter()
                .filter(|c| !by.fits(c))
                .map(|c| c.path.clone())
                .collect();
            self.marked.retain(|p| !hidden.contains(p));
            self.mark_where(|_| true);
        }
    }

    /// A card's status changed under a dirty, behind or ahead filter: one
    /// that came onto the board is marked, one that left it is unmarked.
    fn follow_filter(&mut self, repo: &Path, fitted: bool) {
        let Some(by) = self.status_filter else {
            return;
        };
        let Some(card) = self.cards.iter().find(|c| c.path == repo) else {
            return;
        };
        let fits = by.fits(card);
        let shown = self.shows(card);
        let source = self.apply.as_ref().is_some_and(|a| a.source == repo);
        if fits && !fitted && shown && !source {
            self.marked.insert(repo.to_path_buf());
        } else if fitted && !fits {
            self.marked.remove(repo);
        }
    }

    /// The filter button that is pressed: `All` when nothing filters.
    pub fn filtered_by(&self) -> MarkBy {
        self.status_filter.unwrap_or(MarkBy::All)
    }

    /// How many cards a filter button would show: the ones the favorite
    /// and the name filter leave that fit it.
    pub fn filter_count(&self, by: MarkBy) -> usize {
        self.cards
            .iter()
            .filter(|c| self.shows_besides_status(c) && by.fits(c))
            .count()
    }

    /// A mark button: mark the shown cards that fit it and unmark the
    /// other shown ones, or with `opposite` (a right click, Alt with the
    /// key) the other way round, so the opposite of `All` marks none.
    pub fn press_mark(&mut self, by: MarkBy, opposite: bool) {
        self.mark_where(|card| by.fits(card) != opposite);
    }

    /// The marked repositories the board shows, in board order.
    pub fn marked_repos(&self) -> Vec<PathBuf> {
        self.shown_cards()
            .into_iter()
            .filter(|c| self.marked.contains(&c.path))
            .map(|c| c.path.clone())
            .collect()
    }

    pub fn is_busy(&self, repo: &Path) -> bool {
        self.engine.is_busy(repo)
    }

    /// Run `git <command>` in `repos`, or the shell line after a leading `!`.
    /// Shell lines always wait for confirmation, destructive git commands when
    /// they run in more than one repo.
    pub fn start_run(&mut self, command: &str, repos: Vec<PathBuf>) {
        let command = strip_git_prefix(command.trim()).trim();
        if repos.is_empty() || command.is_empty() {
            return;
        }
        if let Some(line) = shell_line(command) {
            if !line.is_empty() {
                self.confirm = Some(PendingRun {
                    command: command.to_owned(),
                    job: Job::Shell(line.to_owned()),
                    repos,
                    ask: None,
                    commit_after: false,
                    pick_after: false,
                    lesson: None,
                });
            }
            return;
        }
        let args = match shell_words::split(command) {
            Ok(args) => args,
            Err(e) => {
                self.toast(format!("Cannot parse command: {e}"));
                return;
            }
        };
        let destructive = repos.len() > 1 && is_destructive(&args);
        let pending = PendingRun {
            command: command.to_owned(),
            job: Job::Git(args),
            repos,
            ask: None,
            commit_after: false,
            pick_after: false,
            lesson: None,
        };
        if destructive {
            self.confirm = Some(pending);
        } else {
            self.execute(pending);
        }
    }

    fn execute(&mut self, run: PendingRun) -> u64 {
        let id = self.log.start(&run.command, &run.repos);
        if matches!(&run.job, Job::Git(args) if args.first().is_some_and(|a| a == "push")) {
            self.push_runs.insert(id);
        }
        for repo in &run.repos {
            self.run_command(id, repo, run.job.clone());
        }
        // A command in the repository of the open view, a card button
        // there, shows in its lists like what was picked in the view.
        let in_view = self
            .repo_view
            .as_ref()
            .is_some_and(|view| run.repos.as_slice() == std::slice::from_ref(&view.repo));
        if run.ask.is_some() || in_view {
            self.view_runs.insert(id, AfterRun::Refresh);
        }
        if run.commit_after {
            self.open_commit_dialog();
        }
        if run.pick_after {
            self.pick_amend_target();
        }
        id
    }

    /// Run `run` and note what follows when it ends: the commit dialog
    /// then shows it running.
    fn launch(&mut self, run: PendingRun, after: Option<AfterRun>) -> u64 {
        let id = self.execute(run);
        if let Some(after) = after {
            if after == AfterRun::Commit
                && let Some(dialog) = &mut self.commit_dialog
            {
                dialog.running = Some(id);
                dialog.error = None;
            }
            self.view_runs.insert(id, after);
        }
        id
    }

    /// Whether teach mode shows the teach box of `lesson` first.
    fn teaches(&self, lesson: Lesson) -> bool {
        self.config.teach && !self.config.taught.contains(lesson.id())
    }

    /// Start a built-in action: it runs, or in teach mode its teach box
    /// opens first when it was not seen yet. The id of the run when it
    /// runs.
    fn start(&mut self, run: PendingRun, after: Option<AfterRun>) -> Option<u64> {
        self.start_all(vec![(run, after)])
    }

    /// Start the runs of one action, which may be in several
    /// repositories: one teach box for them all, which shows the commands
    /// of the first. The id of the first run when they run.
    fn start_all(&mut self, runs: Vec<(PendingRun, Option<AfterRun>)>) -> Option<u64> {
        let first = runs.first().map(|(run, _)| run);
        if let Some((lesson, first)) =
            first.and_then(|run| run.lesson.filter(|l| self.teaches(*l)).map(|l| (l, run)))
        {
            let commands = self
                .taught_steps(first)
                .iter()
                .map(|args| (teach::line(args), teach::explain(args)))
                .collect();
            let repos = runs
                .iter()
                .flat_map(|(run, _)| run.repos.iter().cloned())
                .collect();
            self.teach = Some(TeachAsk {
                lesson,
                commands,
                repos,
                runs,
            });
            return None;
        }
        let mut ids = Vec::new();
        for (run, after) in runs {
            ids.push(self.launch(run, after));
        }
        ids.first().copied()
    }

    /// The git commands `run` is made of, as its teach box lists them.
    fn taught_steps(&self, run: &PendingRun) -> Vec<Vec<String>> {
        match &run.job {
            Job::Git(args) => vec![args.clone()],
            Job::Steps(steps) => steps.clone(),
            Job::Shell(_) => Vec::new(),
            Job::Apply { hash, .. } => teach::apply_steps(hash),
            Job::Meld { hash, file } => teach::meld_steps(hash, file),
            Job::BackToMain(back) => {
                let main = run
                    .repos
                    .first()
                    .and_then(|repo| self.cards.iter().find(|card| &card.path == repo))
                    .and_then(Card::snapshot)
                    .and_then(known_main);
                teach::back_steps(main, back)
            }
        }
    }

    /// Run in the teach box: the action is seen, which is saved, and runs.
    pub fn teach_run(&mut self) {
        let Some(ask) = self.teach.take() else {
            return;
        };
        self.config.taught.insert(ask.lesson.id().to_owned());
        self.persist();
        for (run, after) in ask.runs {
            self.launch(run, after);
        }
    }

    /// Cancel or Esc in the teach box: nothing runs, and the box comes
    /// again next time.
    pub fn cancel_teach(&mut self) {
        self.teach = None;
    }

    /// "Show all again" in Settings: every teach box comes once more.
    pub fn teach_again(&mut self) {
        self.config.taught.clear();
    }

    /// A menu entry of a card that runs `command` (git arguments) in
    /// `repo`: a switch to a branch or tag, a new branch, a remote to
    /// track. Unlike a typed line it is a built-in action.
    pub fn run_entry(&mut self, command: &str, repo: PathBuf) {
        let args = match shell_words::split(command) {
            Ok(args) => args,
            Err(e) => {
                self.toast(format!("Cannot parse command: {e}"));
                return;
            }
        };
        let lesson = Lesson::of_entry(&args);
        self.start(git_run(repo, args, lesson), None);
    }

    /// Run `git <args>` in the repository of the open view, in the output
    /// panel like a card button. The view is read again when it ends.
    fn run_git_in_view(
        &mut self,
        args: Vec<String>,
        lesson: Lesson,
        after: Option<AfterRun>,
    ) -> Option<u64> {
        let repo = self.repo_view.as_ref()?.repo.clone();
        self.start(git_run(repo, args, Some(lesson)), after)
    }

    /// The question which of `remotes` the branch of `repo` is published
    /// on.
    fn ask_where_to_publish(&mut self, repo: PathBuf, branch: &str, remotes: Vec<String>) {
        self.run_ask = Some(RunAsk {
            repo,
            title: publish_title(branch),
            choices: remotes
                .into_iter()
                .map(|remote| {
                    let args = publish_args(&remote);
                    (remote, args)
                })
                .collect(),
            selected: 0,
        });
    }

    /// Publish the checked-out branch of `repo`, which has no upstream:
    /// push it and set its upstream, on `origin` or the only remote. With
    /// several remotes and no `origin` the remote is asked for. Nothing
    /// happens where Push would not publish.
    pub fn publish(&mut self, repo: &Path) {
        let Some(snapshot) = self
            .cards
            .iter()
            .find(|card| card.path == repo)
            .and_then(Card::snapshot)
        else {
            return;
        };
        match push_way(snapshot) {
            Push::Publish(remote) => {
                let run = git_run(
                    repo.to_path_buf(),
                    publish_args(&remote),
                    Some(Lesson::Publish),
                );
                self.start(run, None);
            }
            Push::AskRemote(remotes) => {
                let branch = match &snapshot.status.head {
                    Head::Branch(name) | Head::Unborn(name) => name.clone(),
                    Head::Detached(_) => String::new(),
                };
                self.ask_where_to_publish(repo.to_path_buf(), &branch, remotes);
            }
            Push::Plain | Push::Force { .. } | Push::No(_) => {}
        }
    }

    /// Take `repo` back to its main branch from a branch whose upstream is
    /// gone: switch to it, pull, and delete the branch that was left when
    /// git sees it as merged. It runs in the output panel like a card
    /// button, in that one repository. `changes` says what happens when
    /// local changes stop the switch: with `Stop` the offer to stash them
    /// follows. Nothing happens where the way back is not offered.
    pub fn back_to_main(&mut self, repo: &Path, changes: LocalChanges) -> Option<u64> {
        let (run, after) = self.back_run(repo, changes)?;
        self.start(run, Some(after))
    }

    /// The way back to main of `repo`, and what follows when it ends.
    fn back_run(&self, repo: &Path, changes: LocalChanges) -> Option<(PendingRun, AfterRun)> {
        let card = self.cards.iter().find(|card| card.path == repo)?;
        let snapshot = card.snapshot()?;
        let back = way_back(snapshot, card.merged.as_ref(), changes)?;
        let run = PendingRun {
            command: back_line(known_main(snapshot), &back),
            job: Job::BackToMain(back.clone()),
            repos: vec![repo.to_path_buf()],
            ask: None,
            commit_after: false,
            pick_after: false,
            lesson: Some(Lesson::BackToMain),
        };
        Some((run, AfterRun::Back(back)))
    }

    /// Fetch in the repository view: all remotes, as the background fetch.
    pub fn fetch_in_view(&mut self) {
        let args = FETCH_ARGS.iter().map(|a| (*a).to_owned()).collect();
        self.run_git_in_view(args, Lesson::Fetch, None);
    }

    /// What Pull does in the repository of the open view.
    pub fn view_pull(&self) -> Pull {
        self.view_snapshot().map_or(Pull::No(NOT_READ), pull_way)
    }

    /// What Push does in the repository of the open view.
    pub fn view_push(&self) -> Push {
        self.view_snapshot().map_or(Push::No(NOT_READ), push_way)
    }

    /// Pull in the repository view: a fast-forward. When the branch and
    /// its upstream both moved, the question how.
    pub fn pull_in_view(&mut self) {
        match self.view_pull() {
            Pull::FastForward => {
                self.run_git_in_view(pull_args(), Lesson::Pull, Some(AfterRun::Pull));
            }
            Pull::Ask => self.ask_how_to_pull(),
            Pull::No(why) => self.toast(why),
        }
    }

    fn ask_how_to_pull(&mut self) {
        let Some(repo) = self.repo_view.as_ref().map(|view| view.repo.clone()) else {
            return;
        };
        self.run_ask = Some(RunAsk {
            repo,
            title: RECONCILE_TITLE.to_owned(),
            choices: Reconcile::ALL
                .into_iter()
                .map(|way| (way.label().to_owned(), way.args()))
                .collect(),
            selected: 0,
        });
    }

    /// Push in the repository view. A branch that parted from its upstream
    /// is pushed by force, after asking; one without upstream is published.
    pub fn push_in_view(&mut self) {
        let Some(snapshot) = self.view_snapshot() else {
            self.toast(NOT_READ);
            return;
        };
        let branch = match &snapshot.status.head {
            Head::Branch(name) | Head::Unborn(name) => name.clone(),
            Head::Detached(_) => String::new(),
        };
        let upstream = snapshot.status.tracking.clone();
        match push_way(snapshot) {
            Push::Plain => {
                self.run_git_in_view(push_args(), Lesson::Push, None);
            }
            Push::Force { behind } => {
                let Some(repo) = self.repo_view.as_ref().map(|view| view.repo.clone()) else {
                    return;
                };
                let upstream = upstream.unwrap_or_else(|| "its upstream".to_owned());
                let args = force_push_args();
                self.confirm = Some(PendingRun {
                    command: shell_words::join(&args),
                    job: Job::Git(args),
                    repos: vec![repo],
                    ask: Some(force_push_question(&branch, &upstream, behind)),
                    commit_after: false,
                    pick_after: false,
                    lesson: Some(Lesson::ForcePush),
                });
            }
            Push::Publish(remote) => {
                self.run_git_in_view(publish_args(&remote), Lesson::Publish, None);
            }
            Push::AskRemote(remotes) => {
                if let Some(repo) = self.repo_view.as_ref().map(|view| view.repo.clone()) {
                    self.ask_where_to_publish(repo, &branch, remotes);
                }
            }
            Push::No(why) => self.toast(why),
        }
    }

    /// An entry of the open question was picked: its command runs.
    pub fn answer_run_ask(&mut self, index: usize) {
        let Some(ask) = self.run_ask.take() else {
            return;
        };
        if let Some((_, args)) = ask.choices.into_iter().nth(index) {
            let lesson = Lesson::of_entry(&args);
            self.start(git_run(ask.repo, args, lesson), None);
        }
    }

    /// Cancel or Esc in the open question: nothing runs.
    pub fn cancel_run_ask(&mut self) {
        self.run_ask = None;
    }

    /// Run `steps` (git arguments, one command after the other) in the
    /// repository of the open view, in the output panel like any command.
    /// The view is read again when they end.
    /// `lesson` is the built-in action they are; `after` what follows
    /// when they end.
    fn run_in_view(
        &mut self,
        steps: Vec<Vec<String>>,
        lesson: Lesson,
        after: AfterRun,
    ) -> Option<u64> {
        let repo = self.repo_view.as_ref()?.repo.clone();
        let run = PendingRun {
            command: steps_line(&steps),
            job: Job::Steps(steps),
            repos: vec![repo],
            ask: None,
            commit_after: false,
            pick_after: false,
            lesson: Some(lesson),
        };
        self.start(run, Some(after))
    }

    /// Commit in the Files tab: the commit dialog when something is
    /// staged; with nothing staged first the offer to stage everything.
    pub fn start_commit(&mut self) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let Some(Ok(details)) = &view.details else {
            return;
        };
        if details.states.values().any(|s| s.staged()) {
            self.open_commit_dialog();
            return;
        }
        let count = details.files.len();
        if count == 0 {
            self.toast("Nothing to commit: the working tree is clean");
            return;
        }
        let files = if count == 1 {
            "the 1 changed file".to_owned()
        } else {
            format!("all {count} changed files")
        };
        self.confirm = Some(PendingRun {
            command: "add --all".to_owned(),
            job: Job::Steps(vec![vec!["add".to_owned(), "--all".to_owned()]]),
            repos: vec![view.repo.clone()],
            ask: Some((
                "Nothing staged".to_owned(),
                format!("Nothing is staged. Stage {files} (git add -A) and commit?"),
            )),
            commit_after: true,
            pick_after: false,
            lesson: Some(Lesson::StageAll),
        });
    }

    /// The commit dialog, with the ticket key of the branch or the last
    /// commit written in.
    fn open_commit_dialog(&mut self) {
        let details = self
            .repo_view
            .as_ref()
            .and_then(|v| v.details.as_ref())
            .and_then(|d| d.as_ref().ok());
        let branch = details
            .and_then(|d| d.branches.iter().find(|b| b.current))
            .map(|b| b.name.as_str());
        let last = details
            .and_then(|d| d.commits.first())
            .map(|c| c.subject.as_str());
        let text = crate::domain::commit_message::from_template(
            &self.config.commit_id_pattern,
            &self.config.commit_template,
            branch,
        )
        .unwrap_or_else(|| prefill(branch, last));
        self.commit_dialog = Some(CommitDialog {
            text,
            ..CommitDialog::default()
        });
        if let Some(view) = &self.repo_view {
            self.engine.load_commit_messages(view.repo.clone());
        }
    }

    /// Shift+Up (`back`) or Shift+Down in the commit box: the box gets an
    /// earlier message, or what was typed back. `false` when nothing
    /// changed.
    pub fn commit_history(&mut self, back: bool) -> bool {
        let Some(dialog) = &mut self.commit_dialog else {
            return false;
        };
        if dialog.running.is_some() {
            return false;
        }
        let next = if back {
            dialog.history.back(&dialog.text)
        } else {
            dialog.history.forward()
        };
        match next {
            Some(text) => {
                dialog.text = text;
                true
            }
            None => false,
        }
    }

    /// The newest commit of the Commits tab, when it can be amended: a
    /// branch is checked out and no rebase or merge is in progress.
    pub fn amendable(&self) -> Option<&str> {
        let view = self.repo_view.as_ref()?;
        if !commit_menu_tab(view.tab) {
            return None;
        }
        let Some(Ok(details)) = &view.details else {
            return None;
        };
        let snapshot = self.view_snapshot()?;
        if !can_rewrite(&snapshot.status.head, snapshot.state) {
            return None;
        }
        details.commits.first().map(|c| c.hash.as_str())
    }

    /// What the card of the open view's repository last read.
    fn view_snapshot(&self) -> Option<&Snapshot> {
        let repo = &self.repo_view.as_ref()?.repo;
        self.cards.iter().find(|c| &c.path == repo)?.snapshot()
    }

    /// "Amend…" on the newest commit: the commit box with its message.
    /// The whole message is that of the picked commit, so the commit is
    /// picked first and the box opens when it was read.
    pub fn start_amend(&mut self) {
        let Some(hash) = self.amendable() else {
            return;
        };
        let target = DiffTarget::Commit(hash.to_owned());
        if self.repo_view.as_ref().and_then(|v| v.selected.as_ref()) != Some(&target) {
            self.select_in_repo_view(target);
        }
        if let Some(view) = &mut self.repo_view {
            view.amend_wanted = true;
        }
        self.amend_when_read();
    }

    /// The picked commit was read: open the commit box on it when an amend
    /// waits for that.
    fn amend_when_read(&mut self) {
        let Some(view) = self.repo_view.as_mut().filter(|v| v.amend_wanted) else {
            return;
        };
        let message = match &view.diff {
            None => return,
            Some(Ok(raw)) => parse_commit(raw).map(|c| c.message),
            Some(Err(_)) => None,
        };
        view.amend_wanted = false;
        let Some(text) = message else {
            self.toast("Cannot amend: the last commit cannot be read");
            return;
        };
        let warning = self
            .view_snapshot()
            .filter(|s| on_upstream(s.status.upstream, 0))
            .map(|s| upstream_warning(s.status.tracking.as_deref(), "amending"));
        self.commit_dialog = Some(CommitDialog {
            text,
            amend: true,
            warning,
            ..CommitDialog::default()
        });
    }

    /// Send the message of the commit dialog: `git commit` with it, in the
    /// output panel. The dialog closes when the commit is made and shows
    /// git's error when it is not.
    pub fn send_commit(&mut self) {
        let Some(dialog) = &self.commit_dialog else {
            return;
        };
        if dialog.running.is_some() {
            return;
        }
        let (amend, reword) = (dialog.amend, dialog.reword.clone());
        let meld = dialog.meld.clone();
        let mut message = finish(&dialog.text);
        if message.is_empty() {
            self.set_commit_error("Write a message first.");
            return;
        }
        if let Some((hash, parent)) = meld {
            // A try that left a rebase stopped is not sent again.
            let run = if self.meld_into(&hash).is_some_and(|p| p.hash == parent) {
                self.run_meld(&hash, &message, AfterRun::Commit)
            } else {
                Err("These commits cannot be melded now.".to_owned())
            };
            match run {
                Ok(_) => {
                    if let Some(dialog) = &mut self.commit_dialog {
                        dialog.error = None;
                    }
                }
                Err(error) => self.set_commit_error(&error),
            }
            return;
        }
        // Where the reworded commit is: (the newest, the first). A try
        // that left a rebase stopped is not sent again.
        let place = match &reword {
            None => None,
            Some(hash) => match self.reword_place(hash) {
                Some(place) => Some((hash.as_str(), place)),
                None => {
                    self.set_commit_error("This commit cannot be reworded now.");
                    return;
                }
            },
        };
        if let Some((hash, (false, _))) = place {
            message = reword_note(hash, &message);
        }
        let file = match write_scratch_file(&self.scratch, "commit-message.txt", &message) {
            Ok(file) => file,
            Err(e) => {
                self.set_commit_error(&format!("Cannot write the message: {e}"));
                return;
            }
        };
        let file = file.to_string_lossy();
        let (steps, lesson) = match place {
            Some((hash, (newest, root))) => {
                (reword_steps(hash, &file, newest, root), Lesson::Reword)
            }
            None if amend => (vec![commit_args(&file, true)], Lesson::Amend),
            None => (vec![commit_args(&file, false)], Lesson::Commit),
        };
        // The dialog shows the commit running once it runs, which in
        // teach mode is after the teach box.
        self.run_in_view(steps, lesson, AfterRun::Commit);
        if let Some(dialog) = &mut self.commit_dialog {
            dialog.error = None;
        }
    }

    fn set_commit_error(&mut self, error: &str) {
        if let Some(dialog) = &mut self.commit_dialog {
            dialog.error = Some(error.to_owned());
        }
    }

    /// Esc in the commit dialog: it closes, unless the commit is running.
    pub fn cancel_commit(&mut self) {
        if self
            .commit_dialog
            .as_ref()
            .is_some_and(|d| d.running.is_none())
        {
            self.commit_dialog = None;
        }
    }

    /// Stage, unstage or discard the file or the folder (its path ends
    /// with `/`) at `path` in the Files tab. Discarding asks first.
    pub fn file_act(&mut self, act: FileAct, path: &str) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let Some(Ok(details)) = &view.details else {
            return;
        };
        let files = files_of(&details.files, path);
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        let steps = file_steps(act, &states_of(&files, &details.states), &paths);
        if steps.is_empty() {
            let what = act.label().to_lowercase();
            self.toast(format!("Nothing to {what} in {path}"));
            return;
        }
        if act.discards() {
            let count = match paths.len() {
                1 => "1 file".to_owned(),
                n => format!("{n} files"),
            };
            let what = match act {
                FileAct::DiscardUnstaged => "the unstaged changes",
                _ => "all changes",
            };
            let question = format!("Discard {what} of {path} ({count})? This cannot be undone.");
            self.confirm = Some(PendingRun {
                command: steps_line(&steps),
                job: Job::Steps(steps),
                repos: vec![view.repo.clone()],
                ask: Some((act.label().to_owned(), question)),
                commit_after: false,
                pick_after: false,
                lesson: Some(file_lesson(act)),
            });
            return;
        }
        self.run_in_view(steps, file_lesson(act), AfterRun::Refresh);
    }

    /// The picked file of the Files tab and the diff of `section` of it,
    /// when it is read.
    fn section_of(&self, section: Section) -> Option<(String, String)> {
        let view = self.repo_view.as_ref()?;
        let Some(DiffTarget::File(file)) = &view.selected else {
            return None;
        };
        let Some(Ok(diff)) = &view.diff else {
            return None;
        };
        Some((file.path.clone(), section_diff(diff, section).to_owned()))
    }

    /// Stage, unstage or discard the `lines` (places in the diff of the
    /// act's section) of the picked file in the Files tab
    /// ([mgit-1091](https://github.com/paxel/multigit/issues/176)): a patch
    /// of them goes through `git apply`. Lines that are no change are left
    /// out; a diff the pane shows cut is refused, as is one with no lines
    /// to pick (a binary file, a conflict). Discarding asks first.
    pub fn lines_act(&mut self, act: LinesAct, lines: &BTreeSet<usize>) {
        let Some((path, diff)) = self.section_of(act.section()) else {
            return;
        };
        let what = act.label(false).to_lowercase();
        if was_cut(&diff) {
            self.toast(format!(
                "The diff of {path} is too long to {what}; use the file's row in the list."
            ));
            return;
        }
        let changed: BTreeSet<usize> = changed_lines(&diff)
            .into_iter()
            .filter(|at| lines.contains(at))
            .collect();
        let Some(patch) = act.patch(&path, &diff, &changed) else {
            self.toast(format!("No changed line of {path} to {what}"));
            return;
        };
        let name = format!("{}.patch", what.replace(' ', "-"));
        let file = match write_scratch_file(&self.scratch, &name, &patch) {
            Ok(file) => file,
            Err(e) => {
                self.toast(format!("Cannot write the patch: {e}"));
                return;
            }
        };
        let steps = act.steps(&file.to_string_lossy());
        if let Some(view) = &mut self.repo_view {
            view.picked_lines = None;
        }
        if act == LinesAct::Discard {
            let Some(repo) = self.repo_view.as_ref().map(|v| v.repo.clone()) else {
                return;
            };
            let count = match changed.len() {
                1 => "1 changed line".to_owned(),
                n => format!("{n} changed lines"),
            };
            let question = format!("Discard {count} of {path}? This cannot be undone.");
            self.confirm = Some(PendingRun {
                command: steps_line(&steps),
                job: Job::Steps(steps),
                repos: vec![repo],
                ask: Some((act.label(false).to_owned(), question)),
                commit_after: false,
                pick_after: false,
                lesson: Some(lines_lesson(act)),
            });
            return;
        }
        self.run_in_view(steps, lines_lesson(act), AfterRun::Refresh);
    }

    /// [`App::lines_act`] on the hunk of the act's section that holds the
    /// line at `at`.
    pub fn hunk_act(&mut self, act: LinesAct, at: usize) {
        let Some((_, diff)) = self.section_of(act.section()) else {
            return;
        };
        let lines: BTreeSet<usize> = hunk_lines(&diff, at).into_iter().collect();
        if lines.is_empty() {
            self.toast("No hunk here");
            return;
        }
        self.lines_act(act, &lines);
    }

    /// Pick the line at `at` of `section` of the picked file in the Files
    /// tab; with `extend` the lines from where the picking started to it.
    /// A click on the one picked line takes it off again. Only changed
    /// lines are picked.
    pub fn pick_section_line(&mut self, section: Section, at: usize, extend: bool) {
        let Some((path, diff)) = self.section_of(section) else {
            return;
        };
        let changed = changed_lines(&diff);
        if !changed.contains(&at) {
            return;
        }
        let Some(view) = &mut self.repo_view else {
            return;
        };
        let picked = view
            .picked_lines
            .as_ref()
            .filter(|p| p.path == path && p.section == Some(section));
        let next = match picked {
            Some(picked) if extend => {
                let (from, to) = (picked.anchor.min(at), picked.anchor.max(at));
                Some(PickedLines {
                    path,
                    section: Some(section),
                    lines: changed
                        .into_iter()
                        .filter(|line| (from..=to).contains(line))
                        .collect(),
                    anchor: picked.anchor,
                })
            }
            Some(picked) if picked.lines.len() == 1 && picked.lines.contains(&at) => None,
            _ => Some(PickedLines {
                path,
                section: Some(section),
                lines: BTreeSet::from([at]),
                anchor: at,
            }),
        };
        view.picked_lines = next;
    }

    /// The ways to check out the commit `hash` of the Graph tab: its
    /// branches, then the commit itself.
    pub fn checkouts_of(&self, hash: &str) -> Vec<Checkout> {
        let Some(view) = &self.repo_view else {
            return Vec::new();
        };
        let Some(Ok(graph)) = &view.graph else {
            return Vec::new();
        };
        let head = view
            .details
            .as_ref()
            .and_then(|d| d.as_ref().ok())
            .and_then(|d| d.branches.iter().find(|b| b.current))
            .map(|b| b.name.as_str());
        checkouts(&graph.refs, hash, head)
    }

    /// Check out a branch or a commit from the Graph tab. When local
    /// changes stop it, the offer to stash them first follows.
    pub fn check_out(&mut self, way: Checkout) {
        let steps = vec![way.args.clone()];
        self.run_in_view(steps, Lesson::Checkout, AfterRun::Checkout(way));
    }

    /// "detached at 1a2b3c4" when the repository of the open view is on
    /// no branch.
    pub fn view_detached(&self) -> Option<String> {
        let repo = &self.repo_view.as_ref()?.repo;
        let card = self.cards.iter().find(|c| &c.path == repo)?;
        match &card.snapshot()?.status.head {
            crate::domain::status::Head::Detached(sha) => Some(format!("detached at {sha}")),
            _ => None,
        }
    }

    /// "Edit" on a file of the view: today's copy of it in the working
    /// tree, in the editor of the settings or the system's program.
    pub fn edit_file(&mut self, path: &str) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let file = view.repo.join(path);
        if !file.is_file() {
            self.toast(format!("{path} is not in the working tree"));
            return;
        }
        if let Err(e) = self.desktop.edit_file(&file, &self.config.editor) {
            self.toast(format!("Cannot edit {path}: {e}"));
        }
    }

    /// Whether "Edit" can open the file at `path`: it is in the working
    /// tree.
    pub fn can_edit(&self, path: &str) -> bool {
        self.repo_view
            .as_ref()
            .is_some_and(|v| v.repo.join(path).is_file())
    }

    /// "Stash" on a file or folder: the question for the stash's message,
    /// which starts as the file's or folder's path.
    pub fn start_stash(&mut self, path: &str) {
        self.stash_prompt = Some(StashPrompt {
            path: path.to_owned(),
            message: path.to_owned(),
        });
    }

    /// Stash the file or folder at `path` with `message`, untracked files
    /// too; an empty message leaves git's own.
    pub fn stash_files(&mut self, path: &str, message: &str) {
        self.stash_prompt = None;
        let Some(Ok(details)) = self.repo_view.as_ref().and_then(|v| v.details.as_ref()) else {
            return;
        };
        let paths: Vec<&str> = files_of(&details.files, path)
            .iter()
            .map(|f| f.path.as_str())
            .collect();
        if paths.is_empty() {
            self.toast(format!("Nothing to stash in {path}"));
            return;
        }
        let step = stash_push(&paths, message);
        self.run_in_view(vec![step], Lesson::Stash, AfterRun::Refresh);
    }

    /// Apply, pop or drop the stash git names `name`. Dropping asks first.
    pub fn stash_act(&mut self, act: StashAct, name: &str) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let step = act.args(name);
        if act == StashAct::Drop {
            let subject = view
                .details
                .as_ref()
                .and_then(|d| d.as_ref().ok())
                .and_then(|d| d.stashes.iter().find(|s| s.name == name))
                .map_or(String::new(), |s| format!(" ({})", s.subject));
            let question = format!("Drop {name}{subject}? Its changes are gone then.");
            self.confirm = Some(PendingRun {
                command: steps_line(std::slice::from_ref(&step)),
                job: Job::Steps(vec![step]),
                repos: vec![view.repo.clone()],
                ask: Some(("Drop stash".to_owned(), question)),
                commit_after: false,
                pick_after: false,
                lesson: Some(Lesson::StashDrop),
            });
            return;
        }
        let lesson = match act {
            StashAct::Apply => Lesson::StashApply,
            StashAct::Pop => Lesson::StashPop,
            StashAct::Drop => Lesson::StashDrop,
        };
        self.run_in_view(vec![step], lesson, AfterRun::Refresh);
    }

    /// Whether the branch of the open view's repository can be reset to a
    /// commit: a branch is checked out and no rebase or merge is in
    /// progress.
    pub fn can_reset(&self) -> bool {
        self.view_snapshot()
            .is_some_and(|s| can_rewrite(&s.status.head, s.state))
    }

    /// "Reset to here": move the branch to the commit `hash`. A hard reset
    /// asks first and says how many files lose their changes; files git
    /// does not track stay, so they are not counted.
    pub fn reset_to(&mut self, mode: ResetMode, hash: &str) {
        if !self.can_reset() {
            return;
        }
        let Some(view) = &self.repo_view else {
            return;
        };
        let step = mode.args(hash);
        if mode == ResetMode::Hard {
            let files = match &view.details {
                Some(Ok(details)) => {
                    let all: Vec<&FileChange> = details.files.iter().collect();
                    states_of(&all, &details.states)
                        .values()
                        .filter(|state| !state.untracked())
                        .count()
                }
                _ => 0,
            };
            self.confirm = Some(PendingRun {
                command: steps_line(std::slice::from_ref(&step)),
                job: Job::Steps(vec![step]),
                repos: vec![view.repo.clone()],
                ask: Some(hard_reset_question(hash, files)),
                commit_after: false,
                pick_after: false,
                lesson: Some(Lesson::ResetHard),
            });
            return;
        }
        let lesson = match mode {
            ResetMode::Soft => Lesson::ResetSoft,
            ResetMode::Mixed => Lesson::ResetMixed,
            ResetMode::Hard => Lesson::ResetHard,
        };
        self.run_in_view(vec![step], lesson, AfterRun::Refresh);
    }

    /// Whether the commit `hash` of the Commits tab can be reverted: the
    /// branch can be rewritten and the commit is no merge, which git only
    /// reverts when told against which parent.
    pub fn can_revert(&self, hash: &str) -> bool {
        let Some(view) = &self.repo_view else {
            return false;
        };
        let Some(Ok(details)) = &view.details else {
            return false;
        };
        commit_menu_tab(view.tab)
            && self.can_reset()
            && details.commits.iter().any(|c| c.hash == hash && !c.merge)
    }

    /// "Revert": a new commit that undoes the commit `hash`, with git's
    /// message. It only adds a commit, so it does not ask. When it stops
    /// on a conflict it stays stopped, to be continued or aborted.
    pub fn revert(&mut self, hash: &str) {
        if self.can_revert(hash) {
            self.run_in_view(vec![revert_args(hash)], Lesson::Revert, AfterRun::Refresh);
        }
    }

    /// Whether the commit `hash` of the Commits tab can be reworded,
    /// dropped or amended with what is staged: the branch can be rewritten
    /// and the commit is no merge. The first commit of the repository is
    /// not dropped, and without something staged nothing is amended.
    pub fn can_rewrite_commit(&self, act: RewriteAct, hash: &str) -> bool {
        let Some(view) = &self.repo_view else {
            return false;
        };
        let Some(Ok(details)) = &view.details else {
            return false;
        };
        let fits = match act {
            RewriteAct::Reword => true,
            RewriteAct::Drop => details.commits.iter().any(|c| c.hash == hash && !c.root),
            RewriteAct::AmendStaged => details.states.values().any(|s| s.staged()),
            RewriteAct::TakeOut => true,
        };
        fits && commit_menu_tab(view.tab)
            && self.can_reset()
            && details.commits.iter().any(|c| c.hash == hash && !c.merge)
    }

    /// Where the commit `hash` that can be reworded is: whether it is the
    /// newest of the branch, and whether the first of the repository.
    fn reword_place(&self, hash: &str) -> Option<(bool, bool)> {
        if !self.can_rewrite_commit(RewriteAct::Reword, hash) {
            return None;
        }
        let Some(Ok(details)) = &self.repo_view.as_ref()?.details else {
            return None;
        };
        let at = details.commits.iter().position(|c| c.hash == hash)?;
        let root = details.commits.get(at).is_some_and(|c| c.root);
        Some((at == 0, root))
    }

    /// "Reword…", "Drop…" or "Amend with staged" on a commit of the
    /// Commits tab. git is asked whether the commit is on the upstream
    /// branch; then the commit box opens with the commit's message, or the
    /// question before the drop is asked, or what is staged goes into the
    /// commit. A commit to reword is picked, so its message is read.
    pub fn start_rewrite(&mut self, act: RewriteAct, hash: &str) {
        if !self.can_rewrite_commit(act, hash) {
            return;
        }
        let target = DiffTarget::Commit(hash.to_owned());
        if act == RewriteAct::Reword
            && self.repo_view.as_ref().and_then(|v| v.selected.as_ref()) != Some(&target)
        {
            self.select_in_repo_view(target);
        }
        let Some(view) = &mut self.repo_view else {
            return;
        };
        view.rewrite_wanted = Some(RewriteWanted {
            act,
            hash: hash.to_owned(),
            pushed: None,
            take_out: None,
        });
        self.engine
            .load_on_upstream(view.repo.clone(), hash.to_owned());
    }

    /// Something a rewrite waits for was read: when all is there, open the
    /// commit box on the commit to reword, ask before the drop, or amend
    /// with what is staged, which asks only for a commit on the upstream
    /// branch.
    fn rewrite_when_read(&mut self) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let Some(wanted) = &view.rewrite_wanted else {
            return;
        };
        let Some(pushed) = wanted.pushed else {
            return;
        };
        let (act, hash) = (wanted.act, wanted.hash.clone());
        let take_out = wanted.take_out.clone();
        let message = if act == RewriteAct::Reword {
            match &view.diff {
                None => return,
                Some(Ok(raw)) => parse_commit(raw).map(|c| c.message),
                Some(Err(_)) => None,
            }
        } else {
            None
        };
        let subject = match &view.details {
            Some(Ok(details)) => details.commits.iter().find(|c| c.hash == hash),
            _ => None,
        }
        .map(|c| c.subject.clone());
        let repo = view.repo.clone();
        if let Some(view) = &mut self.repo_view {
            view.rewrite_wanted = None;
        }
        // The repository may have changed while git was asked.
        if !self.can_rewrite_commit(act, &hash) {
            return;
        }
        let warning = pushed.then(|| {
            let tracking = self
                .view_snapshot()
                .and_then(|s| s.status.tracking.as_deref());
            upstream_warning(tracking, act.doing())
        });
        match act {
            RewriteAct::Reword => {
                let Some(text) = message else {
                    self.toast("Cannot reword: the commit cannot be read");
                    return;
                };
                self.commit_dialog = Some(CommitDialog {
                    text,
                    reword: Some(hash),
                    warning,
                    ..CommitDialog::default()
                });
            }
            RewriteAct::Drop => {
                let step = drop_args(&hash);
                let subject = subject.unwrap_or_default();
                self.confirm = Some(PendingRun {
                    command: steps_line(std::slice::from_ref(&step)),
                    job: Job::Steps(vec![step]),
                    repos: vec![repo],
                    ask: Some(drop_question(&hash, &subject, warning.as_deref())),
                    commit_after: false,
                    pick_after: false,
                    lesson: Some(Lesson::Drop),
                });
            }
            RewriteAct::AmendStaged => {
                let Some((newest, root)) = self.reword_place(&hash) else {
                    return;
                };
                let steps = amend_staged_steps(&hash, newest, root);
                match warning {
                    Some(warning) => {
                        self.confirm = Some(PendingRun {
                            command: steps_line(&steps),
                            job: Job::Steps(steps),
                            repos: vec![repo],
                            ask: Some(amend_staged_question(&hash, &warning)),
                            commit_after: false,
                            pick_after: false,
                            lesson: Some(Lesson::AmendInto),
                        });
                    }
                    None => {
                        self.run_in_view(steps, Lesson::AmendInto, AfterRun::Refresh);
                    }
                }
            }
            RewriteAct::TakeOut => {
                if let Some(take_out) = take_out {
                    self.take_out_now(&hash, &take_out, warning.as_deref());
                }
            }
        }
    }

    /// Whether files or lines can be taken out of the commit `hash` of the
    /// Commits tab: the branch can be rewritten and the commit is no merge
    /// ([mgit-1064](https://github.com/paxel/multigit/issues/147)).
    pub fn can_take_out(&self, hash: &str) -> bool {
        self.repo_view
            .as_ref()
            .is_some_and(|v| v.tab == RepoTab::Commits)
            && self.can_rewrite_commit(RewriteAct::TakeOut, hash)
    }

    /// Whether `take_out` is all files of the picked commit `hash`, which
    /// would leave it empty.
    fn empties(&self, hash: &str, take_out: &TakeOut) -> bool {
        let TakeOut::Files(paths) = take_out else {
            return false;
        };
        let Some(view) = &self.repo_view else {
            return false;
        };
        if view.selected != Some(DiffTarget::Commit(hash.to_owned())) {
            return false;
        }
        let commit = view
            .diff
            .as_ref()
            .and_then(|d| d.as_ref().ok())
            .and_then(|raw| parse_commit(raw));
        commit.is_some_and(|c| c.files.iter().all(|f| paths.contains(&f.path)))
    }

    /// The first of the files `take_out` touches that has uncommitted
    /// changes, staged or not, or that git does not track.
    fn uncommitted_of(&self, take_out: &TakeOut) -> Option<String> {
        let view = self.repo_view.as_ref()?;
        let Some(Ok(details)) = &view.details else {
            return None;
        };
        take_out
            .paths()
            .into_iter()
            .find(|path| details.files.iter().any(|f| f.path == *path))
            .map(str::to_owned)
    }

    /// "remove" on a file or folder (its path ends with `/`) of the picked
    /// commit `hash`: the file, or all the commit's files in the folder,
    /// is taken out of the commit and stays in the working tree.
    pub fn take_out_path(&mut self, hash: &str, path: &str) {
        let Some(view) = &self.repo_view else {
            return;
        };
        if view.selected != Some(DiffTarget::Commit(hash.to_owned())) {
            return;
        }
        let Some(commit) = view
            .diff
            .as_ref()
            .and_then(|d| d.as_ref().ok())
            .and_then(|raw| parse_commit(raw))
        else {
            return;
        };
        let paths: Vec<String> = commit
            .files
            .iter()
            .map(|f| f.path.clone())
            .filter(|p| p == path || (path.ends_with('/') && p.starts_with(path)))
            .collect();
        if paths.is_empty() {
            return;
        }
        self.start_take_out(hash, TakeOut::Files(paths));
    }

    /// Pick the line at `at` of the diff of the picked commit's file at
    /// `path`; with `extend` the lines from where the picking started to
    /// it. A click on the one picked line takes it off again. Only lines
    /// the commit added or took away are picked.
    pub fn pick_line(&mut self, path: &str, at: usize, extend: bool) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        let Some(Some(Ok(diff))) = view.unfolded.get(path) else {
            return;
        };
        let changed = changed_lines(diff);
        if !changed.contains(&at) {
            return;
        }
        let picked = view.picked_lines.as_ref().filter(|p| p.path == path);
        let next = match picked {
            Some(picked) if extend => {
                let (from, to) = (picked.anchor.min(at), picked.anchor.max(at));
                Some(PickedLines {
                    path: path.to_owned(),
                    section: None,
                    lines: changed
                        .into_iter()
                        .filter(|line| (from..=to).contains(line))
                        .collect(),
                    anchor: picked.anchor,
                })
            }
            Some(picked) if picked.lines.len() == 1 && picked.lines.contains(&at) => None,
            _ => Some(PickedLines {
                path: path.to_owned(),
                section: None,
                lines: BTreeSet::from([at]),
                anchor: at,
            }),
        };
        view.picked_lines = next;
    }

    /// No line is picked any more.
    pub fn clear_picked_lines(&mut self) {
        if let Some(view) = &mut self.repo_view {
            view.picked_lines = None;
        }
    }

    /// "Remove from commit": the picked lines are taken out of the picked
    /// commit and stay in the working tree.
    pub fn take_out_lines(&mut self) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let Some(DiffTarget::Commit(hash)) = view.selected.clone() else {
            return;
        };
        let Some(picked) = view.picked_lines.clone() else {
            return;
        };
        let Some(Some(Ok(diff))) = view.unfolded.get(&picked.path) else {
            return;
        };
        if was_cut(diff) {
            self.toast(format!(
                "The diff of {} is too long to pick lines; remove the whole file.",
                picked.path
            ));
            return;
        }
        // All lines of the file: the whole file goes, as git writes it.
        if changed_lines(diff)
            .iter()
            .all(|line| picked.lines.contains(line))
        {
            self.start_take_out(&hash, TakeOut::Files(vec![picked.path]));
            return;
        }
        let Some(patch) = lines_patch(&picked.path, diff, &picked.lines) else {
            return;
        };
        self.start_take_out(
            &hash,
            TakeOut::Lines {
                path: picked.path,
                patch,
            },
        );
    }

    /// Take `take_out` out of the commit `hash`: refused while a file it
    /// touches has uncommitted changes; else git is asked whether the
    /// commit is on the upstream branch, which asks first.
    fn start_take_out(&mut self, hash: &str, take_out: TakeOut) {
        if !self.can_take_out(hash) {
            return;
        }
        if self.empties(hash, &take_out) {
            self.toast("That is all the commit changed; drop the commit instead.");
            return;
        }
        if let Some(path) = self.uncommitted_of(&take_out) {
            self.toast(uncommitted_note(&path));
            return;
        }
        let Some(view) = &mut self.repo_view else {
            return;
        };
        view.rewrite_wanted = Some(RewriteWanted {
            act: RewriteAct::TakeOut,
            hash: hash.to_owned(),
            pushed: None,
            take_out: Some(take_out),
        });
        self.engine
            .load_on_upstream(view.repo.clone(), hash.to_owned());
    }

    /// git said whether the commit `hash` is on the upstream branch: the
    /// patch is written and `take_out` is taken out of the commit, after
    /// asking when `warning` says it is pushed.
    fn take_out_now(&mut self, hash: &str, take_out: &TakeOut, warning: Option<&str>) {
        // The working tree may have changed while git was asked.
        if let Some(path) = self.uncommitted_of(take_out) {
            self.toast(uncommitted_note(&path));
            return;
        }
        let Some((newest, root)) = self.reword_place(hash) else {
            return;
        };
        let Some(repo) = self.repo_view.as_ref().map(|v| v.repo.clone()) else {
            return;
        };
        let short: String = hash.chars().take(12).collect();
        let name = format!("take-out-{short}.patch");
        let text = match take_out {
            TakeOut::Lines { patch, .. } => patch.as_str(),
            // git writes it.
            TakeOut::Files(_) => "",
        };
        let file = match write_scratch_file(&self.scratch, &name, text) {
            Ok(file) => file,
            Err(e) => {
                self.toast(format!("Cannot write the patch: {e}"));
                return;
            }
        };
        let file = file.to_string_lossy();
        let paths = take_out.paths();
        let mut steps = Vec::new();
        if let TakeOut::Files(_) = take_out {
            steps.push(take_out_diff_args(hash, &file, &paths));
        }
        steps.extend(take_out_steps(hash, &file, &paths, newest, root));
        match warning {
            Some(warning) => {
                self.confirm = Some(PendingRun {
                    command: steps_line(&steps),
                    job: Job::Steps(steps),
                    repos: vec![repo],
                    ask: Some(take_out_question(hash, &take_out.what(), warning)),
                    commit_after: false,
                    pick_after: false,
                    lesson: Some(Lesson::TakeOut),
                });
            }
            None => {
                self.run_in_view(steps, Lesson::TakeOut, AfterRun::Refresh);
            }
        }
    }

    /// "Amend into…" in the Files tab: the Commits tab waits for the
    /// commit that takes what is staged. With nothing staged it first
    /// offers to stage everything; the picking starts once that is
    /// confirmed.
    pub fn start_amend_into(&mut self) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let Some(Ok(details)) = &view.details else {
            return;
        };
        if !self.can_reset() {
            self.toast(
                "Cannot amend: no branch is checked out, or a rebase or merge is in progress",
            );
            return;
        }
        if details.states.values().any(|s| s.staged()) {
            self.pick_amend_target();
            return;
        }
        if details.files.is_empty() {
            self.toast("Nothing to amend: the working tree is clean");
            return;
        }
        self.confirm = Some(PendingRun {
            command: "add --all".to_owned(),
            job: Job::Steps(vec![vec!["add".to_owned(), "--all".to_owned()]]),
            repos: vec![view.repo.clone()],
            ask: Some((
                "Nothing staged".to_owned(),
                "Nothing staged. Stage all changes and amend?".to_owned(),
            )),
            commit_after: false,
            pick_after: true,
            lesson: Some(Lesson::StageAll),
        });
    }

    /// The Commits tab is shown and waits for the commit to amend into.
    fn pick_amend_target(&mut self) {
        self.switch_repo_tab(RepoTab::Commits);
        if let Some(view) = &mut self.repo_view {
            view.amend_picking = true;
        }
    }

    /// Whether the Commits tab waits for the commit to amend into.
    pub fn amend_picking(&self) -> bool {
        self.repo_view.as_ref().is_some_and(|v| v.amend_picking)
    }

    /// Whether the commit `hash` can be picked to amend into: the Commits
    /// tab waits for one, the branch can be rewritten and the commit is no
    /// merge. The first commit of the repository can be picked.
    pub fn can_pick_amend_into(&self, hash: &str) -> bool {
        self.amend_picking() && self.can_rewrite_commit(RewriteAct::Reword, hash)
    }

    /// The commit `hash` is picked to amend into: what is staged goes into
    /// it as "Amend with staged" does, a commit on the upstream branch
    /// asking first. A commit that cannot be picked, a merge, changes
    /// nothing; while what was staged is not read yet the picking goes on.
    pub fn pick_amend_into(&mut self, hash: &str) {
        if !self.can_pick_amend_into(hash) {
            return;
        }
        if !self.can_rewrite_commit(RewriteAct::AmendStaged, hash) {
            self.toast("Nothing is staged yet");
            return;
        }
        if let Some(view) = &mut self.repo_view {
            view.amend_picking = false;
        }
        self.start_rewrite(RewriteAct::AmendStaged, hash);
    }

    /// Esc while the Commits tab waits for the commit to amend into:
    /// nothing is amended.
    pub fn cancel_amend_pick(&mut self) {
        if let Some(view) = &mut self.repo_view {
            view.amend_picking = false;
        }
    }

    /// The parent of the commit `hash` of the Commits tab, when the commit
    /// can be melded into it: the branch can be rewritten, neither of the
    /// two is a merge, and the parent is among the commits that were read.
    fn meld_into(&self, hash: &str) -> Option<&LogEntry> {
        let view = self.repo_view.as_ref()?;
        let Some(Ok(details)) = &view.details else {
            return None;
        };
        if !commit_menu_tab(view.tab) || !self.can_reset() {
            return None;
        }
        meld_parent(&details.commits, hash)
    }

    /// Whether the commit `hash` of the Commits tab can be melded into its
    /// parent.
    pub fn can_meld(&self, hash: &str) -> bool {
        self.meld_into(hash).is_some()
    }

    /// "Fixup into parent…" on a commit of the Commits tab. git is asked
    /// for both messages and whether the parent is on the upstream branch;
    /// then the question which message is kept opens.
    pub fn start_meld(&mut self, hash: &str) {
        let Some(parent) = self.meld_into(hash).map(|p| p.hash.clone()) else {
            return;
        };
        let Some(view) = &mut self.repo_view else {
            return;
        };
        view.meld_wanted = Some(hash.to_owned());
        self.engine
            .load_meld(view.repo.clone(), hash.to_owned(), parent);
    }

    /// git answered what a meld waits for: ask which message is kept.
    fn meld_read(&mut self, repo: &Path, hash: &str, facts: Option<MeldFacts>) {
        // An answer nobody waits for any more is dropped.
        let Some(view) = self.repo_view.as_mut().filter(|v| v.repo == repo) else {
            return;
        };
        if view.meld_wanted.as_deref() != Some(hash) {
            return;
        }
        view.meld_wanted = None;
        // The repository may have changed while git was asked.
        let Some(parent) = self.meld_into(hash).cloned() else {
            return;
        };
        let Some(facts) = facts else {
            self.toast("Cannot meld: the commits cannot be read");
            return;
        };
        let subject = match self.repo_view.as_ref().and_then(|v| v.details.as_ref()) {
            Some(Ok(details)) => details.commits.iter().find(|c| c.hash == hash),
            _ => None,
        }
        .map(|c| c.subject.clone())
        .unwrap_or_default();
        let warning = facts.pushed.then(|| {
            let tracking = self
                .view_snapshot()
                .and_then(|s| s.status.tracking.as_deref());
            upstream_warning(tracking, MELDING)
        });
        self.meld = Some(MeldAsk {
            hash: hash.to_owned(),
            parent: parent.hash,
            subject,
            parent_subject: parent.subject,
            message: facts.message,
            parent_message: facts.parent_message,
            warning,
            selected: 0,
        });
    }

    /// An entry of the question of a meld was picked: with one of the two
    /// messages the meld runs at once; for both the commit box opens with
    /// them, and committing runs it.
    pub fn meld_with(&mut self, keep: MeldKeep) {
        let Some(ask) = self.meld.take() else {
            return;
        };
        if self
            .meld_into(&ask.hash)
            .is_none_or(|p| p.hash != ask.parent)
        {
            return;
        }
        let message = match keep {
            MeldKeep::Parent => &ask.parent_message,
            MeldKeep::This => &ask.message,
            MeldKeep::Both => {
                self.commit_dialog = Some(CommitDialog {
                    text: meld_both(&ask.parent_message, &ask.message),
                    meld: Some((ask.hash, ask.parent)),
                    warning: ask.warning,
                    ..CommitDialog::default()
                });
                return;
            }
        };
        if let Err(error) = self.run_meld(&ask.hash, message, AfterRun::Refresh) {
            self.toast(error);
        }
    }

    /// Esc in the question of a meld: nothing is melded.
    pub fn cancel_meld(&mut self) {
        self.meld = None;
    }

    /// Meld the commit `hash` of the open view's repository into its
    /// parent with `message`, in the output panel like any command;
    /// `after` follows when it ends. In teach mode the teach box may come
    /// first: then nothing runs yet.
    fn run_meld(&mut self, hash: &str, message: &str, after: AfterRun) -> Result<(), String> {
        let Some(repo) = self.repo_view.as_ref().map(|v| v.repo.clone()) else {
            return Err("No repository is open.".to_owned());
        };
        // git takes the file as it is: the message ends with its line.
        let text = format!("{}\n", message.trim_end());
        let file = write_scratch_file(&self.scratch, "commit-message.txt", &text)
            .map_err(|e| format!("Cannot write the message: {e}"))?;
        let run = PendingRun {
            command: meld_line(hash),
            job: Job::Meld {
                hash: hash.to_owned(),
                file: file.to_string_lossy().into_owned(),
            },
            repos: vec![repo],
            ask: None,
            commit_after: false,
            pick_after: false,
            lesson: Some(Lesson::Meld),
        };
        self.start(run, Some(after));
        Ok(())
    }

    /// What the repository of the open view is in the middle of: a rebase,
    /// a merge or the like; `Normal` when nothing is, or nothing was read.
    pub fn view_state(&self) -> RepoState {
        self.view_snapshot()
            .map_or(RepoState::Normal, |snapshot| snapshot.state)
    }

    /// Continue, skip or abort the operation the repository of the open
    /// view stopped in. Aborting asks first.
    pub fn stop_act(&mut self, act: StopAct) {
        let state = self.view_state();
        let Some(step) = act.args(state) else {
            return;
        };
        let Some(view) = &self.repo_view else {
            return;
        };
        if act == StopAct::Abort {
            self.confirm = Some(PendingRun {
                command: steps_line(std::slice::from_ref(&step)),
                job: Job::Steps(vec![step]),
                repos: vec![view.repo.clone()],
                ask: abort_question(state),
                commit_after: false,
                pick_after: false,
                lesson: Some(Lesson::Abort),
            });
            return;
        }
        let lesson = match act {
            StopAct::Continue => Lesson::Continue,
            StopAct::Skip => Lesson::Skip,
            StopAct::Abort => Lesson::Abort,
        };
        self.run_in_view(vec![step], lesson, AfterRun::Refresh);
    }

    /// Whether the file at `path` in the Files tab is in conflict.
    pub fn conflicted(&self, path: &str) -> bool {
        let Some(Ok(details)) = self.repo_view.as_ref().and_then(|v| v.details.as_ref()) else {
            return false;
        };
        details
            .files
            .iter()
            .any(|f| f.path == path && f.kind == ChangeKind::Conflict)
    }

    /// Solve the conflicted file at `path` with one side's version, whole,
    /// and stage it.
    pub fn take_side(&mut self, side: Side, path: &str) {
        if !self.conflicted(path) {
            self.toast(format!("{path} is not in conflict"));
            return;
        }
        let Some(Ok(details)) = self.repo_view.as_ref().and_then(|v| v.details.as_ref()) else {
            return;
        };
        let state = details
            .states
            .get(path)
            .copied()
            .unwrap_or(FileState::guessed(ChangeKind::Conflict));
        let lesson = match side {
            Side::Ours => Lesson::TakeOurs,
            Side::Theirs => Lesson::TakeTheirs,
        };
        self.run_in_view(take_steps(side, state, path), lesson, AfterRun::Refresh);
    }

    /// The checkbox of a file or folder, or Space: stage what is not
    /// staged yet, or unstage what is staged whole.
    pub fn toggle_staged(&mut self, path: &str) {
        let staged = self.staged_of(path);
        let act = if staged == Staged::All {
            FileAct::Unstage
        } else {
            FileAct::Stage
        };
        self.file_act(act, path);
    }

    /// How much of the file or folder at `path` in the Files tab is
    /// staged.
    pub fn staged_of(&self, path: &str) -> Staged {
        let Some(Ok(details)) = self.repo_view.as_ref().and_then(|v| v.details.as_ref()) else {
            return Staged::Nothing;
        };
        let paths: Vec<&str> = files_of(&details.files, path)
            .iter()
            .map(|f| f.path.as_str())
            .collect();
        staged(&details.states, &paths)
    }

    /// A link of the About page: a web page or a mail in the system's
    /// program for it.
    pub fn open_url(&mut self, url: &str) {
        if let Err(e) = self.desktop.open_url(url) {
            self.toast(format!("Cannot open {url}: {e}"));
        }
    }

    /// The card's terminal button: a terminal window in the repository.
    pub fn open_terminal(&mut self, repo: &Path) {
        if let Err(e) = self.desktop.open_terminal(repo, &self.config.terminal) {
            self.toast(format!("Cannot open a terminal: {e}"));
        }
    }

    /// Write the output of run `id` (of all its repositories, or of `repo`
    /// alone) to a text file and open it with the system's default program.
    /// Nothing happens while that output is not complete.
    pub fn open_output(&mut self, id: u64, repo: Option<&Path>) {
        let Some(run) = self.log.run(id).filter(|r| r.is_done(repo)) else {
            return;
        };
        let text = run.text(&display(&run.command), repo);
        let name = match repo {
            Some(repo) => format!("output-{id}-{}.txt", title(repo)),
            None => format!("output-{id}.txt"),
        };
        let opened = write_scratch_file(&self.scratch, &name, &text)
            .and_then(|file| self.desktop.open_file(&file));
        if let Err(e) = opened {
            self.toast(format!("Cannot open the output: {e}"));
        }
    }

    /// The open output panel shows every run: none is news any more.
    pub fn output_shown(&mut self) {
        self.output_seen = self.log.last().map(|r| r.id);
    }

    /// For the mark on the button of the hidden output panel: the outcome of
    /// the last run when the panel has not shown it. `Some(None)` = running.
    pub fn unseen_outcome(&self) -> Option<Option<bool>> {
        let last = self.log.last()?;
        (self.output_seen != Some(last.id)).then(|| last.outcome())
    }

    /// Run in the question before a run: it runs, after the teach box of
    /// its action when that comes first.
    pub fn confirm_run(&mut self) {
        if let Some(run) = self.confirm.take() {
            self.start(run, None);
        }
    }

    pub fn cancel_run(&mut self) {
        self.confirm = None;
    }

    /// Enter in the CLI: record history, run in all marked repos.
    pub fn run_cli_line(&mut self, line: &str) {
        let repos = self.marked_repos();
        let line = strip_git_prefix(line.trim());
        if line.is_empty() || shell_line(line) == Some("") || repos.is_empty() {
            return;
        }
        self.history.push(line);
        if let Some(paths) = &self.paths
            && let Err(e) = store::save_history(&paths.history_file, &self.history)
        {
            let message = e.to_string();
            self.toast(format!("Cannot save history: {message}"));
        }
        self.start_run(line, repos);
    }

    /// Card button `index` on one card.
    pub fn run_button(&mut self, index: usize, repo: &Path) {
        if let Some(button) = self.config.buttons.get(index).cloned() {
            self.start_run(&button.args, vec![repo.to_path_buf()]);
        }
    }

    /// Card button `index` in the repository of the open view.
    pub fn run_button_in_view(&mut self, index: usize) {
        if let Some(repo) = self.repo_view.as_ref().map(|view| view.repo.clone()) {
            self.run_button(index, &repo);
        }
    }

    /// Toolbar button `index` on all marked cards.
    pub fn run_button_on_marked(&mut self, index: usize) {
        if let Some(button) = self.config.buttons.get(index).cloned() {
            let repos = self.marked_repos();
            self.start_run(&button.args, repos);
        }
    }

    /// The marked cards the board shows, each with what `fit` says of its
    /// snapshot: what to do there, or why it is skipped.
    fn sort_marked<T>(
        &self,
        fit: impl Fn(&Card, &Snapshot) -> Result<T, &'static str>,
    ) -> Vec<(PathBuf, Result<T, &'static str>)> {
        self.shown_cards()
            .into_iter()
            .filter(|card| self.marked.contains(&card.path))
            .map(|card| {
                let fits = card
                    .snapshot()
                    .map_or(Err("no status"), |snap| fit(card, snap));
                (card.path.clone(), fits)
            })
            .collect()
    }

    /// The skipped repositories of an action on the marked ones, as a run
    /// of the output panel that is done at once: a line for each.
    fn log_skipped(&mut self, action: &str, skipped: &[(PathBuf, &'static str)]) {
        if skipped.is_empty() {
            return;
        }
        let repos: Vec<PathBuf> = skipped.iter().map(|(repo, _)| repo.clone()).collect();
        let id = self.log.start(&skipped_title(action), &repos);
        for (repo, reason) in skipped {
            let out = ProcessOutput {
                exit_code: Some(0),
                stdout: format!("{}\n", skipped_line(&title(repo), reason)),
                stderr: String::new(),
            };
            self.log.update(id, repo, SectionState::Done(out));
        }
    }

    /// Publish on all marked cards: each branch without upstream is
    /// pushed with its upstream set, as [`App::publish`] does it. Nobody
    /// is asked: the other repositories are skipped, the ones with several
    /// remotes and no `origin` too, and the output panel names them.
    pub fn publish_marked(&mut self) {
        let mut fitting = Vec::new();
        let mut skipped = Vec::new();
        for (repo, fits) in self.sort_marked(|_, snap| publish_unasked(snap)) {
            match fits {
                Ok(remote) => fitting.push((repo, remote)),
                Err(reason) => skipped.push((repo, reason)),
            }
        }
        if fitting.is_empty() {
            if !skipped.is_empty() {
                self.toast("No marked repository has a new branch");
            }
            return;
        }
        let runs = fitting
            .into_iter()
            .map(|(repo, remote)| {
                let run = git_run(repo, publish_args(&remote), Some(Lesson::Publish));
                (run, None)
            })
            .collect();
        self.start_all(runs);
        self.log_skipped("Publish", &skipped);
    }

    /// Back to main on all marked cards: each on a branch whose upstream
    /// is gone goes back as [`App::back_to_main`] does it. Nobody is
    /// asked: one whose local changes stop the switch is left as it is and
    /// says so. The output panel names the other repositories as skipped.
    pub fn back_marked(&mut self) {
        let fits = |card: &Card, snapshot: &Snapshot| {
            back_skip(snapshot, card.merged.as_ref()).map_or(Ok(()), Err)
        };
        let mut fitting = Vec::new();
        let mut skipped = Vec::new();
        for (repo, fits) in self.sort_marked(fits) {
            match fits {
                Ok(()) => fitting.push(repo),
                Err(reason) => skipped.push((repo, reason)),
            }
        }
        if fitting.is_empty() {
            if !skipped.is_empty() {
                self.toast("No marked repository has a gone upstream");
            }
            return;
        }
        let runs = fitting
            .iter()
            .filter_map(|repo| self.back_run(repo, LocalChanges::Skip))
            .map(|(run, after)| (run, Some(after)))
            .collect();
        self.start_all(runs);
        self.log_skipped("Back to main", &skipped);
    }

    /// Apply all worker events.
    pub fn handle_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            self.handle_event(event);
        }
    }

    fn card_mut(&mut self, repo: &Path) -> Option<&mut Card> {
        self.cards.iter_mut().find(|c| c.path == repo)
    }

    fn handle_event(&mut self, event: Event) {
        match event {
            Event::Probed {
                repo,
                result,
                cause,
            } => {
                let mut changed = false;
                let mut sounds = Vec::new();
                let filter = self.status_filter;
                let fitted = self
                    .cards
                    .iter()
                    .find(|c| c.path == repo)
                    .is_some_and(|c| filter.is_some_and(|by| by.fits(c)));
                if let Some(card) = self.card_mut(&repo) {
                    let new = Some(*result);
                    // The first probe of a card is no change.
                    changed = card.probe.is_some() && card.probe != new;
                    // What the user's own command did is no news to them.
                    if cause != ProbeCause::Command
                        && let (Some(Ok(before)), Some(Ok(after))) = (&card.probe, &new)
                    {
                        sounds = audio::news(before, after);
                    }
                    card.probe = new;
                }
                self.follow_filter(&repo, fitted);
                self.chips_after_probe(&repo, changed && cause == ProbeCause::Fetch);
                self.sound_news(&sounds, Instant::now());
                if changed {
                    self.wake_kawaii();
                    for sound in &sounds {
                        let news = match sound {
                            Sound::Beep => News::RemoteCommit,
                            Sound::Boop => News::LocalCommit,
                        };
                        self.critter_news(news, &repo);
                    }
                    // The open view of that repository follows its card.
                    if self.repo_view.as_ref().is_some_and(|v| v.repo == repo) {
                        self.refresh_repo_view();
                    }
                }
            }
            Event::Fetched { repo, error } => {
                let mut appeared = false;
                if let Some(card) = self.card_mut(&repo) {
                    appeared = error.is_some() && card.fetch_error != error;
                    card.fetch_error = error;
                }
                if appeared {
                    self.wake_kawaii();
                    self.critter_news(News::FetchError, &repo);
                }
            }
            Event::Section { run, repo, state } => {
                if let Some(outcome) = state.outcome()
                    && let Some(card) = self.card_mut(&repo)
                {
                    card.last_command = Some(outcome);
                    // A command that ended well is worth confetti.
                    if outcome && self.is_kawaii() {
                        self.bursts.push((repo.clone(), self.kawaii_clock));
                        self.wake_kawaii();
                    }
                }
                let error = match &state {
                    SectionState::Done(out) if !out.success() => Some(first_error(out)),
                    SectionState::SpawnFailed(e) => Some(e.clone()),
                    _ => None,
                };
                let ended = state.outcome().is_some();
                if ended && self.push_runs.contains(&run) {
                    self.read_chips(std::slice::from_ref(&repo));
                }
                self.log.update(run, &repo, state);
                if let Some(after) = ended.then(|| self.view_runs.remove(&run)).flatten() {
                    self.after_view_run(after, &repo, error);
                }
            }
            Event::Commands { all, builtins } => {
                self.vocab.subcommands = all;
                self.builtins = builtins.into_iter().collect();
            }
            Event::Options { command, options } => {
                self.vocab.options.insert(command, options);
            }
            Event::Details { repo, result } => self.repo_view_loaded(&repo, result),
            Event::Chips { repo, query, chips } => {
                if let Some(card) = self.card_mut(&repo)
                    && card.chips_for.as_ref() == Some(&query)
                {
                    card.chips = chips.chips;
                    card.merged = chips.merged;
                }
            }
            Event::Log {
                repo,
                skip,
                result,
                more,
            } => self.commits_loaded(&repo, skip, result, more),
            Event::Graph { repo, result } => self.graph_loaded(&repo, result),
            Event::Branches { repo, result } => self.branches_loaded(&repo, result),
            Event::RemoteTags {
                repo,
                remote,
                result,
            } => self.remote_tags_loaded(&repo, &remote, result),
            Event::CommitMessages { repo, result } => {
                let here = self.repo_view.as_ref().is_some_and(|v| v.repo == repo);
                if let (true, Some(dialog), Ok(messages)) = (here, &mut self.commit_dialog, result)
                {
                    dialog.history.messages = messages;
                }
            }
            Event::BranchLog { repo, name, result } => {
                self.branch_log_loaded(&repo, &name, result);
            }
            Event::Diff {
                repo,
                target,
                result,
            } => {
                // A diff that is no longer asked for is dropped.
                let Some(view) = self.repo_view.as_mut().filter(|v| v.repo == repo) else {
                    return;
                };
                if view.selected.as_ref() == Some(&target) {
                    // Lines picked in the Files tab's sections are places
                    // in the diff that was shown.
                    if view.diff.as_ref() != Some(&result)
                        && view
                            .picked_lines
                            .as_ref()
                            .is_some_and(|p| p.section.is_some())
                    {
                        view.picked_lines = None;
                    }
                    view.diff = Some(result);
                    self.amend_when_read();
                    self.rewrite_when_read();
                } else if let DiffTarget::CommitFile { hash, path } = target
                    && view.selected == Some(DiffTarget::Commit(hash))
                    && let Some(slot) = view.unfolded.get_mut(&path)
                {
                    *slot = Some(result);
                }
            }
            Event::OnUpstream { repo, hash, on } => {
                // An answer nobody waits for any more is dropped.
                let wanted = self
                    .repo_view
                    .as_mut()
                    .filter(|v| v.repo == repo)
                    .and_then(|v| v.rewrite_wanted.as_mut())
                    .filter(|w| w.hash == hash);
                if let Some(wanted) = wanted {
                    wanted.pushed = Some(on);
                    self.rewrite_when_read();
                }
            }
            Event::MeldRead { repo, hash, facts } => self.meld_read(&repo, &hash, facts),
        }
    }

    fn any_dir(&self) -> PathBuf {
        self.cards
            .first()
            .map(|c| c.path.clone())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"))
    }

    /// Completion asks for git's option list of `command`.
    pub fn request_options(&mut self, command: &str) {
        if self.vocab.options.contains_key(command) || self.options_requested.contains(command) {
            return;
        }
        if !self.commands_requested || self.vocab.subcommands.is_empty() {
            // Builtins not known yet; asked again on the next keystroke.
            return;
        }
        if self.builtins.contains(command) {
            self.options_requested.insert(command.to_owned());
            let dir = self
                .marked_repos()
                .into_iter()
                .next()
                .unwrap_or_else(|| self.any_dir());
            self.engine.load_options(dir, command.to_owned());
        } else {
            // Scripts and aliases do not support --git-completion-helper.
            self.vocab.options.insert(command.to_owned(), Vec::new());
        }
    }

    /// Union of the refs of all marked repos, for completion values.
    pub fn repo_values(&self) -> RepoValues {
        RepoValues::union(
            self.shown_cards()
                .into_iter()
                .filter(|c| self.marked.contains(&c.path))
                .filter_map(|c| c.snapshot().map(|s| &s.refs)),
        )
    }

    /// Run the user's `job` in `repo` as part of run `id`. Its fetches,
    /// pulls and pushes count toward the hourly fetch cap, but run even
    /// while the automatic fetch pauses.
    fn run_command(&mut self, id: u64, repo: &Path, job: Job) {
        self.count_fetches(Instant::now(), job.remote_calls());
        self.engine.run_command(id, repo, job);
    }

    /// Count `n` fetches started at `now`; the toast says so when they
    /// start the pause of the automatic fetch.
    fn count_fetches(&mut self, now: Instant, n: usize) {
        let (cap, pause) = self.fetch_limits();
        if self.fetch_cap.count(now, n, cap, pause) {
            self.say_fetch_pause(now);
        }
    }

    /// Whether an automatic fetch may start at `now`.
    fn admit_fetch(&mut self, now: Instant) -> bool {
        let (cap, pause) = self.fetch_limits();
        match self.fetch_cap.admit(now, cap, pause) {
            Admit::Fetch => true,
            Admit::Paused => false,
            Admit::PauseStarts => {
                self.say_fetch_pause(now);
                false
            }
        }
    }

    /// The fetch cap per hour and the pause when it is reached.
    fn fetch_limits(&self) -> (usize, Duration) {
        let pause = self.config.effective_fetch_pause_mins().saturating_mul(60);
        (
            self.config.effective_fetch_cap(),
            Duration::from_secs(pause),
        )
    }

    /// The toast that the automatic fetch pauses, from `now` on; nothing
    /// while it is switched off.
    fn say_fetch_pause(&mut self, now: Instant) {
        if !self.config.autofetch {
            return;
        }
        self.toasts.push(Toast {
            text: format!(
                "Fetch limit of {}/h reached, paused for {} min",
                self.config.effective_fetch_cap(),
                self.config.effective_fetch_pause_mins()
            ),
            until: now.checked_add(TOAST_DURATION).unwrap_or(now),
        });
    }

    /// The Autofetch button of the toolbar at `now`: on, off, or paused
    /// with the minutes left.
    pub fn autofetch_label(&self, now: Instant) -> String {
        if !self.config.autofetch {
            return "Autofetch: off".to_owned();
        }
        match self.fetch_cap.paused_left(now) {
            Some(left) => format!("Autofetch: paused {} min", left.as_secs().div_ceil(60)),
            None => "Autofetch: on".to_owned(),
        }
    }

    /// The Autofetch button: switch the automatic fetch on or off.
    pub fn toggle_autofetch(&mut self) {
        self.config.autofetch = !self.config.autofetch;
    }

    /// Periodic work: timers, config changes, expired toasts.
    /// Returns how long until the next timer fires.
    ///
    /// A due fetch fetches the repositories the board shows whose branch
    /// has an upstream (and those not probed yet), as long as Autofetch is
    /// on and the hourly cap allows; every other card gets the status
    /// refresh.
    pub fn tick(&mut self, now: Instant) -> Duration {
        if !self.commands_requested {
            self.commands_requested = true;
            self.engine.load_commands(self.any_dir());
        }
        let fetch_interval = Duration::from_secs(self.config.effective_fetch_interval_secs());
        let due = self.schedule.tick(now, fetch_interval);
        if due != Due::Nothing {
            let fetching = due == Due::Fetch && self.config.autofetch;
            let shown = self.shown_paths();
            let repos: Vec<(PathBuf, bool)> = self
                .cards
                .iter()
                .map(|c| {
                    let fetch = fetching && shown.contains(&c.path) && has_upstream(c);
                    (c.path.clone(), fetch)
                })
                .collect();
            for (repo, fetch) in repos {
                if !fetch || !self.admit_fetch(now) {
                    self.engine.poll(&repo);
                } else if self.engine.fetch(&repo) {
                    self.count_fetches(now, 1);
                }
            }
        }
        let chips_every = Duration::from_secs(self.config.effective_chips_interval_secs());
        match self.chips_due {
            // The first read of each card follows its first probe.
            None => self.chips_due = Some(now.checked_add(chips_every).unwrap_or(now)),
            Some(due) if now >= due => {
                self.chips_due = Some(now.checked_add(chips_every).unwrap_or(now));
                let repos: Vec<PathBuf> = self.cards.iter().map(|c| c.path.clone()).collect();
                self.read_chips(&repos);
            }
            Some(_) => {}
        }
        let concurrency = self.config.effective_concurrency();
        if concurrency != self.applied_concurrency {
            self.applied_concurrency = concurrency;
            self.engine.set_concurrency(concurrency);
        }
        self.persist();
        self.watch_config(now);
        self.sync_music();
        self.toasts.retain(|t| t.until > now);
        let next = self.schedule.until_next(now, fetch_interval);
        let chips = self
            .chips_due
            .map_or(next, |due| due.saturating_duration_since(now));
        next.min(chips)
    }

    /// Write the config file when it changed (never after a load error).
    fn persist(&mut self) {
        if self.config == self.saved_config || self.config_error.is_some() {
            return;
        }
        self.saved_config = self.config.clone();
        let Some(paths) = &self.paths else {
            return;
        };
        if let Err(e) = store::save_config(&paths.config_file, &self.config) {
            let message = e.to_string();
            self.toast(format!("Cannot save config: {message}"));
        }
    }

    pub fn config_file(&self) -> Option<&Path> {
        self.paths.as_ref().map(|p| p.config_file.as_path())
    }
}

/// Whether the automatic fetch takes the card: its branch has an upstream.
/// A card not probed yet is taken; the fetch itself skips a repository
/// without upstream.
fn has_upstream(card: &Card) -> bool {
    card.snapshot().is_none_or(|s| {
        !matches!(s.status.head, Head::Detached(_)) && s.status.upstream != Upstream::None
    })
}

impl<G> Drop for App<G> {
    /// End the music's player, then take the files written for other
    /// programs away again.
    fn drop(&mut self) {
        self.music = None;
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::application::engine::FETCH_ARGS;
    use crate::domain::output::{ProcessOutput, SectionState};
    use crate::domain::status::{Counts, Head, Status};
    use std::io;
    use std::sync::Mutex;

    /// Backend that records commands and returns a fixed snapshot per repo.
    #[derive(Default)]
    pub struct FakeBackend {
        pub runs: Mutex<Vec<(PathBuf, Vec<String>)>>,
        pub shell_runs: Mutex<Vec<(PathBuf, String)>>,
        /// What the repository view gets as lists; an error while `None`.
        pub details: Mutex<Option<Details>>,
        /// How often the lists were read.
        pub details_read: Mutex<usize>,
        /// What the Graph tab gets; an error while `None`. Asked for the
        /// old remote branches too, it has `origin/ancient` on its last
        /// commit.
        pub graph: Mutex<Option<GraphData>>,
        /// How often the graph was read.
        pub graphs_read: Mutex<usize>,
        /// How many commits the history has; 0 leaves the commits of
        /// `details` as they are, `usize::MAX` makes reading a page fail.
        pub log_length: Mutex<usize>,
        pub snapshot: Mutex<Option<Snapshot>>,
        /// What the chips were read for.
        pub chip_reads: Mutex<Vec<ChipQuery>>,
        /// The merged pull request every chip read answers with.
        pub merged: Mutex<Option<MergedPr>>,
        /// The commits that are on the upstream branch, by hash.
        pub pushed: Mutex<Vec<String>>,
        /// What the Branches tab gets; an error while `None`.
        pub branches: Mutex<Option<crate::domain::branches::BranchesData>>,
        /// The branches whose history was read, in order. Each history is
        /// one commit, whose hash is the branch's name.
        pub branch_logs: Mutex<Vec<String>>,
        /// The tags every remote has; an error while `None`.
        pub remote_tags: Mutex<Option<Vec<crate::domain::tags::RemoteTag>>>,
    }

    pub fn snapshot(counts: Counts, upstream: Upstream, branches: &[&str]) -> Snapshot {
        let mut snap = Snapshot::of(Status {
            head: Head::Branch("main".into()),
            upstream,
            tracking: None,
            counts,
            changed_paths: vec![],
        });
        snap.refs.branches = branches.iter().map(|s| s.to_string()).collect();
        // Later in the list is newer.
        snap.dated.branches = branches
            .iter()
            .zip(0..)
            .map(|(name, date)| crate::domain::repo::DatedRef {
                name: name.to_string(),
                commit: String::new(),
                date,
            })
            .collect();
        snap
    }

    /// Commit number `i` of a made-up history, newest first.
    pub fn fake_commit(i: usize) -> LogEntry {
        LogEntry {
            hash: format!("{i:040x}"),
            short: format!("{i:07x}"),
            author: "Ada Lovelace".into(),
            time: 1_700_000_000 - i as i64 * 3600,
            date: "2023-11-14 22:13".into(),
            // Every fiftieth commit is a release.
            tags: if i % 50 == 7 {
                vec![format!("v{i}")]
            } else {
                Vec::new()
            },
            subject: format!("Commit number {i}"),
            merge: false,
            root: false,
            parent: None,
        }
    }

    impl Backend for FakeBackend {
        fn probe(&self, _dir: &Path, _fresh: bool) -> Result<Snapshot, ProbeError> {
            self.snapshot
                .lock()
                .unwrap()
                .clone()
                .ok_or(ProbeError::NotARepo)
        }
        fn chips(&self, query: &ChipQuery) -> crate::domain::services::Chips {
            self.chip_reads.lock().unwrap().push(query.clone());
            crate::domain::services::Chips {
                chips: vec![ServiceChip {
                    text: format!("PR {}", query.branch),
                    light: crate::domain::services::Light::Green,
                    url: Some("https://example.org/pr".into()),
                    hint: String::new(),
                }],
                merged: self.merged.lock().unwrap().clone(),
            }
        }

        fn on_upstream(&self, _dir: &Path, hash: &str) -> bool {
            self.pushed.lock().unwrap().iter().any(|h| h == hash)
        }

        /// A meld is recorded with the runs, as `meld <hash> <file>`.
        fn meld(&self, dir: &Path, hash: &str, file: &str) -> io::Result<ProcessOutput> {
            let args = vec!["meld".to_owned(), hash.to_owned(), file.to_owned()];
            self.runs.lock().unwrap().push((dir.to_path_buf(), args));
            Ok(ProcessOutput {
                exit_code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            })
        }

        /// A way back to main is recorded with the runs, as
        /// `back <remote> <old> <what local changes do>`.
        fn back_to_main(&self, dir: &Path, back: &BackToMain) -> io::Result<ProcessOutput> {
            let args = vec![
                "back".to_owned(),
                back.remote.clone(),
                back.old.clone(),
                format!("{:?}", back.changes),
            ];
            self.runs.lock().unwrap().push((dir.to_path_buf(), args));
            Ok(ProcessOutput {
                exit_code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            })
        }

        /// Every commit has a message of two paragraphs that name it.
        fn meld_facts(&self, _dir: &Path, hash: &str, parent: &str) -> Option<MeldFacts> {
            let message = |hash: &str| format!("Subject of {hash}\n\nBody of {hash}.");
            Some(MeldFacts {
                pushed: self.pushed.lock().unwrap().iter().any(|h| h == parent),
                parent_message: message(parent),
                message: message(hash),
            })
        }

        fn apply_commit(&self, dir: &Path, source: &Path, hash: &str) -> io::Result<ProcessOutput> {
            let args = vec![
                "apply".to_owned(),
                source.display().to_string(),
                hash.to_owned(),
            ];
            self.runs.lock().unwrap().push((dir.to_path_buf(), args));
            Ok(ProcessOutput {
                exit_code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            })
        }
        fn run(&self, dir: &Path, args: &[String]) -> io::Result<ProcessOutput> {
            self.runs
                .lock()
                .unwrap()
                .push((dir.to_path_buf(), args.to_vec()));
            Ok(ProcessOutput {
                exit_code: Some(0),
                stdout: format!("ran {}", args.join(" ")),
                stderr: String::new(),
            })
        }
        fn fetch(&self, dir: &Path) -> io::Result<ProcessOutput> {
            let args: Vec<String> = FETCH_ARGS.iter().map(|s| s.to_string()).collect();
            self.run(dir, &args)
        }
        fn run_shell(&self, dir: &Path, line: &str) -> io::Result<ProcessOutput> {
            self.shell_runs
                .lock()
                .unwrap()
                .push((dir.to_path_buf(), line.to_owned()));
            Ok(ProcessOutput {
                exit_code: Some(0),
                stdout: format!("shell {line}"),
                stderr: String::new(),
            })
        }
        fn list_commands(&self, _dir: &Path) -> (Vec<String>, Vec<String>) {
            (
                vec!["pull".into(), "push".into(), "status".into()],
                vec!["pull".into(), "push".into(), "status".into()],
            )
        }
        fn options(&self, _dir: &Path, _command: &str) -> Vec<String> {
            vec!["--rebase".into()]
        }
        fn details(&self, _dir: &Path, commits: usize) -> Result<Details, String> {
            *self.details_read.lock().unwrap() += 1;
            let mut details = self.details.lock().unwrap().clone();
            // A history as long as `log_length`, when that is set.
            if let Some(details) = &mut details
                && let length = *self.log_length.lock().unwrap()
                && length > 0
            {
                let count = commits.max(crate::domain::details::LOG_PAGE).min(length);
                details.commits = (0..count).map(fake_commit).collect();
            }
            details.ok_or_else(|| "not a git repository".to_owned())
        }
        fn branches(&self, _dir: &Path) -> Result<crate::domain::branches::BranchesData, String> {
            self.branches
                .lock()
                .unwrap()
                .clone()
                .ok_or_else(|| "no branches".to_owned())
        }
        fn commit_messages(&self, _dir: &Path) -> Result<Vec<String>, String> {
            Ok(vec!["Earlier\n\nWith a body.".into(), "First".into()])
        }
        fn remote_tags(
            &self,
            _dir: &Path,
            _remote: &str,
        ) -> Result<Vec<crate::domain::tags::RemoteTag>, String> {
            self.remote_tags
                .lock()
                .unwrap()
                .clone()
                .ok_or_else(|| "no remote".to_owned())
        }
        fn branch_log(
            &self,
            _dir: &Path,
            name: &str,
        ) -> Result<Vec<crate::domain::graph::GraphCommit>, String> {
            self.branch_logs.lock().unwrap().push(name.to_owned());
            Ok(vec![crate::domain::graph::GraphCommit {
                hash: name.to_owned(),
                parents: vec![],
                author: "Ada".into(),
                subject: format!("tip of {name}"),
            }])
        }
        fn graph(&self, _dir: &Path, with_old: bool) -> Result<GraphData, String> {
            *self.graphs_read.lock().unwrap() += 1;
            let mut graph = self.graph.lock().unwrap().clone();
            if let Some(graph) = &mut graph
                && with_old
            {
                graph.refs.push(crate::domain::graph::GraphRef {
                    name: "origin/ancient".into(),
                    kind: crate::domain::graph::RefKind::Remote,
                    hash: graph
                        .commits
                        .last()
                        .map(|c| c.hash.clone())
                        .unwrap_or_default(),
                    time: 0,
                });
            }
            graph.ok_or_else(|| "no graph".to_owned())
        }
        fn log(&self, _dir: &Path, skip: usize) -> Result<Vec<LogEntry>, String> {
            let length = *self.log_length.lock().unwrap();
            if length == usize::MAX {
                return Err("history unreadable".to_owned());
            }
            let end = length.min(skip + crate::domain::details::LOG_PAGE);
            Ok((skip..end).map(fake_commit).collect())
        }
        fn diff(&self, _dir: &Path, target: &DiffTarget) -> Result<String, String> {
            Ok(match target {
                DiffTarget::File(file) => match file.kind {
                    crate::domain::details::ChangeKind::Added => {
                        "+++ b/new\n@@ -0,0 +1 @@\n+fresh line".to_owned()
                    }
                    crate::domain::details::ChangeKind::Deleted => {
                        "--- a/old\n@@ -1 +0,0 @@\n-gone line".to_owned()
                    }
                    _ => format!("--- a/{0}\n+++ b/{0}\n-old\n+new", file.path),
                },
                // The commit `bbbbcccc` was committed by somebody else;
                // `eeeeffff` is a merge.
                DiffTarget::Commit(hash) => {
                    let committer = if hash == "bbbbcccc" {
                        "Grace Hopper\0grace@example.org"
                    } else {
                        "Ada Lovelace\0ada@example.org"
                    };
                    let parents = if hash == "eeeeffff" {
                        "bbbbcccc aaaabbbb"
                    } else {
                        "bbbbcccc"
                    };
                    format!(
                        "{hash}\0{parents}\0Ada Lovelace\0ada@example.org\0{committer}\x002026-11-12 20:03\0HEAD -> main, tag: v9\0Fix the thing\n\nBecause it was broken.\n\0\0\n:100644 100644 1111111 2222222 M\0src/main.rs\0:000000 100644 0000000 3333333 A\0docs/new.md\x003\t1\tsrc/main.rs\x0012\t0\tdocs/new.md\0"
                    )
                }
                DiffTarget::CommitFile { path, .. } => {
                    format!("--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-before\n+after in {path}")
                }
            })
        }
    }

    /// Desktop that opens nothing and records what it was asked to open.
    #[derive(Default)]
    pub struct FakeDesktop {
        pub files: Mutex<Vec<PathBuf>>,
        pub urls: Mutex<Vec<String>>,
        /// The size of every music passage handed to the player.
        pub music: Mutex<Vec<usize>>,
        /// Every WAV handed to the player, as it was at that moment.
        pub played: Mutex<Vec<(PathBuf, Vec<u8>)>>,
        /// Folder and configured command of every terminal asked for.
        pub terminals: Mutex<Vec<(PathBuf, String)>>,
        pub fail: bool,
    }

    impl Desktop for FakeDesktop {
        fn open_file(&self, file: &Path) -> io::Result<()> {
            if self.fail {
                return Err(io::Error::other("no opener"));
            }
            self.files.lock().unwrap().push(file.to_path_buf());
            Ok(())
        }
        fn play(&self, file: &Path) -> io::Result<()> {
            if self.fail {
                return Err(io::Error::other("no audio player found"));
            }
            let wav = std::fs::read(file)?;
            self.played.lock().unwrap().push((file.to_path_buf(), wav));
            Ok(())
        }
        fn play_wait(&self, file: &Path, stop: &std::sync::atomic::AtomicBool) -> io::Result<()> {
            if self.fail {
                return Err(io::Error::other("no audio player found"));
            }
            self.music.lock().unwrap().push(std::fs::read(file)?.len());
            // The passage "plays" until the music is stopped.
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(())
        }
        fn open_url(&self, url: &str) -> io::Result<()> {
            if self.fail {
                return Err(io::Error::other("no browser"));
            }
            self.urls.lock().unwrap().push(url.to_owned());
            Ok(())
        }
        fn open_terminal(&self, dir: &Path, configured: &str) -> io::Result<()> {
            if self.fail {
                return Err(io::Error::other("no terminal"));
            }
            let asked = (dir.to_path_buf(), configured.to_owned());
            self.terminals.lock().unwrap().push(asked);
            Ok(())
        }
    }

    pub fn app_with(backend: Arc<FakeBackend>, paths: Option<Paths>) -> App {
        app_on(backend, Arc::default(), paths)
    }

    pub fn app_on(
        backend: Arc<FakeBackend>,
        desktop: Arc<FakeDesktop>,
        paths: Option<Paths>,
    ) -> App {
        app_on_front(backend, desktop, paths)
    }

    /// An app on fakes, for the front end whose state is `G`. Its scratch
    /// folder is one no other test or app uses.
    pub fn app_on_front<G: Default>(
        backend: Arc<FakeBackend>,
        desktop: Arc<FakeDesktop>,
        paths: Option<Paths>,
    ) -> App<G> {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut app = App::new(
            Ok(Config::default()),
            paths,
            History::default(),
            backend,
            desktop,
            Arc::new(|| {}),
        );
        app.scratch = scratch_dir().join(format!("test-{n}"));
        app
    }

    /// Wait until `done` holds, applying events meanwhile.
    pub fn settle<G: Default>(app: &mut App<G>, done: impl Fn(&App<G>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(app) {
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
            app.handle_events();
        }
    }

    fn repo_dirs(names: &[&str]) -> (tempfile::TempDir, Vec<PathBuf>) {
        let dir = tempfile::tempdir().unwrap();
        let paths = names
            .iter()
            .map(|n| {
                let p = dir.path().join(n);
                std::fs::create_dir_all(p.join(".git")).unwrap();
                std::fs::write(p.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
                p.canonicalize().unwrap()
            })
            .collect();
        (dir, paths)
    }

    #[test]
    fn add_scans_sorts_and_reports_duplicates() {
        let (dir, paths) = repo_dirs(&["zeta", "alpha", "org/beta"]);
        let mut app = app_with(Arc::default(), None);
        app.add_folder(dir.path());
        let names: Vec<_> = app.cards.iter().map(|c| c.path.clone()).collect();
        assert_eq!(
            names,
            vec![paths[1].clone(), paths[2].clone(), paths[0].clone()]
        );
        assert_eq!(app.config.repos, names);
        assert!(app.toasts.is_empty());

        app.add_folder(&paths[0]);
        assert_eq!(app.cards.len(), 3);
        assert_eq!(app.toasts.last().unwrap().text, "1 already on board");
    }

    #[test]
    fn folder_picker_result_is_taken_once() {
        let (dir, paths) = repo_dirs(&["picked"]);
        let mut app = app_with(Arc::default(), None);
        let folder = dir.path().to_path_buf();
        app.open_folder_picker(move || Some(folder));
        // A second click while the dialog is open is ignored.
        app.open_folder_picker(|| panic!("second dialog opened"));
        let deadline = Instant::now() + Duration::from_secs(5);
        let picked = loop {
            if let Some(p) = app.take_picked_folder() {
                break p;
            }
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
        };
        app.add_folder(&picked);
        assert_eq!(app.config.repos, paths);
        assert_eq!(app.take_picked_folder(), None);

        app.open_folder_picker(|| None);
        while app.picker.is_some() {
            assert!(Instant::now() < deadline, "timed out");
            assert_eq!(app.take_picked_folder(), None);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn add_empty_folder_toasts() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app_with(Arc::default(), None);
        app.add_folder(dir.path());
        assert!(app.cards.is_empty());
        assert!(app.toasts[0].text.starts_with("No git repository found"));
    }

    #[test]
    fn removed_cards_leave_the_board_and_their_marks() {
        let (dir, paths) = repo_dirs(&["a", "b", "c"]);
        let mut app = app_with(Arc::default(), None);
        app.add_folder(dir.path());
        app.marked.insert(paths[0].clone());
        app.marked.insert(paths[1].clone());
        app.remove_cards(&paths[..1]);
        assert_eq!(app.cards.len(), 2);
        assert!(!app.marked.contains(&paths[0]));
        let marked = app.marked_repos();
        app.remove_cards(&marked);
        assert_eq!(app.config.repos, vec![paths[2].clone()]);
        assert!(app.marked.is_empty());
        // Files on disk are untouched.
        assert!(paths.iter().all(|p| p.exists()));
        // A removed repository comes back with its folder.
        app.add_folder(dir.path());
        assert_eq!(app.cards.len(), 3);
    }

    #[test]
    fn hidden_repositories_stay_away_until_they_are_unhidden() {
        let (dir, paths) = repo_dirs(&["a", "b", "c"]);
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.add_folder(dir.path());
        app.new_favorite(vec![paths[0].clone(), paths[1].clone()]);
        app.favorite_dialog.as_mut().unwrap().draft.name = "f".into();
        app.save_favorite();
        app.marked.insert(paths[0].clone());

        app.hide_cards(&paths[..2]);
        app.hide_cards(&paths[..1]);
        assert_eq!(app.config.hidden, paths[..2].to_vec(), "each once");
        assert_eq!(app.config.repos, vec![paths[2].clone()]);
        assert!(app.marked.is_empty());
        assert_eq!(
            app.config.favorites[0].repos.len(),
            2,
            "favorites keep them"
        );

        // The parent folder again: the hidden ones are left out, and said so.
        app.toasts.clear();
        app.add_folder(dir.path());
        assert_eq!(app.cards.len(), 1);
        let texts: Vec<_> = app.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "1 already on board",
                "2 hidden, left out (Settings unhides)"
            ]
        );

        // Nothing runs on a hidden repository: no card, so no poll or fetch.
        let fetch_interval = Duration::from_secs(app.config.effective_fetch_interval_secs());
        app.tick(Instant::now() + fetch_interval + Duration::from_secs(1));
        settle(&mut app, |a| a.cards[0].probe.is_some());
        assert!(backend.runs.lock().unwrap().iter().all(|r| r.0 == paths[2]));

        // Picking a hidden repository itself brings it back.
        app.add_folder(&paths[0]);
        assert_eq!(app.config.hidden, vec![paths[1].clone()]);
        assert_eq!(app.cards.len(), 2);

        app.unhide(&paths[1]);
        app.unhide(Path::new("/not/hidden"));
        assert!(app.config.hidden.is_empty());
        let on_board: Vec<_> = app.cards.iter().map(|c| c.path.clone()).collect();
        assert_eq!(on_board, paths, "in board order");
        assert_eq!(app.config.repos, paths);

        app.hide_cards(&paths);
        assert!(app.cards.is_empty());
        app.unhide_all();
        assert_eq!(app.config.repos, paths);
        assert!(app.config.hidden.is_empty());
    }

    #[test]
    fn mark_filters() {
        let mut app = app_with(Arc::default(), None);
        let dirty = Counts {
            modified: 1,
            ..Counts::default()
        };
        let behind = Upstream::Tracking {
            ahead: 0,
            behind: 2,
        };
        let ahead = Upstream::Tracking {
            ahead: 1,
            behind: 0,
        };
        for (name, snap) in [
            ("ahead", snapshot(Counts::default(), ahead, &[])),
            ("clean", snapshot(Counts::default(), Upstream::None, &[])),
            ("dirty", snapshot(dirty, Upstream::None, &[])),
            ("behind", snapshot(Counts::default(), behind, &[])),
        ] {
            let mut card = Card::new(PathBuf::from(format!("/{name}")));
            card.probe = Some(Ok(snap));
            app.cards.push(card);
        }
        app.press_mark(MarkBy::Dirty, false);
        assert_eq!(app.marked_repos(), vec![PathBuf::from("/dirty")]);
        app.press_mark(MarkBy::Behind, false);
        assert_eq!(app.marked_repos(), vec![PathBuf::from("/behind")]);
        app.press_mark(MarkBy::Ahead, false);
        assert_eq!(app.marked_repos(), vec![PathBuf::from("/ahead")]);
        app.press_mark(MarkBy::All, false);
        assert_eq!(app.marked.len(), 4);
        // Pressed again, a button does the same; it never turns round.
        app.press_mark(MarkBy::All, false);
        assert_eq!(app.marked.len(), 4);
        // The opposite of all is none.
        app.press_mark(MarkBy::All, true);
        assert!(app.marked.is_empty());
    }

    #[test]
    fn a_filter_button_filters_the_board_like_a_radio_button() {
        let mut app = app_with(Arc::default(), None);
        let dirty = Counts {
            staged: 1,
            ..Counts::default()
        };
        for (name, counts) in [("a", dirty), ("b", Counts::default()), ("web", dirty)] {
            let mut card = Card::new(PathBuf::from(format!("/{name}")));
            card.probe = Some(Ok(snapshot(counts, Upstream::None, &[])));
            app.cards.push(card);
        }
        let shown = |app: &App| -> Vec<String> {
            app.shown_cards()
                .iter()
                .map(|c| c.path.display().to_string())
                .collect()
        };
        assert_eq!(app.filtered_by(), MarkBy::All, "it starts on all");
        assert_eq!(app.filter_count(MarkBy::All), 3);
        assert_eq!(app.filter_count(MarkBy::Dirty), 2);
        assert_eq!(app.filter_count(MarkBy::Behind), 0);
        app.filter_by(MarkBy::Dirty);
        assert_eq!(app.filtered_by(), MarkBy::Dirty);
        assert_eq!(shown(&app), ["/a", "/web"]);
        // The same button again changes nothing.
        app.filter_by(MarkBy::Dirty);
        assert_eq!(app.filtered_by(), MarkBy::Dirty);
        // A mark button never changes the filter and marks what is shown.
        app.press_mark(MarkBy::All, false);
        assert_eq!(app.filtered_by(), MarkBy::Dirty);
        assert_eq!(app.marked_repos().len(), 2);

        // Live: a card that is clean now leaves, one that is dirty comes.
        app.cards[0].probe = Some(Ok(snapshot(Counts::default(), Upstream::None, &[])));
        assert_eq!(shown(&app), ["/web"]);
        app.cards[1].probe = Some(Ok(snapshot(dirty, Upstream::None, &[])));
        assert_eq!(shown(&app), ["/b", "/web"]);

        // It works together with the text filter, and so do the counts.
        app.filter = "we".into();
        assert_eq!(shown(&app), ["/web"]);
        assert_eq!(app.filter_count(MarkBy::All), 1);
        assert_eq!(app.filter_count(MarkBy::Dirty), 1);
        app.filter.clear();

        // Another button takes the filter over; all shows all again.
        app.filter_by(MarkBy::Behind);
        assert_eq!(app.status_filter, Some(MarkBy::Behind));
        assert!(shown(&app).is_empty());
        app.filter_by(MarkBy::All);
        assert_eq!(app.status_filter, None);
        assert_eq!(shown(&app).len(), 3);
    }

    #[test]
    fn a_merged_pull_request_counts_as_gone_and_deletes_its_branch() {
        let backend = Arc::new(FakeBackend::default());
        *backend.merged.lock().unwrap() = Some(MergedPr {
            number: 12,
            url: String::new(),
            head: "abc123".into(),
        });
        let mut app = app_with(backend.clone(), None);
        app.cards.push(Card::new("/r".into()));
        let tracking = Upstream::Tracking {
            ahead: 0,
            behind: 0,
        };
        let mut snap = snapshot(Counts::default(), tracking, &["main", "topic"]);
        snap.status.head = Head::Branch("topic".into());
        snap.status.tracking = Some("origin/topic".into());
        snap.remotes = vec![crate::domain::remote::Remote {
            name: "origin".into(),
            url: "git@github.com:o/r.git".into(),
        }];
        assert_eq!(app.filter_count(MarkBy::Gone), 0);
        app.handle_event(Event::Probed {
            repo: "/r".into(),
            result: Box::new(Ok(snap)),
            cause: ProbeCause::Poll,
        });
        settle(&mut app, |a| a.cards[0].merged.is_some());
        assert_eq!(app.filter_count(MarkBy::Gone), 1);
        assert!(app.cards[0].shown_merged().is_some());
        let (run, _) = app.back_run(Path::new("/r"), LocalChanges::Stop).unwrap();
        assert!(
            run.command.ends_with("git branch -D topic"),
            "{}",
            run.command
        );
        // On the main branch the merged pull request is not shown.
        if let Some(Ok(snap)) = app.cards[0].probe.as_mut() {
            snap.status.head = Head::Branch("main".into());
            snap.remote_heads = vec!["origin/main".into()];
        }
        assert!(app.cards[0].shown_merged().is_none());
    }

    #[test]
    fn the_chips_are_read_for_the_tracked_branch_and_read_again_when_it_changes() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.cards.push(Card::new("/r".into()));
        let tracked = |branch: &str, tracking: Option<&str>| {
            let mut snap = snapshot(Counts::default(), Upstream::None, &[]);
            snap.status.head = Head::Branch(branch.into());
            snap.status.tracking = tracking.map(str::to_owned);
            snap.remotes = vec![
                crate::domain::remote::Remote {
                    name: "origin".into(),
                    url: "git@github.com:o/r.git".into(),
                },
                crate::domain::remote::Remote {
                    name: "fork".into(),
                    url: "https://github.com/me/r".into(),
                },
            ];
            Event::Probed {
                repo: "/r".into(),
                result: Box::new(Ok(snap)),
                cause: ProbeCause::Poll,
            }
        };
        let reads = |b: &FakeBackend| -> Vec<String> {
            b.chip_reads
                .lock()
                .unwrap()
                .iter()
                .map(|q| format!("{} {} {}", q.host, q.path, q.branch))
                .collect()
        };
        // The first probe reads them, for the branch the upstream names.
        app.handle_event(tracked("local", Some("fork/feature/x")));
        settle(&mut app, |a| !a.cards[0].chips.is_empty());
        assert_eq!(reads(&backend), ["github.com me/r feature/x"]);
        assert_eq!(app.cards[0].chips[0].text, "PR feature/x");
        // The same again reads nothing; another branch reads them again,
        // without an upstream on origin and the local name.
        app.handle_event(tracked("local", Some("fork/feature/x")));
        app.handle_event(tracked("main", None));
        settle(&mut app, |_| reads(&backend).len() == 2);
        assert_eq!(reads(&backend)[1], "github.com o/r main");
        // A push reads them when it ends.
        let id = app.log.start("push", &[PathBuf::from("/r")]);
        app.push_runs.insert(id);
        app.handle_event(Event::Section {
            run: id,
            repo: "/r".into(),
            state: SectionState::Done(ProcessOutput {
                exit_code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            }),
        });
        settle(&mut app, |_| reads(&backend).len() == 3);
        // Every service off: nothing is read, and the chips go.
        app.config.chips_github = false;
        app.config.chips_gitlab = false;
        app.config.chips_bitbucket = false;
        app.read_chips(&[PathBuf::from("/r")]);
        assert!(app.cards[0].chips.is_empty());
        assert_eq!(reads(&backend).len(), 3);
    }

    #[test]
    fn a_push_run_is_known_by_its_git_arguments() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend, None);
        app.cards.push(Card::new("/r".into()));
        app.start_run("push", vec![PathBuf::from("/r")]);
        app.start_run("fetch", vec![PathBuf::from("/r")]);
        assert_eq!(app.push_runs.len(), 1);
    }

    #[test]
    fn a_status_filter_marks_what_it_shows_now_and_later() {
        let mut app = app_with(Arc::default(), None);
        let dirty = Counts {
            modified: 1,
            ..Counts::default()
        };
        for (name, counts) in [
            ("a", dirty),
            ("b", Counts::default()),
            ("c", Counts::default()),
        ] {
            let mut card = Card::new(PathBuf::from(format!("/{name}")));
            card.probe = Some(Ok(snapshot(counts, Upstream::None, &[])));
            app.cards.push(card);
        }
        let probed = |repo: &str, counts| Event::Probed {
            repo: repo.into(),
            result: Box::new(Ok(snapshot(counts, Upstream::None, &[]))),
            cause: ProbeCause::Poll,
        };
        let marked = |app: &App| -> Vec<String> {
            app.marked.iter().map(|p| p.display().to_string()).collect()
        };
        // A hidden card loses its mark, the shown ones get one.
        app.marked.insert("/c".into());
        app.filter_by(MarkBy::Dirty);
        assert_eq!(marked(&app), ["/a"]);
        // Unmarked by hand, it stays unmarked while it stays dirty.
        app.toggle_mark("/a".into());
        app.handle_event(probed("/a", dirty));
        assert!(marked(&app).is_empty());
        // A card that turns dirty comes and is marked; one that is clean
        // again leaves and loses its mark.
        app.handle_event(probed("/b", dirty));
        assert_eq!(marked(&app), ["/b"]);
        app.handle_event(probed("/b", Counts::default()));
        assert!(marked(&app).is_empty());
        // One the name filter hides is not marked when it fits.
        app.filter = "zzz".into();
        app.handle_event(probed("/c", dirty));
        assert!(marked(&app).is_empty());
        app.filter.clear();
        // All marks nothing and leaves the marks as they are.
        app.marked.insert("/a".into());
        app.filter_by(MarkBy::All);
        assert_eq!(marked(&app), ["/a"]);
        app.handle_event(probed("/b", dirty));
        assert_eq!(marked(&app), ["/a"]);
    }

    #[test]
    fn a_mark_button_marks_what_fits_or_with_the_opposite_what_does_not() {
        let mut app = app_with(Arc::default(), None);
        let dirty = Counts {
            staged: 1,
            ..Counts::default()
        };
        for (name, counts) in [
            ("a", dirty),
            ("b", Counts::default()),
            ("c", Counts::default()),
        ] {
            let mut card = Card::new(PathBuf::from(format!("/{name}")));
            card.probe = Some(Ok(snapshot(counts, Upstream::None, &[])));
            app.cards.push(card);
        }
        let marked = |app: &App| -> Vec<String> {
            app.marked_repos()
                .iter()
                .map(|p| p.display().to_string())
                .collect()
        };
        app.press_mark(MarkBy::Dirty, false);
        assert_eq!(marked(&app), ["/a"]);
        app.press_mark(MarkBy::Dirty, false);
        assert_eq!(marked(&app), ["/a"], "again: the same");
        app.press_mark(MarkBy::Dirty, true);
        assert_eq!(marked(&app), ["/b", "/c"]);
        // A card clicked by hand changes nothing about the next press.
        app.toggle_mark("/a".into());
        app.press_mark(MarkBy::Dirty, true);
        assert_eq!(marked(&app), ["/b", "/c"]);
    }

    #[test]
    fn cards_hidden_by_the_filter_keep_their_mark_but_nothing_touches_them() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.cards = ["/x/etl-load", "/x/etl-store", "/x/web"]
            .into_iter()
            .map(|p| Card::new(p.into()))
            .collect();
        app.press_mark(MarkBy::All, false);
        app.filter = "ETL".into();
        let etl = vec![PathBuf::from("/x/etl-load"), PathBuf::from("/x/etl-store")];
        assert_eq!(app.marked_repos(), etl);

        // Command line and toolbar buttons run in the shown cards only.
        app.run_cli_line("status");
        app.run_button_on_marked(2);
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 4);
        let ran: BTreeSet<PathBuf> = backend
            .runs
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.0.clone())
            .collect();
        assert_eq!(ran, etl.iter().cloned().collect());

        // Marking touches the shown cards only: the hidden mark stays.
        app.press_mark(MarkBy::All, true);
        assert_eq!(app.marked, BTreeSet::from([PathBuf::from("/x/web")]));
        app.marked.clear();
        app.press_mark(MarkBy::All, false);
        assert_eq!(app.marked, etl.iter().cloned().collect());

        // Removing the marked cards leaves a marked card the filter hides.
        app.marked.insert("/x/web".into());
        let marked = app.marked_repos();
        app.remove_cards(&marked);
        assert_eq!(app.config.repos, vec![PathBuf::from("/x/web")]);
        app.filter.clear();
        assert_eq!(app.marked_repos(), vec![PathBuf::from("/x/web")]);
    }

    #[test]
    fn output_opens_as_a_text_file_that_goes_away_with_the_app() {
        let backend = Arc::new(FakeBackend::default());
        let desktop = Arc::new(FakeDesktop::default());
        let mut app = app_on(backend.clone(), desktop.clone(), None);
        app.cards = vec![Card::new("/x/a".into()), Card::new("/x/b".into())];
        app.start_run("status", vec!["/x/a".into(), "/x/b".into()]);
        // Not while it runs: the gate of the fake is open, so wait for it.
        settle(&mut app, |a| a.log.last().unwrap().outcome().is_some());
        app.open_output(0, None);
        app.open_output(0, Some(Path::new("/x/b")));
        app.open_output(7, None);
        let files = desktop.files.lock().unwrap().clone();
        assert_eq!(
            files,
            vec![
                app.scratch.join("output-0.txt"),
                app.scratch.join("output-0-b.txt")
            ]
        );
        assert_eq!(
            std::fs::read_to_string(&files[0]).unwrap(),
            "git status\n\n== /x/a (exit 0) ==\nran status\n\n== /x/b (exit 0) ==\nran status\n"
        );
        assert_eq!(
            std::fs::read_to_string(&files[1]).unwrap(),
            "git status\n\n== /x/b (exit 0) ==\nran status\n"
        );
        assert!(app.toasts.is_empty());
        let scratch = app.scratch.clone();
        drop(app);
        assert!(!scratch.exists());
    }

    #[test]
    fn a_failing_opener_is_reported() {
        let desktop = Arc::new(FakeDesktop {
            fail: true,
            ..FakeDesktop::default()
        });
        let mut app = app_on(Arc::default(), desktop, None);
        app.start_run("status", vec!["/x/a".into()]);
        settle(&mut app, |a| a.log.last().unwrap().outcome().is_some());
        app.open_output(0, None);
        assert_eq!(
            app.toasts.last().unwrap().text,
            "Cannot open the output: no opener"
        );
        app.open_url("https://example.org");
        assert_eq!(
            app.toasts.last().unwrap().text,
            "Cannot open https://example.org: no browser"
        );
        app.open_terminal(Path::new("/x/a"));
        assert_eq!(
            app.toasts.last().unwrap().text,
            "Cannot open a terminal: no terminal"
        );
    }

    #[test]
    fn favorites_group_cards_and_the_active_one_hides_the_rest() {
        let mut app = app_with(Arc::default(), None);
        app.cards = ["/x/etl-load", "/x/etl-store", "/x/web"]
            .into_iter()
            .map(|p| Card::new(p.into()))
            .collect();
        let etl = vec![PathBuf::from("/x/etl-load"), PathBuf::from("/x/etl-store")];

        // An unmarked card is the target alone; a marked one brings the marked.
        assert_eq!(
            app.menu_targets(Path::new("/x/web")),
            vec![PathBuf::from("/x/web")]
        );
        app.marked.extend(etl.iter().cloned());
        assert_eq!(
            app.menu_targets(Path::new("/x/web")),
            vec![PathBuf::from("/x/web")]
        );
        assert_eq!(app.menu_targets(Path::new("/x/etl-load")), etl);

        app.new_favorite(etl.clone());
        app.save_favorite();
        assert!(app.favorite_dialog.is_some(), "no name: the dialog stays");
        app.favorite_dialog.as_mut().unwrap().draft.name = "ETL".into();
        app.save_favorite();
        assert!(app.favorite_dialog.is_none());
        assert_eq!(app.config.favorites[0].repos, etl);

        app.new_favorite(vec![]);
        app.favorite_dialog.as_mut().unwrap().draft.name = "Front".into();
        app.save_favorite();
        app.add_to_favorite(1, &[PathBuf::from("/x/web"), PathBuf::from("/x/etl-load")]);
        app.add_to_favorite(9, &etl);

        app.toggle_favorite(1);
        let shown = |app: &App| -> Vec<PathBuf> {
            app.shown_cards().iter().map(|c| c.path.clone()).collect()
        };
        assert_eq!(
            shown(&app),
            vec![PathBuf::from("/x/etl-load"), PathBuf::from("/x/web")]
        );
        // The hidden marked card is not run in; the text filter narrows further.
        assert_eq!(app.marked_repos(), vec![PathBuf::from("/x/etl-load")]);
        app.filter = "web".into();
        assert_eq!(shown(&app), vec![PathBuf::from("/x/web")]);
        app.filter.clear();
        app.toggle_favorite(1);
        assert_eq!(shown(&app).len(), 3);

        app.edit_favorite(1);
        app.edit_favorite(9);
        let dialog = app.favorite_dialog.as_mut().unwrap();
        assert_eq!(
            (dialog.editing, dialog.draft.name.as_str()),
            (Some(1), "Front")
        );
        dialog.draft.color = "pink".into();
        app.save_favorite();
        assert_eq!(app.config.favorites[1].color, "pink");
        assert_eq!(
            app.config.favorites[1].repos.len(),
            2,
            "the repositories stay"
        );

        app.remove_from_favorite(1, &[PathBuf::from("/x/web")]);
        app.remove_from_favorite(9, &etl);
        assert_eq!(
            app.config.favorites[1].repos,
            vec![PathBuf::from("/x/etl-load")]
        );

        // A card that leaves the board leaves its favorites.
        app.remove_cards(&[PathBuf::from("/x/etl-load")]);
        assert_eq!(
            app.config.favorites[0].repos,
            vec![PathBuf::from("/x/etl-store")]
        );
        assert!(app.config.favorites[1].repos.is_empty());
        app.remove_cards(&[PathBuf::from("/x/etl-store")]);
        assert!(app.config.favorites[0].repos.is_empty());

        // Deleting keeps the active favorite the same one.
        app.toggle_favorite(1);
        app.delete_favorite(0);
        app.delete_favorite(9);
        assert_eq!(app.active_favorite, Some(0));
        assert_eq!(app.config.favorites[0].name, "Front");
        app.delete_favorite(0);
        assert_eq!(app.active_favorite, None);
        assert_eq!(shown(&app), vec![PathBuf::from("/x/web")]);
    }

    #[test]
    fn kawaii_moves_cards_only_in_its_theme_and_only_with_focus() {
        let mut app = app_with(Arc::default(), None);
        let path = PathBuf::from("/x/a");
        // Other themes: no clock, no motion, no swing on a mark.
        assert!(!app.advance_kawaii(0.05, true));
        app.toggle_mark(path.clone());
        assert_eq!(app.card_offset(&path, 1), (0.0, 0.0));
        assert_eq!(app.kawaii_clock, 0.0);
        app.toggle_mark(path.clone());
        assert!(app.marked.is_empty());

        app.config.theme = Theme::Kawaii;
        assert!(app.advance_kawaii(0.05, true));
        app.toggle_mark(path.clone());
        assert!(app.advance_kawaii(0.05, true));
        let (swing, bob) = app.card_offset(&path, 1);
        assert!(swing != 0.0 && bob != 0.0, "{swing} {bob}");
        assert_eq!(
            app.card_offset(Path::new("/x/b"), 1).0,
            0.0,
            "only the marked card swings"
        );

        // Without focus the clock stands still: the same picture every frame.
        let frozen = (app.kawaii_clock, app.card_offset(&path, 1));
        for _ in 0..5 {
            assert!(!app.advance_kawaii(0.05, false));
        }
        assert_eq!((app.kawaii_clock, app.card_offset(&path, 1)), frozen);

        // The swing ends; taking the mark off starts none.
        for _ in 0..20 {
            app.advance_kawaii(0.05, true);
        }
        assert_eq!(app.card_offset(&path, 1).0, 0.0);
        app.toggle_mark(path.clone());
        assert_eq!(app.card_offset(&path, 1).0, 0.0);
    }

    #[test]
    fn critters_show_what_happens_on_the_cards() {
        use crate::domain::critters::Mood;
        let mut app = app_with(Arc::default(), None);
        app.cards = (0..8)
            .map(|i| Card::new(format!("/x/{i}").into()))
            .collect();
        let tracking = |ahead, behind| {
            snapshot(
                Counts::default(),
                Upstream::Tracking { ahead, behind },
                &["main"],
            )
        };
        let probed = |repo: &str, snap: Snapshot, cause| Event::Probed {
            repo: repo.into(),
            result: Box::new(Ok(snap)),
            cause,
        };
        for card in 0..8 {
            let repo = format!("/x/{card}");
            app.handle_event(probed(&repo, tracking(0, 0), ProbeCause::Poll));
        }
        // No critters outside the Kawaii theme, whatever happens.
        app.tend_critters();
        app.pet_critter(0);
        app.handle_event(probed("/x/3", tracking(0, 1), ProbeCause::Fetch));
        assert!(app.critters.critters.is_empty());

        app.config.theme = Theme::Kawaii;
        app.tend_critters();
        assert_eq!(app.critters.critters.len(), 2);
        let on = |app: &App, repo: &str| -> Vec<Mood> {
            let at = |c: &&crate::domain::critters::Critter| c.home == Path::new(repo);
            app.critters
                .critters
                .iter()
                .filter(at)
                .map(|c| c.mood)
                .collect()
        };
        // A remote commit: one hops onto that card and looks up.
        app.handle_event(probed("/x/3", tracking(0, 2), ProbeCause::Fetch));
        assert_eq!(on(&app, "/x/3"), [Mood::LookUp]);
        assert!(app.advance_kawaii(0.033, false), "and the picture moves");
        // A local commit on the card it sits on: a dance.
        app.handle_event(probed("/x/3", tracking(1, 2), ProbeCause::Poll));
        assert_eq!(on(&app, "/x/3"), [Mood::Dance]);
        // What the user's own command did is no news.
        app.handle_event(probed("/x/3", tracking(2, 2), ProbeCause::Command));
        assert_eq!(on(&app, "/x/3"), [Mood::Dance]);
        // A failed fetch: hanging ears.
        app.handle_event(Event::Fetched {
            repo: "/x/3".into(),
            error: Some(FetchError::from_message("auth failed".into())),
        });
        assert_eq!(on(&app, "/x/3"), [Mood::Droop]);
        // A click pets, and keeps the picture moving without focus.
        while app.advance_kawaii(0.033, false) {}
        app.pet_critter(1);
        assert_eq!(app.critters.critters[1].mood, Mood::Pet);
        assert!(app.advance_kawaii(0.033, false));

        // A filter that hides its card moves a critter to one that shows.
        app.filter = "7".into();
        app.tend_critters();
        assert!(
            app.critters
                .critters
                .iter()
                .all(|c| c.home == Path::new("/x/7"))
        );
        // Another theme sends them away.
        app.config.theme = Theme::Dark;
        app.advance_kawaii(0.033, true);
        assert!(app.critters.critters.is_empty());
    }

    #[test]
    fn a_command_that_ends_well_throws_confetti_in_the_kawaii_theme() {
        use crate::domain::output::SectionState;
        let mut app = app_with(Arc::default(), None);
        app.cards = vec![Card::new("/x/a".into()), Card::new("/x/b".into())];
        let ended = |repo: &str, exit_code| Event::Section {
            run: 1,
            repo: repo.into(),
            state: SectionState::Done(ProcessOutput {
                exit_code: Some(exit_code),
                stdout: String::new(),
                stderr: String::new(),
            }),
        };
        app.handle_event(ended("/x/a", 0));
        assert!(app.bursts.is_empty(), "not in a plain theme");

        app.config.theme = Theme::Kawaii;
        app.handle_event(Event::Section {
            run: 1,
            repo: "/x/a".into(),
            state: SectionState::Running,
        });
        app.handle_event(ended("/x/a", 1));
        app.handle_event(Event::Section {
            run: 1,
            repo: "/x/a".into(),
            state: SectionState::SpawnFailed("no git".into()),
        });
        app.handle_event(ended("/x/gone", 0));
        assert!(app.bursts.is_empty(), "nothing to celebrate");
        app.handle_event(ended("/x/b", 0));
        assert_eq!(app.bursts, [(PathBuf::from("/x/b"), app.kawaii_clock)]);
        // It flies also in a window without focus, and is over after a
        // good second.
        let mut frames = 0;
        while !app.bursts.is_empty() {
            assert!(app.advance_kawaii(0.033, false));
            frames += 1;
        }
        assert!((30..=36).contains(&frames), "{frames}");
        // A failed fetch in the background throws none; another theme
        // sweeps up.
        app.handle_event(ended("/x/a", 0));
        app.config.theme = Theme::Light;
        app.advance_kawaii(0.033, true);
        assert!(app.bursts.is_empty());
    }

    #[test]
    fn a_change_on_a_card_wakes_the_kawaii_theme_without_focus() {
        let mut app = app_with(Arc::default(), None);
        app.config.theme = Theme::Kawaii;
        app.cards = vec![Card::new("/x/a".into())];
        let clean = snapshot(Counts::default(), Upstream::None, &["main"]);
        let dirty = snapshot(
            Counts {
                modified: 1,
                ..Counts::default()
            },
            Upstream::None,
            &["main"],
        );
        let probed = |snap: &Snapshot| Event::Probed {
            repo: "/x/a".into(),
            result: Box::new(Ok(snap.clone())),
            cause: ProbeCause::Poll,
        };
        // The first probe and an unchanged one wake nothing.
        app.handle_event(probed(&clean));
        app.handle_event(probed(&clean));
        assert!(!app.advance_kawaii(0.033, false));

        // A change runs it for five seconds, then it stands still again.
        app.handle_event(probed(&dirty));
        let mut frames = 0;
        while app.advance_kawaii(0.033, false) {
            frames += 1;
        }
        assert!((150..=154).contains(&frames), "{frames}");
        let clock = app.kawaii_clock;
        assert!(clock > 4.9);
        assert!(!app.advance_kawaii(0.033, false));
        assert_eq!(app.kawaii_clock, clock);

        // So does a fetch error that appears; one that goes away does not.
        let fetched = |error: Option<&str>| Event::Fetched {
            repo: "/x/a".into(),
            error: error.map(|e| FetchError::from_message(e.into())),
        };
        app.handle_event(fetched(Some("auth failed")));
        assert!(app.advance_kawaii(0.033, false));
        // Focus uses the rest up: no burst left over when it is lost again.
        assert!(app.advance_kawaii(0.033, true));
        assert!(!app.advance_kawaii(0.033, false));
        app.handle_event(fetched(Some("auth failed")));
        app.handle_event(fetched(None));
        assert!(!app.advance_kawaii(0.033, false));

        // Other themes are not woken.
        app.config.theme = Theme::Dark;
        app.handle_event(probed(&clean));
        assert!(!app.advance_kawaii(0.033, false));
        app.config.theme = Theme::Kawaii;
        assert!(!app.advance_kawaii(0.033, false));
    }

    #[test]
    fn files_are_staged_from_the_view_and_a_discard_asks_first() {
        use crate::domain::details::ChangeKind;
        use crate::domain::staging::{FileAct, FileState, Staged};
        let backend = Arc::new(FakeBackend::default());
        let state = |index, worktree| FileState { index, worktree };
        *backend.details.lock().unwrap() = Some(Details {
            files: vec![
                FileChange {
                    path: "src/a.rs".into(),
                    kind: ChangeKind::Modified,
                },
                FileChange {
                    path: "src/b.rs".into(),
                    kind: ChangeKind::Modified,
                },
            ],
            states: [
                ("src/a.rs".to_string(), state('M', '.')),
                ("src/b.rs".to_string(), state('.', 'M')),
            ]
            .into_iter()
            .collect(),
            ..Details::default()
        });
        let mut app = app_with(backend.clone(), None);
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        assert_eq!(app.staged_of("src/a.rs"), Staged::All);
        assert_eq!(app.staged_of("src/"), Staged::Partly);

        let read = *backend.details_read.lock().unwrap();
        app.toggle_staged("src/a.rs");
        settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
        let ran = backend.runs.lock().unwrap().last().unwrap().1.join(" ");
        assert_eq!(ran, "--literal-pathspecs reset --quiet -- src/a.rs");
        app.toggle_staged("src/");
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
        let ran = backend.runs.lock().unwrap().last().unwrap().1.join(" ");
        assert_eq!(ran, "--literal-pathspecs add --all -- src/a.rs src/b.rs");

        app.file_act(FileAct::DiscardUnstaged, "src/");
        let pending = app.confirm.clone().expect("a discard asks");
        assert_eq!(pending.repos, [PathBuf::from("/x/a")]);
        let (heading, question) = pending.ask.unwrap();
        assert_eq!(heading, "Discard unstaged changes");
        assert!(question.contains("src/ (2 files)"), "{question}");
        assert_eq!(backend.runs.lock().unwrap().len(), 2, "nothing ran yet");
        app.confirm_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
        let ran = backend.runs.lock().unwrap().last().unwrap().1.join(" ");
        assert_eq!(ran, "--literal-pathspecs restore --worktree -- src/b.rs");
    }

    #[test]
    fn lines_and_hunks_of_the_picked_file_are_staged_and_a_discard_asks_first() {
        use crate::domain::details::ChangeKind;
        use crate::domain::staging::{LinesAct, Section, join_sections};
        let backend = Arc::new(FakeBackend::default());
        let file = FileChange {
            path: "a.txt".into(),
            kind: ChangeKind::Modified,
        };
        *backend.details.lock().unwrap() = Some(Details {
            files: vec![file.clone()],
            ..Details::default()
        });
        let mut app = app_with(backend.clone(), None);
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        let unstaged = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n\
                        @@ -1 +1,3 @@\n one\n+two\n+three\n";
        let staged = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n\
                      @@ -1 +1,2 @@\n one\n+zero\n";
        let view = app.repo_view.as_mut().unwrap();
        view.selected = Some(DiffTarget::File(file));
        view.diff = Some(Ok(join_sections(unstaged, staged)));
        let last_run =
            |backend: &FakeBackend| backend.runs.lock().unwrap().last().unwrap().1.join(" ");
        let patch_of =
            |ran: &str| std::fs::read_to_string(ran.rsplit(' ').next().unwrap()).unwrap();

        // A context line alone is nothing to stage.
        app.lines_act(LinesAct::Stage, &BTreeSet::from([4]));
        assert!(backend.runs.lock().unwrap().is_empty());
        // One added line of the Unstaged section.
        app.lines_act(LinesAct::Stage, &BTreeSet::from([6]));
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
        let ran = last_run(&backend);
        assert!(
            ran.starts_with("apply --whitespace=nowarn --cached /"),
            "{ran}"
        );
        assert!(patch_of(&ran).ends_with("@@ -1,1 +1,2 @@\n one\n+three\n"));
        // The hunk of the Staged section the header heads.
        app.hunk_act(LinesAct::Unstage, 3);
        // The run reads the file again: the fake's diff has no sections.
        settle(&mut app, |a| {
            backend.runs.lock().unwrap().len() == 2
                && matches!(&a.repo_view.as_ref().unwrap().diff, Some(Ok(d)) if !d.contains('\0'))
        });
        let ran = last_run(&backend);
        assert!(ran.contains("--cached -R"), "{ran}");
        assert!(patch_of(&ran).ends_with("@@ -1,1 +1,2 @@\n one\n+zero\n"));

        // A discard asks first and runs only then.
        let view = app.repo_view.as_mut().unwrap();
        view.diff = Some(Ok(join_sections(unstaged, staged)));
        app.hunk_act(LinesAct::Discard, 5);
        let pending = app.confirm.clone().expect("a discard asks");
        let (heading, question) = pending.ask.unwrap();
        assert_eq!(heading, "Discard lines");
        assert!(question.contains("2 changed lines of a.txt"), "{question}");
        assert_eq!(backend.runs.lock().unwrap().len(), 2, "nothing ran yet");
        app.confirm_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
        assert!(last_run(&backend).starts_with("apply --whitespace=nowarn -R /"));

        // A cut diff is refused.
        let long: String = (0..6000).map(|n| format!("+{n}\n")).collect();
        let cut = crate::domain::details::cut_diff(&format!("@@ -0,0 +1,6000 @@\n{long}"));
        let view = app.repo_view.as_mut().unwrap();
        view.diff = Some(Ok(join_sections(&cut, "")));
        app.lines_act(LinesAct::Stage, &BTreeSet::from([1]));
        assert!(app.confirm.is_none());
        assert_eq!(backend.runs.lock().unwrap().len(), 3);

        // Lines picked in the window, by section; a click on the one
        // picked line takes it off.
        let view = app.repo_view.as_mut().unwrap();
        view.diff = Some(Ok(join_sections(unstaged, staged)));
        app.pick_section_line(Section::Unstaged, 5, false);
        app.pick_section_line(Section::Unstaged, 6, true);
        let picked = app
            .repo_view
            .as_ref()
            .unwrap()
            .picked_lines
            .clone()
            .unwrap();
        assert_eq!(picked.section, Some(Section::Unstaged));
        assert_eq!(picked.lines, BTreeSet::from([5, 6]));
        app.pick_section_line(Section::Staged, 4, false);
        app.pick_section_line(Section::Staged, 5, false);
        app.pick_section_line(Section::Staged, 5, false);
        assert_eq!(app.repo_view.as_ref().unwrap().picked_lines, None);
    }

    #[test]
    fn a_commit_is_written_in_its_dialog_and_a_failure_keeps_the_message() {
        use crate::domain::details::ChangeKind;
        use crate::domain::staging::FileState;
        let backend = Arc::new(FakeBackend::default());
        let lists = |index| Details {
            files: vec![FileChange {
                path: "a.rs".into(),
                kind: ChangeKind::Modified,
            }],
            states: [(
                "a.rs".to_string(),
                FileState {
                    index,
                    worktree: 'M',
                },
            )]
            .into_iter()
            .collect(),
            ..Details::default()
        };
        // Nothing staged: Commit offers to stage everything first.
        *backend.details.lock().unwrap() = Some(lists('.'));
        let mut app = app_with(backend.clone(), None);
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        app.start_commit();
        assert!(app.commit_dialog.is_none());
        let pending = app.confirm.clone().expect("the offer");
        assert!(pending.ask.unwrap().1.contains("Stage the 1 changed file"));
        app.confirm_run();
        assert!(app.commit_dialog.is_some(), "the dialog opens at once");
        settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
        assert_eq!(backend.runs.lock().unwrap()[0].1, ["add", "--all"]);

        // Something staged: the dialog opens straight away.
        app.commit_dialog = None;
        *backend.details.lock().unwrap() = Some(lists('M'));
        app.refresh_repo_view();
        settle(&mut app, |a| {
            a.repo_view
                .as_ref()
                .unwrap()
                .details
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .states["a.rs"]
                .staged()
        });
        app.start_commit();
        app.send_commit();
        assert_eq!(
            app.commit_dialog.as_ref().unwrap().error.as_deref(),
            Some("Write a message first.")
        );
        app.commit_dialog.as_mut().unwrap().text = "Fix it\nBecause.\n\n".into();
        app.send_commit();
        let run = app.commit_dialog.as_ref().unwrap().running.expect("runs");
        // git refuses: the dialog stays with the message and the error.
        app.handle_event(Event::Section {
            run,
            repo: "/x/a".into(),
            state: SectionState::Done(ProcessOutput {
                exit_code: Some(1),
                stdout: String::new(),
                stderr: "pre-commit hook failed\n".into(),
            }),
        });
        let dialog = app.commit_dialog.clone().expect("stays open");
        assert_eq!(dialog.error.as_deref(), Some("pre-commit hook failed"));
        assert_eq!(dialog.text, "Fix it\nBecause.\n\n");
        assert!(dialog.running.is_none());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
        let args = backend.runs.lock().unwrap()[1].1.clone();
        assert_eq!(args[..2], ["commit", "--file"]);
        let message = std::fs::read_to_string(&args[2]).unwrap();
        assert_eq!(message, "Fix it\n\nBecause.");
        // The next try goes through and closes it.
        app.send_commit();
        settle(&mut app, |a| a.commit_dialog.is_none());
        app.start_commit();
        app.cancel_commit();
        assert!(app.commit_dialog.is_none(), "Esc closes it");
    }

    #[test]
    fn the_newest_commit_is_amended_with_its_whole_message_and_a_pushed_one_warns() {
        use crate::domain::details::parse_log;
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details {
            commits: parse_log(
                "aaaa\taa\tAda\t2\tthen\t\tFix the thing\nbbbb\tbb\tAda\t1\tthen\t\tolder\n",
            ),
            ..Details::default()
        });
        let tracking = |ahead| {
            let mut snap = snapshot(
                Counts::default(),
                Upstream::Tracking { ahead, behind: 0 },
                &["main"],
            );
            snap.status.tracking = Some("origin/main".into());
            snap
        };
        // A probe after the commit reads what the card has by then.
        *backend.snapshot.lock().unwrap() = Some(tracking(1));
        let mut app = app_with(backend.clone(), None);
        let mut card = Card::new("/x/a".into());
        card.probe = Some(Ok(tracking(0)));
        app.cards = vec![card];
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });

        // Only the Commits and Branches tabs have a commit to amend: the
        // newest.
        app.switch_repo_tab(RepoTab::Reflog);
        assert_eq!(app.amendable(), None);
        app.switch_repo_tab(RepoTab::Commits);
        assert_eq!(app.amendable(), Some("aaaa"));

        // The commit is picked and read; then the box has its whole
        // message, and says that the commit is on the upstream.
        app.start_amend();
        assert!(app.commit_dialog.is_none(), "the message is not read yet");
        settle(&mut app, |a| a.commit_dialog.is_some());
        let dialog = app.commit_dialog.clone().unwrap();
        assert_eq!(dialog.text, "Fix the thing\n\nBecause it was broken.");
        assert!(dialog.amend);
        assert_eq!(
            dialog.warning.as_deref(),
            Some("This commit is already on origin/main; amending it needs a force push.")
        );
        assert_eq!(
            app.repo_view.as_ref().unwrap().selected,
            Some(DiffTarget::Commit("aaaa".into()))
        );
        app.cancel_commit();

        // Not in a rebase, and not without a branch.
        let mut rebasing = tracking(1);
        rebasing.state = RepoState::Rebasing;
        app.cards[0].probe = Some(Ok(rebasing));
        assert_eq!(app.amendable(), None);
        app.start_amend();
        assert!(app.commit_dialog.is_none());
        let mut detached = tracking(1);
        detached.status.head = Head::Detached("aaaa".into());
        app.cards[0].probe = Some(Ok(detached));
        assert_eq!(app.amendable(), None);

        // An unpushed commit is amended without a warning, with nothing
        // staged too: the picked commit is read, so the box opens at once.
        app.cards[0].probe = Some(Ok(tracking(1)));
        app.start_amend();
        let dialog = app.commit_dialog.as_mut().expect("opens at once");
        assert_eq!(dialog.warning, None);
        dialog.text = "Fix the thing better".into();
        app.send_commit();
        settle(&mut app, |a| a.commit_dialog.is_none());
        let args = backend.runs.lock().unwrap().last().unwrap().1.clone();
        assert_eq!(args[..3], ["commit", "--amend", "--file"]);
        assert_eq!(
            std::fs::read_to_string(&args[3]).unwrap(),
            "Fix the thing better"
        );
    }

    #[test]
    fn a_checkout_stopped_by_local_changes_offers_to_stash_them() {
        use crate::domain::graph::{GraphRef, RefKind};
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        let mut app = app_with(backend.clone(), None);
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        if let Some(view) = &mut app.repo_view {
            view.graph = Some(Ok(GraphData {
                refs: vec![GraphRef {
                    name: "side".into(),
                    kind: RefKind::Local,
                    hash: "abc".into(),
                    time: 0,
                }],
                ..GraphData::default()
            }));
        }
        let ways = app.checkouts_of("abc");
        assert_eq!(ways.len(), 2);
        app.check_out(ways[0].clone());
        let run = *app.view_runs.keys().next().unwrap();
        app.handle_event(Event::Section {
            run,
            repo: "/x/a".into(),
            state: SectionState::Done(ProcessOutput {
                exit_code: Some(1),
                stdout: String::new(),
                stderr: "error: Your local changes to the following files would be overwritten by checkout:\n".into(),
            }),
        });
        let offer = app.confirm.clone().expect("the offer");
        assert_eq!(offer.ask.unwrap().0, "Stash and check out");
        let Job::Steps(steps) = offer.job else {
            panic!("steps")
        };
        assert_eq!(steps[1], ["switch", "--no-guess", "side"]);
        assert!(steps[0].join(" ").contains("before checking out side"));
    }

    #[test]
    fn a_commit_goes_to_the_marked_repositories_but_not_where_it_comes_from() {
        use crate::domain::details::parse_log;
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details {
            commits: parse_log("abcdef12\tabcdef1\tA\t1\td\t\tFix it\n"),
            ..Details::default()
        });
        let mut app = app_with(backend.clone(), None);
        for name in ["/x/a", "/x/b", "/x/c"] {
            app.cards.push(Card::new(PathBuf::from(name)));
        }
        app.marked.insert(PathBuf::from("/x/a"));
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        app.start_apply("abcdef12");
        assert!(app.repo_view.is_none(), "back to the board");
        assert_eq!(app.apply.as_ref().unwrap().title, "abcdef1 Fix it");
        assert!(app.marked.is_empty(), "the source loses its mark");
        app.apply_to_marked();
        assert!(app.apply.is_some(), "nothing marked: it stays");
        app.toggle_mark(PathBuf::from("/x/a"));
        assert!(app.marked.is_empty(), "the source takes no mark");
        app.press_mark(MarkBy::All, false);
        assert_eq!(app.marked.len(), 2);
        assert!(!app.marked.contains(Path::new("/x/a")));
        app.apply_to_marked();
        assert!(app.apply.is_none());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
        let runs = backend.runs.lock().unwrap().clone();
        for (dir, args) in &runs {
            assert_ne!(dir, Path::new("/x/a"));
            assert_eq!(args, &["apply", "/x/a", "abcdef12"]);
        }
        assert!(
            app.log
                .last()
                .unwrap()
                .command
                .starts_with("am --3way abcdef1")
        );
        app.start_apply("abcdef12");
        app.cancel_apply();
        assert!(app.apply.is_none());
    }

    #[test]
    fn edit_opens_the_working_tree_copy_and_not_a_file_that_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/a.rs"), "x").unwrap();
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        let desktop = Arc::new(FakeDesktop::default());
        let mut app = app_on(backend, desktop.clone(), None);
        app.open_repo_view(dir.path());
        assert!(app.can_edit("src/a.rs"));
        assert!(!app.can_edit("src/gone.rs"));
        app.edit_file("src/a.rs");
        assert_eq!(
            *desktop.files.lock().unwrap(),
            [dir.path().join("src/a.rs")]
        );
        app.edit_file("src/gone.rs");
        assert_eq!(desktop.files.lock().unwrap().len(), 1);
        assert!(
            app.toasts
                .iter()
                .any(|t| t.text.contains("not in the working tree"))
        );
    }

    #[test]
    fn a_folder_is_stashed_with_a_message_and_a_drop_asks_first() {
        use crate::domain::details::{ChangeKind, StashEntry};
        use crate::domain::staging::StashAct;
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details {
            files: vec![FileChange {
                path: "src/a.rs".into(),
                kind: ChangeKind::Modified,
            }],
            stashes: vec![StashEntry {
                hash: "cafe".into(),
                name: "stash@{0}".into(),
                subject: "On main: old".into(),
            }],
            ..Details::default()
        });
        let mut app = app_with(backend.clone(), None);
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        app.start_stash("src/");
        assert_eq!(app.stash_prompt.as_ref().unwrap().message, "src/");
        app.stash_files("src/", "work in src");
        assert!(app.stash_prompt.is_none());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
        assert_eq!(
            backend.runs.lock().unwrap()[0].1.join(" "),
            "--literal-pathspecs stash push --include-untracked --message work in src -- src/a.rs"
        );
        app.stash_act(StashAct::Drop, "stash@{0}");
        let (_, question) = app.confirm.clone().unwrap().ask.unwrap();
        assert!(question.contains("stash@{0} (On main: old)"), "{question}");
        app.cancel_run();
        app.stash_act(StashAct::Pop, "stash@{0}");
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
        assert_eq!(
            backend.runs.lock().unwrap()[1].1,
            ["stash", "pop", "stash@{0}"]
        );
    }

    #[test]
    fn a_stopped_rebase_continues_skips_and_aborts_after_asking() {
        use crate::domain::details::ChangeKind;
        use crate::domain::staging::FileState;
        use crate::domain::stopped::{Side, StopAct};
        let backend = Arc::new(FakeBackend::default());
        let state = |index, worktree| FileState { index, worktree };
        *backend.details.lock().unwrap() = Some(Details {
            files: vec![
                FileChange {
                    path: "clash.rs".into(),
                    kind: ChangeKind::Conflict,
                },
                FileChange {
                    path: "gone.rs".into(),
                    kind: ChangeKind::Conflict,
                },
                FileChange {
                    path: "fine.rs".into(),
                    kind: ChangeKind::Modified,
                },
            ],
            states: [
                ("clash.rs".to_string(), state('U', 'U')),
                ("gone.rs".to_string(), state('U', 'D')),
                ("fine.rs".to_string(), state('M', '.')),
            ]
            .into_iter()
            .collect(),
            ..Details::default()
        });
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new(PathBuf::from("/x/a"))];
        let runs = || -> Vec<String> {
            let runs = backend.runs.lock().unwrap();
            runs.iter().map(|r| r.1.join(" ")).collect()
        };
        let in_state = |app: &mut App, state: RepoState| {
            let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
            snap.state = state;
            // The card is read again after every command, and what was
            // read before may still be on its way: set anew before each act.
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });

        // Nothing is in progress: nothing is offered and nothing runs.
        in_state(&mut app, RepoState::Normal);
        assert_eq!(app.view_state(), RepoState::Normal);
        app.stop_act(StopAct::Continue);
        app.stop_act(StopAct::Abort);
        assert!(app.confirm.is_none());
        assert!(runs().is_empty());

        in_state(&mut app, RepoState::Rebasing);
        assert_eq!(app.view_state(), RepoState::Rebasing);
        let read = *backend.details_read.lock().unwrap();
        app.stop_act(StopAct::Continue);
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
        assert_eq!(runs()[0], "-c core.editor=true rebase --continue");
        // The view is read again when the command ended.
        settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
        in_state(&mut app, RepoState::Rebasing);
        app.stop_act(StopAct::Skip);
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
        assert_eq!(runs()[1], "rebase --skip");

        in_state(&mut app, RepoState::Rebasing);
        app.stop_act(StopAct::Abort);
        let pending = app.confirm.clone().expect("an abort asks");
        assert_eq!(pending.repos, [PathBuf::from("/x/a")]);
        let (heading, question) = pending.ask.unwrap();
        assert_eq!(heading, "Abort rebase");
        assert_eq!(
            question,
            "Abort the rebase? The branch goes back to where it was."
        );
        assert_eq!(runs().len(), 2, "nothing ran yet");
        app.cancel_run();
        assert_eq!(runs().len(), 2);
        in_state(&mut app, RepoState::Rebasing);
        app.stop_act(StopAct::Abort);
        app.confirm_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
        assert_eq!(runs()[2], "rebase --abort");

        // A merge has nothing to skip.
        in_state(&mut app, RepoState::Merging);
        app.stop_act(StopAct::Skip);
        assert_eq!(runs().len(), 3);

        // A conflicted file is solved one way and staged; a side that
        // deleted the file takes it away.
        assert!(app.conflicted("clash.rs") && !app.conflicted("fine.rs"));
        app.take_side(Side::Theirs, "clash.rs");
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 5);
        assert_eq!(
            runs()[3..],
            [
                "--literal-pathspecs checkout --theirs -- clash.rs",
                "--literal-pathspecs add -- clash.rs",
            ]
        );
        app.take_side(Side::Theirs, "gone.rs");
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 6);
        assert_eq!(runs()[5], "--literal-pathspecs rm -- gone.rs");
        app.take_side(Side::Ours, "fine.rs");
        assert!(
            app.toasts
                .iter()
                .any(|t| t.text == "fine.rs is not in conflict")
        );
        assert_eq!(runs().len(), 6);
    }

    #[test]
    fn the_branch_is_reset_to_a_commit_and_a_hard_reset_asks_with_the_files_lost() {
        use crate::domain::details::ChangeKind;
        use crate::domain::rewrite::ResetMode;
        use crate::domain::staging::FileState;
        let backend = Arc::new(FakeBackend::default());
        let file = |path: &str, kind| FileChange {
            path: path.into(),
            kind,
        };
        let state = |index, worktree| FileState { index, worktree };
        *backend.details.lock().unwrap() = Some(Details {
            files: vec![
                file("staged.rs", ChangeKind::Modified),
                file("changed.rs", ChangeKind::Modified),
                file("new.txt", ChangeKind::Added),
            ],
            states: [
                ("staged.rs".to_string(), state('M', '.')),
                ("changed.rs".to_string(), state('.', 'M')),
                ("new.txt".to_string(), state('?', '?')),
            ]
            .into_iter()
            .collect(),
            ..Details::default()
        });
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new(PathBuf::from("/x/a"))];
        let runs = || -> Vec<String> {
            let runs = backend.runs.lock().unwrap();
            runs.iter().map(|r| r.1.join(" ")).collect()
        };
        // The card is read again after every command, and what was read
        // before may still be on its way: set anew before each act.
        let read_as = |app: &mut App, snap: Snapshot| {
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        let on_main = || snapshot(Counts::default(), Upstream::None, &["main"]);

        // Without an open view there is nothing to reset.
        read_as(&mut app, on_main());
        assert!(!app.can_reset());
        app.reset_to(ResetMode::Soft, "aaaa1111bbbb");
        assert!(runs().is_empty());

        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });

        // Not in a rebase, and not without a branch.
        let mut rebasing = on_main();
        rebasing.state = RepoState::Rebasing;
        read_as(&mut app, rebasing);
        assert!(!app.can_reset());
        app.reset_to(ResetMode::Hard, "aaaa1111bbbb");
        let mut detached = on_main();
        detached.status.head = Head::Detached("aaaa111".into());
        read_as(&mut app, detached);
        assert!(!app.can_reset());
        app.reset_to(ResetMode::Mixed, "aaaa1111bbbb");
        assert!(app.confirm.is_none());
        assert!(runs().is_empty());

        // Soft and mixed run at once, and the view is read again.
        read_as(&mut app, on_main());
        assert!(app.can_reset());
        let read = *backend.details_read.lock().unwrap();
        app.reset_to(ResetMode::Soft, "aaaa1111bbbb");
        assert!(app.confirm.is_none());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
        assert_eq!(runs()[0], "reset --soft aaaa1111bbbb");
        settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
        read_as(&mut app, on_main());
        app.reset_to(ResetMode::Mixed, "aaaa1111bbbb");
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
        assert_eq!(runs()[1], "reset --mixed aaaa1111bbbb");

        // Hard asks first; the file git does not track is not lost.
        read_as(&mut app, on_main());
        app.reset_to(ResetMode::Hard, "aaaa1111bbbb");
        let pending = app.confirm.clone().expect("a hard reset asks");
        assert_eq!(pending.repos, [PathBuf::from("/x/a")]);
        let (heading, question) = pending.ask.unwrap();
        assert_eq!(heading, "Reset hard");
        assert_eq!(
            question,
            "Reset hard to aaaa111? 2 files with uncommitted changes are thrown away."
        );
        assert_eq!(runs().len(), 2, "nothing ran yet");
        app.cancel_run();
        assert_eq!(runs().len(), 2);
        read_as(&mut app, on_main());
        app.reset_to(ResetMode::Hard, "aaaa1111bbbb");
        let read = *backend.details_read.lock().unwrap();
        app.confirm_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
        assert_eq!(runs()[2], "reset --hard aaaa1111bbbb");
        settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
    }

    #[test]
    fn a_commit_is_reworded_or_dropped_once_git_said_whether_it_is_pushed() {
        use crate::domain::details::{RepoTab, parse_log};
        use crate::domain::rewrite::RewriteAct::{Drop, Reword};
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details {
            commits: parse_log(
                "aaaa1111\taaaa111\tAda\t4\tthen\t\tNewest\tbbbb2222\n\
                 bbbb2222\tbbbb222\tAda\t3\tthen\t\tMerge side\tcccc3333 eeee5555\n\
                 cccc3333\tcccc333\tAda\t2\tthen\t\tOlder one\tdddd4444\n\
                 dddd4444\tdddd444\tAda\t1\tthen\t\tFirst\t\n",
            ),
            ..Details::default()
        });
        // What git says is on the upstream branch.
        *backend.pushed.lock().unwrap() = vec!["cccc3333".into(), "dddd4444".into()];
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new(PathBuf::from("/x/a"))];
        let runs = || -> Vec<Vec<String>> {
            let runs = backend.runs.lock().unwrap();
            runs.iter().map(|r| r.1.clone()).collect()
        };
        // The card is read again after every command, and what was read
        // before may still be on its way: set anew before each act.
        let read_as = |app: &mut App, snap: Snapshot| {
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        let on_main = || {
            let upstream = Upstream::Tracking {
                ahead: 2,
                behind: 0,
            };
            let mut snap = snapshot(Counts::default(), upstream, &["main"]);
            snap.status.tracking = Some("origin/main".into());
            snap
        };

        // Without an open view there is nothing to rewrite.
        read_as(&mut app, on_main());
        assert!(!app.can_rewrite_commit(Reword, "aaaa1111"));
        app.start_rewrite(Drop, "aaaa1111");

        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });

        // Only in the Commits and Branches tabs.
        read_as(&mut app, on_main());
        app.switch_repo_tab(RepoTab::Reflog);
        assert!(!app.can_rewrite_commit(Reword, "aaaa1111"));
        assert!(!app.can_rewrite_commit(Drop, "aaaa1111"));
        app.start_rewrite(Reword, "aaaa1111");
        app.switch_repo_tab(RepoTab::Commits);

        // Not in a rebase.
        let mut rebasing = on_main();
        rebasing.state = RepoState::Rebasing;
        read_as(&mut app, rebasing.clone());
        assert!(!app.can_rewrite_commit(Reword, "aaaa1111"));
        app.start_rewrite(Drop, "aaaa1111");
        assert!(app.repo_view.as_ref().unwrap().rewrite_wanted.is_none());

        // A merge is neither reworded nor dropped; the first commit of the
        // repository is reworded only; a commit that is not listed neither.
        read_as(&mut app, on_main());
        assert!(app.can_rewrite_commit(Reword, "aaaa1111"));
        assert!(app.can_rewrite_commit(Drop, "aaaa1111"));
        assert!(!app.can_rewrite_commit(Reword, "bbbb2222"));
        assert!(!app.can_rewrite_commit(Drop, "bbbb2222"));
        assert!(app.can_rewrite_commit(Reword, "dddd4444"));
        assert!(!app.can_rewrite_commit(Drop, "dddd4444"));
        assert!(!app.can_rewrite_commit(Reword, "ffff6666"));
        app.start_rewrite(Drop, "dddd4444");
        app.start_rewrite(Reword, "bbbb2222");
        assert!(app.repo_view.as_ref().unwrap().rewrite_wanted.is_none());
        assert!(runs().is_empty());

        // A drop asks first, once git answered; a pushed commit warns.
        app.start_rewrite(Drop, "cccc3333");
        assert!(app.confirm.is_none(), "git has not answered yet");
        settle(&mut app, |a| a.confirm.is_some());
        let pending = app.confirm.clone().unwrap();
        assert_eq!(pending.repos, [PathBuf::from("/x/a")]);
        let (heading, question) = pending.ask.unwrap();
        assert_eq!(heading, "Drop commit");
        assert_eq!(
            question,
            "Drop cccc333 \"Older one\"? The commit is removed from the branch. \
             This commit is already on origin/main; dropping it needs a force push."
        );
        assert!(app.repo_view.as_ref().unwrap().rewrite_wanted.is_none());
        assert!(runs().is_empty(), "nothing ran yet");
        app.confirm_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
        assert_eq!(
            runs()[0],
            [
                "rebase",
                "--autostash",
                "--rebase-merges",
                "--onto",
                "cccc3333^",
                "cccc3333"
            ]
        );

        // An unpushed commit is dropped without the warning.
        read_as(&mut app, on_main());
        app.start_rewrite(Drop, "aaaa1111");
        settle(&mut app, |a| a.confirm.is_some());
        assert_eq!(
            app.confirm.clone().unwrap().ask.unwrap().1,
            "Drop aaaa111 \"Newest\"? The commit is removed from the branch."
        );
        app.cancel_run();
        assert_eq!(runs().len(), 1);

        // An older commit is picked and reworded in the commit box, which
        // has its whole message and warns for a pushed commit.
        read_as(&mut app, on_main());
        app.start_rewrite(Reword, "cccc3333");
        assert!(app.commit_dialog.is_none(), "nothing is read yet");
        settle(&mut app, |a| a.commit_dialog.is_some());
        let dialog = app.commit_dialog.clone().unwrap();
        assert_eq!(dialog.title(), "Reword cccc333");
        assert_eq!(dialog.reword.as_deref(), Some("cccc3333"));
        assert!(!dialog.amend);
        assert_eq!(dialog.text, "Fix the thing\n\nBecause it was broken.");
        assert_eq!(
            dialog.warning.as_deref(),
            Some("This commit is already on origin/main; rewording it needs a force push.")
        );
        assert_eq!(
            app.repo_view.as_ref().unwrap().selected,
            Some(DiffTarget::Commit("cccc3333".into()))
        );
        // Sending writes a commit that carries the message, and a rebase
        // that needs no editor folds it in.
        app.commit_dialog.as_mut().unwrap().text = "Older, better".into();
        app.send_commit();
        settle(&mut app, |a| a.commit_dialog.is_none());
        let ran = runs();
        assert_eq!(ran.len(), 3);
        assert_eq!(ran[1][..4], ["commit", "--only", "--allow-empty", "--file"]);
        assert_eq!(
            std::fs::read_to_string(&ran[1][4]).unwrap(),
            "amend! cccc3333\n\nOlder, better"
        );
        assert_eq!(
            ran[2],
            [
                "-c",
                "sequence.editor=true",
                "rebase",
                "-i",
                "--autosquash",
                "--autostash",
                "--rebase-merges",
                "cccc3333^"
            ]
        );

        // The first commit of the repository is rebased from the root.
        read_as(&mut app, on_main());
        app.start_rewrite(Reword, "dddd4444");
        settle(&mut app, |a| a.commit_dialog.is_some());
        assert_eq!(
            app.commit_dialog.as_ref().unwrap().title(),
            "Reword dddd444"
        );
        app.send_commit();
        settle(&mut app, |a| a.commit_dialog.is_none());
        let ran = runs();
        assert_eq!(ran.len(), 5);
        assert_eq!(ran[4].last().map(String::as_str), Some("--root"));

        // The newest commit is amended, message only, and does not warn.
        read_as(&mut app, on_main());
        app.start_rewrite(Reword, "aaaa1111");
        settle(&mut app, |a| a.commit_dialog.is_some());
        let dialog = app.commit_dialog.as_mut().unwrap();
        assert_eq!(dialog.warning, None);
        dialog.text = "Newest, better".into();
        app.send_commit();
        settle(&mut app, |a| a.commit_dialog.is_none());
        let ran = runs();
        assert_eq!(ran.len(), 6);
        assert_eq!(ran[5][..4], ["commit", "--amend", "--only", "--file"]);
        assert_eq!(
            std::fs::read_to_string(&ran[5][4]).unwrap(),
            "Newest, better"
        );

        // A message that cannot be sent any more says so and runs nothing.
        read_as(&mut app, on_main());
        app.start_rewrite(Reword, "cccc3333");
        settle(&mut app, |a| a.commit_dialog.is_some());
        read_as(&mut app, rebasing);
        app.send_commit();
        let dialog = app.commit_dialog.clone().unwrap();
        assert_eq!(
            dialog.error.as_deref(),
            Some("This commit cannot be reworded now.")
        );
        assert_eq!(dialog.running, None);
        assert_eq!(runs().len(), 6);
    }

    #[test]
    fn a_commit_is_melded_into_its_parent_with_the_message_that_was_picked() {
        use crate::domain::details::{RepoTab, parse_log};
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details {
            commits: parse_log(
                "aaaa1111\taaaa111\tAda\t6\tthen\t\tNewest\tbbbb2222\n\
                 bbbb2222\tbbbb222\tAda\t5\tthen\t\tOn the merge\tcccc3333\n\
                 cccc3333\tcccc333\tAda\t4\tthen\t\tMerge side\tdddd4444 9999aaaa\n\
                 dddd4444\tdddd444\tAda\t3\tthen\t\tFix a typo\teeee5555\n\
                 eeee5555\teeee555\tAda\t2\tthen\t\tAdd the thing\tffff6666\n\
                 ffff6666\tffff666\tAda\t1\tthen\t\tLast that was read\t00001111\n",
            ),
            ..Details::default()
        });
        // What git says is on the upstream branch.
        *backend.pushed.lock().unwrap() = vec!["eeee5555".into(), "ffff6666".into()];
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new(PathBuf::from("/x/a"))];
        let runs = || -> Vec<Vec<String>> {
            let runs = backend.runs.lock().unwrap();
            runs.iter().map(|r| r.1.clone()).collect()
        };
        // The card is read again after every command, and what was read
        // before may still be on its way: set anew before each act.
        let read_as = |app: &mut App, snap: Snapshot| {
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        let on_main = || {
            let upstream = Upstream::Tracking {
                ahead: 4,
                behind: 0,
            };
            let mut snap = snapshot(Counts::default(), upstream, &["main"]);
            snap.status.tracking = Some("origin/main".into());
            snap
        };
        let waits = |app: &App| app.repo_view.as_ref().unwrap().meld_wanted.is_some();

        // Without an open view there is nothing to meld.
        read_as(&mut app, on_main());
        assert!(!app.can_meld("aaaa1111"));
        app.start_meld("aaaa1111");

        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });

        // Only in the Commits and Branches tabs, and not in a rebase.
        read_as(&mut app, on_main());
        app.switch_repo_tab(RepoTab::Reflog);
        assert!(!app.can_meld("aaaa1111"));
        app.start_meld("aaaa1111");
        assert!(!waits(&app));
        app.switch_repo_tab(RepoTab::Commits);
        let mut rebasing = on_main();
        rebasing.state = RepoState::Rebasing;
        read_as(&mut app, rebasing.clone());
        assert!(!app.can_meld("aaaa1111"));
        app.start_meld("aaaa1111");
        assert!(!waits(&app));

        // Not into a merge, not a merge, not when the parent was not read
        // yet, and not what is not listed.
        read_as(&mut app, on_main());
        assert!(app.can_meld("aaaa1111"));
        assert!(!app.can_meld("bbbb2222"));
        assert!(!app.can_meld("cccc3333"));
        assert!(app.can_meld("dddd4444"));
        assert!(app.can_meld("eeee5555"));
        assert!(!app.can_meld("ffff6666"));
        assert!(!app.can_meld("12345678"));
        app.start_meld("bbbb2222");
        app.start_meld("ffff6666");
        assert!(!waits(&app));

        // The question opens once git answered, on the parent's message;
        // the parent is not pushed, so nothing warns.
        app.start_meld("aaaa1111");
        assert!(app.meld.is_none(), "git has not answered yet");
        settle(&mut app, |a| a.meld.is_some());
        assert!(!waits(&app));
        let ask = app.meld.clone().unwrap();
        assert_eq!(ask.title(), "Meld aaaa111 into bbbb222");
        assert_eq!(
            ask.labels(),
            [
                "Keep \"On the merge\"",
                "Keep \"Newest\"",
                "Both, edit\u{2026}"
            ]
        );
        assert_eq!((ask.selected, ask.warning.as_deref()), (0, None));
        assert!(runs().is_empty(), "nothing ran yet");
        // Esc melds nothing.
        app.cancel_meld();
        assert!(app.meld.is_none());
        app.meld_with(MeldKeep::Parent);
        assert!(runs().is_empty());

        // The parent's message makes a plain fixup, at once.
        app.start_meld("aaaa1111");
        settle(&mut app, |a| a.meld.is_some());
        app.meld_with(MeldKeep::Parent);
        assert!(app.meld.is_none() && app.commit_dialog.is_none());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
        let ran = runs();
        assert_eq!(ran[0][..2], ["meld", "aaaa1111"]);
        assert_eq!(
            std::fs::read_to_string(&ran[0][2]).unwrap(),
            "Subject of bbbb2222\n\nBody of bbbb2222.\n"
        );
        assert_eq!(
            app.log.last().unwrap().command,
            "commit-tree aaaa111^{tree} && git rebase --autostash --rebase-merges \
             --onto <melded> aaaa111"
        );

        // The commit's own message; a parent on the upstream branch warns.
        read_as(&mut app, on_main());
        app.start_meld("dddd4444");
        settle(&mut app, |a| a.meld.is_some());
        let warning = "This commit is already on origin/main; melding it needs a force push.";
        assert_eq!(app.meld.as_ref().unwrap().warning.as_deref(), Some(warning));
        app.meld_with(MeldKeep::This);
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
        let ran = runs();
        assert_eq!(ran[1][..2], ["meld", "dddd4444"]);
        assert_eq!(
            std::fs::read_to_string(&ran[1][2]).unwrap(),
            "Subject of dddd4444\n\nBody of dddd4444.\n"
        );

        // Both: the commit box with the parent's message, a blank line and
        // the commit's; committing melds with what was written.
        read_as(&mut app, on_main());
        app.start_meld("dddd4444");
        settle(&mut app, |a| a.meld.is_some());
        app.meld_with(MeldKeep::Both);
        assert!(app.meld.is_none());
        let dialog = app.commit_dialog.clone().unwrap();
        assert_eq!(dialog.title(), "Meld dddd444 into eeee555");
        assert_eq!(
            dialog.meld,
            Some(("dddd4444".to_owned(), "eeee5555".to_owned()))
        );
        assert_eq!(
            dialog.text,
            "Subject of eeee5555\n\nBody of eeee5555.\n\n\
             Subject of dddd4444\n\nBody of dddd4444."
        );
        assert_eq!(dialog.warning.as_deref(), Some(warning));
        assert_eq!(runs().len(), 2, "nothing ran yet");
        // An empty message is not sent.
        app.commit_dialog.as_mut().unwrap().text = "  \n".into();
        app.send_commit();
        let dialog = app.commit_dialog.clone().unwrap();
        assert_eq!(dialog.error.as_deref(), Some("Write a message first."));
        app.commit_dialog.as_mut().unwrap().text = "Add the thing, rightly".into();
        app.send_commit();
        assert!(app.commit_dialog.as_ref().unwrap().running.is_some());
        settle(&mut app, |a| a.commit_dialog.is_none());
        let ran = runs();
        assert_eq!(ran.len(), 3);
        assert_eq!(ran[2][..2], ["meld", "dddd4444"]);
        assert_eq!(
            std::fs::read_to_string(&ran[2][2]).unwrap(),
            "Add the thing, rightly\n"
        );

        // A message that cannot be sent any more says so and runs nothing.
        read_as(&mut app, on_main());
        app.start_meld("dddd4444");
        settle(&mut app, |a| a.meld.is_some());
        app.meld_with(MeldKeep::Both);
        read_as(&mut app, rebasing);
        app.send_commit();
        let dialog = app.commit_dialog.clone().unwrap();
        assert_eq!(
            dialog.error.as_deref(),
            Some("These commits cannot be melded now.")
        );
        assert_eq!(dialog.running, None);
        app.cancel_commit();

        // A question that is answered after the repository changed melds
        // nothing, and closing the view closes the question.
        app.meld = Some(ask.clone());
        app.meld_with(MeldKeep::Parent);
        assert!(app.meld.is_none());
        app.meld = Some(ask);
        app.close_repo_view();
        assert!(app.meld.is_none());
        assert_eq!(runs().len(), 3);
    }

    #[test]
    fn what_is_staged_goes_into_a_commit_and_a_pushed_one_asks_first() {
        use crate::domain::details::{RepoTab, parse_log};
        use crate::domain::rewrite::RewriteAct::AmendStaged;
        use crate::domain::staging::FileState;
        let staged = FileState {
            index: 'M',
            worktree: '.',
        };
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details {
            commits: parse_log(
                "aaaa1111\taaaa111\tAda\t5\tthen\t\tNewest\tabab0000\n\
                 abab0000\tabab000\tAda\t4\tthen\t\tSecond\tbbbb2222\n\
                 bbbb2222\tbbbb222\tAda\t3\tthen\t\tMerge side\tcccc3333 eeee5555\n\
                 cccc3333\tcccc333\tAda\t2\tthen\t\tOlder one\tdddd4444\n\
                 dddd4444\tdddd444\tAda\t1\tthen\t\tFirst\t\n",
            ),
            states: [("src/a.rs".to_owned(), staged)].into(),
            ..Details::default()
        });
        // What git says is on the upstream branch.
        *backend.pushed.lock().unwrap() = vec!["cccc3333".into(), "dddd4444".into()];
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new(PathBuf::from("/x/a"))];
        let runs = || -> Vec<Vec<String>> {
            let runs = backend.runs.lock().unwrap();
            runs.iter().map(|r| r.1.clone()).collect()
        };
        // The card is read again after every command, and what was read
        // before may still be on its way: set anew before each act.
        let read_as = |app: &mut App, snap: Snapshot| {
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        let on_main = || {
            let upstream = Upstream::Tracking {
                ahead: 3,
                behind: 0,
            };
            let mut snap = snapshot(Counts::default(), upstream, &["main"]);
            snap.status.tracking = Some("origin/main".into());
            snap
        };
        let waits = |app: &App| app.repo_view.as_ref().unwrap().rewrite_wanted.is_some();
        let fold = |onto: &str| {
            [
                "-c",
                "sequence.editor=true",
                "rebase",
                "-i",
                "--autosquash",
                "--autostash",
                "--rebase-merges",
                onto,
            ]
            .map(str::to_owned)
            .to_vec()
        };

        // Without an open view there is nothing to amend.
        read_as(&mut app, on_main());
        assert!(!app.can_rewrite_commit(AmendStaged, "aaaa1111"));
        app.start_rewrite(AmendStaged, "aaaa1111");

        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });

        // Only in the Commits and Branches tabs, and not in a rebase.
        read_as(&mut app, on_main());
        app.switch_repo_tab(RepoTab::Reflog);
        assert!(!app.can_rewrite_commit(AmendStaged, "aaaa1111"));
        app.start_rewrite(AmendStaged, "aaaa1111");
        assert!(!waits(&app));
        app.switch_repo_tab(RepoTab::Commits);
        let mut rebasing = on_main();
        rebasing.state = RepoState::Rebasing;
        read_as(&mut app, rebasing);
        assert!(!app.can_rewrite_commit(AmendStaged, "aaaa1111"));
        app.start_rewrite(AmendStaged, "aaaa1111");
        assert!(!waits(&app));

        // Not a merge and not what is not listed; the first commit of the
        // repository is fine.
        read_as(&mut app, on_main());
        assert!(app.can_rewrite_commit(AmendStaged, "aaaa1111"));
        assert!(app.can_rewrite_commit(AmendStaged, "abab0000"));
        assert!(!app.can_rewrite_commit(AmendStaged, "bbbb2222"));
        assert!(app.can_rewrite_commit(AmendStaged, "cccc3333"));
        assert!(app.can_rewrite_commit(AmendStaged, "dddd4444"));
        assert!(!app.can_rewrite_commit(AmendStaged, "ffff6666"));
        app.start_rewrite(AmendStaged, "bbbb2222");
        assert!(!waits(&app));
        assert!(runs().is_empty());

        // An older commit that is not pushed takes what is staged at once,
        // once git answered: a commit that names it, and a rebase that
        // needs no editor folds it in. Nothing asks, no box opens.
        app.start_rewrite(AmendStaged, "abab0000");
        assert!(waits(&app), "git has not answered yet");
        assert!(runs().is_empty());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
        assert!(!waits(&app));
        assert!(app.confirm.is_none() && app.commit_dialog.is_none());
        let ran = runs();
        assert_eq!(ran[0], ["commit", "--message", "fixup! abab0000"]);
        assert_eq!(ran[1], fold("abab0000^"));

        // The newest commit is amended; its message stays.
        read_as(&mut app, on_main());
        app.start_rewrite(AmendStaged, "aaaa1111");
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
        assert!(app.confirm.is_none() && app.commit_dialog.is_none());
        assert_eq!(runs()[2], ["commit", "--amend", "--no-edit"]);

        // A commit on the upstream branch asks first, with the warning.
        read_as(&mut app, on_main());
        app.start_rewrite(AmendStaged, "cccc3333");
        assert!(app.confirm.is_none(), "git has not answered yet");
        settle(&mut app, |a| a.confirm.is_some());
        let pending = app.confirm.clone().unwrap();
        assert_eq!(pending.repos, [PathBuf::from("/x/a")]);
        let (heading, question) = pending.ask.unwrap();
        assert_eq!(heading, "Amend with staged");
        assert_eq!(
            question,
            "Amend cccc333 with what is staged? \
             This commit is already on origin/main; amending it needs a force push."
        );
        assert_eq!(runs().len(), 3, "nothing ran yet");
        // Cancelled, nothing runs.
        app.cancel_run();
        assert_eq!(runs().len(), 3);
        app.start_rewrite(AmendStaged, "cccc3333");
        settle(&mut app, |a| a.confirm.is_some());
        app.confirm_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 5);
        let ran = runs();
        assert_eq!(ran[3], ["commit", "--message", "fixup! cccc3333"]);
        assert_eq!(ran[4], fold("cccc3333^"));

        // The first commit of the repository is rebased from the root.
        read_as(&mut app, on_main());
        app.start_rewrite(AmendStaged, "dddd4444");
        settle(&mut app, |a| a.confirm.is_some());
        app.confirm_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 7);
        let ran = runs();
        assert_eq!(ran[5], ["commit", "--message", "fixup! dddd4444"]);
        assert_eq!(ran[6], fold("--root"));

        // With nothing staged nothing is amended.
        read_as(&mut app, on_main());
        if let Some(details) = backend.details.lock().unwrap().as_mut() {
            details.states.clear();
        }
        app.refresh_repo_view();
        settle(
            &mut app,
            |a| matches!(&a.repo_view.as_ref().unwrap().details, Some(Ok(d)) if d.states.is_empty()),
        );
        assert!(!app.can_rewrite_commit(AmendStaged, "aaaa1111"));
        assert!(!app.can_rewrite_commit(AmendStaged, "abab0000"));
        app.start_rewrite(AmendStaged, "abab0000");
        assert!(!waits(&app));
        assert_eq!(runs().len(), 7);
    }

    #[test]
    fn files_and_picked_lines_are_taken_out_of_a_commit_and_a_pushed_one_asks_first() {
        use crate::domain::details::{ChangeKind, RepoTab, parse_log};
        let backend = Arc::new(FakeBackend::default());
        // The commits have src/main.rs and docs/new.md; docs/new.md has an
        // uncommitted change.
        *backend.details.lock().unwrap() = Some(Details {
            commits: parse_log(
                "aaaa1111\taaaa111\tAda\t5\tthen\t\tNewest\tabab0000\n\
                 abab0000\tabab000\tAda\t4\tthen\t\tSecond\tbbbb2222\n\
                 bbbb2222\tbbbb222\tAda\t3\tthen\t\tMerge side\tcccc3333 eeee5555\n\
                 cccc3333\tcccc333\tAda\t2\tthen\t\tOlder one\tdddd4444\n\
                 dddd4444\tdddd444\tAda\t1\tthen\t\tFirst\t\n",
            ),
            files: vec![FileChange {
                path: "docs/new.md".into(),
                kind: ChangeKind::Modified,
            }],
            ..Details::default()
        });
        *backend.pushed.lock().unwrap() = vec!["cccc3333".into(), "dddd4444".into()];
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new(PathBuf::from("/x/a"))];
        let runs = || -> Vec<Vec<String>> {
            let runs = backend.runs.lock().unwrap();
            runs.iter().map(|r| r.1.clone()).collect()
        };
        let read_as = |app: &mut App| {
            let upstream = Upstream::Tracking {
                ahead: 3,
                behind: 0,
            };
            let mut snap = snapshot(Counts::default(), upstream, &["main"]);
            snap.status.tracking = Some("origin/main".into());
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        let view = |app: &App| app.repo_view.clone().unwrap();
        let toast = |app: &App| app.toasts.last().map(|t| t.text.clone());
        let pick = |app: &mut App, hash: &str| {
            app.select_in_repo_view(DiffTarget::Commit(hash.into()));
            settle(app, |a| matches!(view(a).diff, Some(Ok(_))));
        };

        read_as(&mut app);
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| view(a).details.is_some());
        app.switch_repo_tab(RepoTab::Commits);
        read_as(&mut app);
        // Not out of a merge, nor of what is not listed.
        assert!(app.can_take_out("abab0000"));
        assert!(app.can_take_out("dddd4444"));
        assert!(!app.can_take_out("bbbb2222"));
        assert!(!app.can_take_out("ffff6666"));
        pick(&mut app, "abab0000");

        // A folder with a file that has uncommitted changes is refused.
        app.take_out_path("abab0000", "docs/");
        assert_eq!(
            toast(&app).as_deref(),
            Some("docs/new.md has uncommitted changes; commit or stash them first.")
        );
        assert!(view(&app).rewrite_wanted.is_none());
        // All files of the commit would leave it empty.
        app.start_take_out(
            "abab0000",
            TakeOut::Files(vec!["src/main.rs".into(), "docs/new.md".into()]),
        );
        assert_eq!(
            toast(&app).as_deref(),
            Some("That is all the commit changed; drop the commit instead.")
        );
        assert!(runs().is_empty());

        // A whole file of a commit that is not pushed: at once, once git
        // answered.
        app.take_out_path("abab0000", "src/main.rs");
        assert!(
            view(&app).rewrite_wanted.is_some(),
            "git has not answered yet"
        );
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 5);
        assert!(app.confirm.is_none());
        let patch = app.scratch.join("take-out-abab0000.patch");
        let patch = patch.to_string_lossy();
        let ran = runs();
        assert_eq!(
            ran[0],
            take_out_diff_args("abab0000", &patch, &["src/main.rs"])
        );
        assert_eq!(
            ran[1..],
            take_out_steps("abab0000", &patch, &["src/main.rs"], false, false)
        );

        // Lines: a click picks one, Shift a range, a click on the one
        // picked line takes it off; folding the file forgets them.
        read_as(&mut app);
        pick(&mut app, "abab0000");
        app.toggle_commit_file("src/main.rs");
        settle(&mut app, |a| {
            matches!(view(a).unfolded.get("src/main.rs"), Some(Some(Ok(_))))
        });
        let picked = |app: &App| view(app).picked_lines.map(|p| p.lines);
        // The header lines cannot be picked.
        app.pick_line("src/main.rs", 2, false);
        assert_eq!(picked(&app), None);
        app.pick_line("src/main.rs", 3, false);
        assert_eq!(picked(&app), Some(BTreeSet::from([3])));
        app.pick_line("src/main.rs", 4, true);
        assert_eq!(picked(&app), Some(BTreeSet::from([3, 4])));
        app.pick_line("src/main.rs", 4, false);
        assert_eq!(picked(&app), Some(BTreeSet::from([4])));
        app.pick_line("src/main.rs", 4, false);
        assert_eq!(picked(&app), None);
        app.pick_line("src/main.rs", 4, false);
        app.toggle_commit_file("src/main.rs");
        assert_eq!(picked(&app), None);
        app.toggle_commit_file("src/main.rs");
        settle(&mut app, |a| {
            matches!(view(a).unfolded.get("src/main.rs"), Some(Some(Ok(_))))
        });

        // The picked line goes, as a patch of it.
        app.pick_line("src/main.rs", 4, false);
        app.take_out_lines();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 9);
        assert_eq!(
            runs()[5..],
            take_out_steps("abab0000", &patch, &["src/main.rs"], false, false)
        );
        assert_eq!(
            std::fs::read_to_string(app.scratch.join("take-out-abab0000.patch")).unwrap(),
            "diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n+++ b/src/main.rs\n\
             @@ -0,0 +1,1 @@\n+after in src/main.rs\n"
        );
        // All lines of the file: the whole file, as git writes it.
        read_as(&mut app);
        pick(&mut app, "abab0000");
        app.toggle_commit_file("src/main.rs");
        settle(&mut app, |a| {
            matches!(view(a).unfolded.get("src/main.rs"), Some(Some(Ok(_))))
        });
        app.pick_line("src/main.rs", 3, false);
        app.pick_line("src/main.rs", 4, true);
        app.take_out_lines();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 14);
        assert_eq!(runs()[9][3], "show");

        // The newest commit is amended.
        read_as(&mut app);
        pick(&mut app, "aaaa1111");
        app.take_out_path("aaaa1111", "src/main.rs");
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 18);
        assert_eq!(runs()[16][2], "--amend");

        // A pushed commit asks first, with the warning; the first commit of
        // the repository is rebased from the root.
        read_as(&mut app);
        pick(&mut app, "dddd4444");
        app.take_out_path("dddd4444", "src/main.rs");
        assert!(app.confirm.is_none(), "git has not answered yet");
        settle(&mut app, |a| a.confirm.is_some());
        let pending = app.confirm.clone().unwrap();
        assert_eq!(
            pending.ask.unwrap(),
            (
                "Remove from commit".to_owned(),
                "Remove src/main.rs from dddd444? It stays in the working tree. \
                 This commit is already on origin/main; changing it needs a force push."
                    .to_owned()
            )
        );
        assert_eq!(runs().len(), 18, "nothing ran yet");
        app.confirm_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 23);
        assert_eq!(runs()[22].last().map(String::as_str), Some("--root"));
    }

    #[test]
    fn amend_into_waits_for_a_picked_commit_and_stages_all_first_when_asked() {
        use crate::domain::details::{ChangeKind, RepoTab, parse_log};
        use crate::domain::staging::FileState;
        let backend = Arc::new(FakeBackend::default());
        let lists = |index| Details {
            commits: parse_log(
                "aaaa1111\taaaa111\tAda\t4\tthen\t\tNewest\tbbbb2222\n\
                 bbbb2222\tbbbb222\tAda\t3\tthen\t\tMerge side\tcccc3333 eeee5555\n\
                 cccc3333\tcccc333\tAda\t2\tthen\t\tOlder one\tdddd4444\n\
                 dddd4444\tdddd444\tAda\t1\tthen\t\tFirst\t\n",
            ),
            files: vec![FileChange {
                path: "a.rs".into(),
                kind: ChangeKind::Modified,
            }],
            states: [(
                "a.rs".to_owned(),
                FileState {
                    index,
                    worktree: 'M',
                },
            )]
            .into(),
            ..Details::default()
        };
        *backend.details.lock().unwrap() = Some(lists('.'));
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new(PathBuf::from("/x/a"))];
        let on_main = snapshot(Counts::default(), Upstream::None, &["main"]);
        let read_as = |app: &mut App| {
            *backend.snapshot.lock().unwrap() = Some(on_main.clone());
            app.cards[0].probe = Some(Ok(on_main.clone()));
        };
        let runs = || -> Vec<Vec<String>> {
            let runs = backend.runs.lock().unwrap();
            runs.iter().map(|r| r.1.clone()).collect()
        };
        let tab = |app: &App| app.repo_view.as_ref().unwrap().tab;
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        app.switch_repo_tab(RepoTab::Files);

        // Nothing staged: it asks first, and No cancels.
        read_as(&mut app);
        app.start_amend_into();
        let pending = app.confirm.clone().expect("the question");
        assert_eq!(
            pending.ask.unwrap(),
            (
                "Nothing staged".to_owned(),
                "Nothing staged. Stage all changes and amend?".to_owned()
            )
        );
        app.cancel_run();
        assert!(!app.amend_picking());
        assert_eq!(tab(&app), RepoTab::Files);
        assert!(runs().is_empty());

        // Yes stages everything and the Commits tab waits for the commit.
        app.start_amend_into();
        app.confirm_run();
        assert!(app.amend_picking());
        assert_eq!(tab(&app), RepoTab::Commits);
        settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
        assert_eq!(runs()[0], ["add", "--all"]);

        // While what was staged is not read yet, a pick only says so.
        read_as(&mut app);
        app.refresh_repo_view();
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        app.pick_amend_into("cccc3333");
        assert!(app.amend_picking());
        assert_eq!(runs().len(), 1);

        *backend.details.lock().unwrap() = Some(lists('M'));
        app.refresh_repo_view();
        settle(
            &mut app,
            |a| matches!(&a.repo_view.as_ref().unwrap().details, Some(Ok(d)) if d.states["a.rs"].staged()),
        );
        read_as(&mut app);

        // A merge cannot be picked; the picking goes on.
        assert!(!app.can_pick_amend_into("bbbb2222"));
        app.pick_amend_into("bbbb2222");
        assert!(app.amend_picking());
        assert!(app.repo_view.as_ref().unwrap().rewrite_wanted.is_none());

        // Esc cancels: a pick then does nothing.
        app.cancel_amend_pick();
        assert!(!app.amend_picking());
        assert!(!app.can_pick_amend_into("cccc3333"));
        app.pick_amend_into("cccc3333");
        assert!(app.repo_view.as_ref().unwrap().rewrite_wanted.is_none());

        // With something staged the picking starts at once; another tab
        // ends it.
        app.switch_repo_tab(RepoTab::Files);
        app.start_amend_into();
        assert!(app.confirm.is_none());
        assert!(app.amend_picking());
        assert_eq!(tab(&app), RepoTab::Commits);
        app.switch_repo_tab(RepoTab::Files);
        assert!(!app.amend_picking());

        // The first commit of the repository can be picked: what is
        // staged goes into it, rebased from the root.
        app.start_amend_into();
        assert!(app.can_pick_amend_into("dddd4444"));
        app.pick_amend_into("dddd4444");
        assert!(!app.amend_picking());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
        let ran = runs();
        assert_eq!(ran[1], ["commit", "--message", "fixup! dddd4444"]);
        assert_eq!(
            ran[2],
            [
                "-c",
                "sequence.editor=true",
                "rebase",
                "-i",
                "--autosquash",
                "--autostash",
                "--rebase-merges",
                "--root",
            ]
        );
    }

    #[test]
    fn a_commit_of_the_branch_is_reverted_at_once_and_a_merge_is_not() {
        use crate::domain::details::{RepoTab, parse_log};
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details {
            commits: parse_log(
                "aaaa1111\taaaa111\tAda\t2\tthen\t\tFix the thing\tbbbb2222\n\
                 bbbb2222\tbbbb222\tAda\t1\tthen\t\tMerge side\tcccc3333 dddd4444\n",
            ),
            ..Details::default()
        });
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new(PathBuf::from("/x/a"))];
        let runs = || -> Vec<String> {
            let runs = backend.runs.lock().unwrap();
            runs.iter().map(|r| r.1.join(" ")).collect()
        };
        // The card is read again after every command, and what was read
        // before may still be on its way: set anew before each act.
        let read_as = |app: &mut App, snap: Snapshot| {
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        let on_main = || snapshot(Counts::default(), Upstream::None, &["main"]);

        // Without an open view there is nothing to revert.
        read_as(&mut app, on_main());
        assert!(!app.can_revert("aaaa1111"));
        app.revert("aaaa1111");

        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });

        // Only in the Commits tab, and in Branches, where a clean
        // repository opens, for a commit the Commits tab lists
        // ([mgit-1093](https://github.com/paxel/multigit/issues/178)).
        read_as(&mut app, on_main());
        app.switch_repo_tab(RepoTab::Reflog);
        assert!(!app.can_revert("aaaa1111"));
        app.revert("aaaa1111");
        app.switch_repo_tab(RepoTab::Branches);
        assert!(app.can_revert("aaaa1111"));
        assert!(!app.can_revert("12345678"));
        app.switch_repo_tab(RepoTab::Commits);

        // Not in a rebase, and not without a branch.
        let mut rebasing = on_main();
        rebasing.state = RepoState::Rebasing;
        read_as(&mut app, rebasing);
        assert!(!app.can_revert("aaaa1111"));
        app.revert("aaaa1111");
        let mut detached = on_main();
        detached.status.head = Head::Detached("aaaa111".into());
        read_as(&mut app, detached);
        assert!(!app.can_revert("aaaa1111"));
        app.revert("aaaa1111");

        // A merge is not reverted, nor a commit that is not listed.
        read_as(&mut app, on_main());
        assert!(!app.can_revert("bbbb2222"));
        app.revert("bbbb2222");
        assert!(!app.can_revert("eeee5555"));
        app.revert("eeee5555");
        assert!(app.confirm.is_none());
        assert!(runs().is_empty());

        // It runs at once, without a question, and the view is read again.
        assert!(app.can_revert("aaaa1111"));
        let read = *backend.details_read.lock().unwrap();
        app.revert("aaaa1111");
        assert!(app.confirm.is_none());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
        assert_eq!(runs()[0], "revert --no-edit aaaa1111");
        settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
    }

    #[test]
    fn the_commit_dialog_starts_with_the_ticket_key_of_the_branch() {
        use crate::domain::details::{BranchEntry, ChangeKind, parse_log};
        use crate::domain::staging::FileState;
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details {
            files: vec![FileChange {
                path: "a.rs".into(),
                kind: ChangeKind::Modified,
            }],
            states: [(
                "a.rs".to_string(),
                FileState {
                    index: 'M',
                    worktree: '.',
                },
            )]
            .into_iter()
            .collect(),
            commits: parse_log("aa\taa\tA\t1\td\t\t[ABC-9] Fix logout\n"),
            branches: vec![BranchEntry {
                name: "feature/ABC-12-login".into(),
                current: true,
            }],
            stashes: Vec::new(),
            reflog: Vec::new(),
        });
        let mut app = app_with(backend, None);
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        app.start_commit();
        assert_eq!(app.commit_dialog.as_ref().unwrap().text, "[ABC-12] ");
        // The earlier messages are read for Shift+Up.
        settle(&mut app, |a| {
            !a.commit_dialog
                .as_ref()
                .unwrap()
                .history
                .messages
                .is_empty()
        });
        assert!(app.commit_history(true));
        assert_eq!(
            app.commit_dialog.as_ref().unwrap().text,
            "Earlier\n\nWith a body."
        );
        assert!(app.commit_history(false));
        assert_eq!(app.commit_dialog.as_ref().unwrap().text, "[ABC-12] ");
        // The user's template comes first, and finds what it is told to.
        app.commit_dialog = None;
        app.config.commit_id_pattern = r"(\d+)-login".into();
        app.config.commit_template = "#{id} ".into();
        app.start_commit();
        assert_eq!(app.commit_dialog.as_ref().unwrap().text, "#12 ");
        // A branch the expression finds nothing in starts empty.
        app.commit_dialog = None;
        app.config.commit_id_pattern = "nothing".into();
        app.start_commit();
        assert_eq!(app.commit_dialog.as_ref().unwrap().text, "");
    }

    #[test]
    fn repository_view_loads_its_lists_follows_the_card_and_keeps_a_held_selection() {
        use crate::domain::details::{ChangeKind, FileChange, parse_log};
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new("/x/a".into()), Card::new("/x/b".into())];
        let file = |path: &str| FileChange {
            path: path.into(),
            kind: ChangeKind::Modified,
        };
        let lists = |files: &[&str]| Details {
            states: Default::default(),
            stashes: Vec::new(),
            reflog: Vec::new(),
            files: files.iter().map(|f| file(f)).collect(),
            commits: parse_log("aaaa\taa\tAda\t1\tthen\t\tone\n"),
            branches: vec![],
        };
        let view = |app: &App| app.repo_view.clone().unwrap();
        let read = || *backend.details_read.lock().unwrap();

        // A repository that cannot be read shows the error.
        app.open_repo_view(Path::new("/x/a"));
        assert_eq!(view(&app).details, None);
        settle(&mut app, |a| view(a).details.is_some());
        assert_eq!(view(&app).details, Some(Err("not a git repository".into())));

        *backend.details.lock().unwrap() = Some(lists(&["one.rs", "two.rs"]));
        app.refresh_repo_view();
        settle(&mut app, |a| matches!(view(a).details, Some(Ok(_))));

        let target = DiffTarget::File(file("two.rs"));
        app.select_in_repo_view(target.clone());
        assert_eq!(view(&app).diff, None);
        settle(&mut app, |a| view(a).diff.is_some());
        assert!(view(&app).diff.unwrap().unwrap().contains("+++ b/two.rs"));
        // A diff nobody asks for any more is dropped.
        app.handle_event(Event::Diff {
            repo: "/x/a".into(),
            target: DiffTarget::Commit("aaaa".into()),
            result: Ok("stale".into()),
        });
        app.handle_event(Event::Diff {
            repo: "/x/b".into(),
            target: target.clone(),
            result: Ok("other repository".into()),
        });
        assert!(view(&app).diff.unwrap().unwrap().contains("two.rs"));

        // The card of the open repository changes: the lists are read again
        // and the selection, still in them, stays with its diff.
        let probed = |repo: &str, modified| Event::Probed {
            repo: repo.into(),
            result: Box::new(Ok(snapshot(
                Counts {
                    modified,
                    ..Counts::default()
                },
                Upstream::None,
                &["main"],
            ))),
            cause: ProbeCause::Poll,
        };
        for repo in ["/x/a", "/x/b"] {
            app.handle_event(probed(repo, 0));
        }
        let before = read();
        app.handle_event(probed("/x/b", 1));
        assert_eq!(read(), before, "another card's change reads nothing");
        app.handle_event(probed("/x/a", 1));
        settle(&mut app, |_| read() == before + 1);
        app.handle_events();
        assert_eq!(view(&app).selected, Some(target));
        assert!(
            view(&app).diff.is_some(),
            "the old diff stays until the new one is in"
        );

        // The selected file is gone after a reload: so is the selection.
        *backend.details.lock().unwrap() = Some(lists(&["one.rs"]));
        app.refresh_repo_view();
        settle(&mut app, |a| view(a).selected.is_none());
        assert_eq!(view(&app).diff, None);

        // Tabs keep what was picked in them; Back and Forward step
        // through tabs and picks.
        assert_eq!(
            view(&app).tab,
            RepoTab::Branches,
            "no changes known: branches"
        );
        let commit = DiffTarget::Commit("aaaa".into());
        let one = DiffTarget::File(file("one.rs"));
        app.switch_repo_tab(RepoTab::Commits);
        app.select_in_repo_view(commit.clone());
        app.switch_repo_tab(RepoTab::Files);
        assert_eq!(
            (view(&app).tab, view(&app).selected),
            (RepoTab::Files, None)
        );
        app.switch_repo_tab(RepoTab::Files);
        app.select_in_repo_view(one.clone());
        app.switch_repo_tab(RepoTab::Commits);
        assert_eq!(view(&app).selected, Some(commit.clone()), "kept in its tab");
        assert_eq!(view(&app).diff, None);
        settle(&mut app, |a| view(a).diff.is_some());
        app.switch_repo_tab(RepoTab::Files);
        assert_eq!(view(&app).selected, Some(one.clone()));
        // Branches, Commits, Commits+aaaa, Files, Files+one, Commits+aaaa,
        // Files+one.
        assert!(!view(&app).trail.can_forward());
        app.repo_view_back();
        assert_eq!(
            (view(&app).tab, view(&app).selected),
            (RepoTab::Commits, Some(commit.clone()))
        );
        app.repo_view_back();
        assert_eq!(view(&app).selected, Some(one.clone()));
        app.repo_view_back();
        assert_eq!(
            (view(&app).tab, view(&app).selected),
            (RepoTab::Files, None)
        );
        app.repo_view_forward();
        assert_eq!(view(&app).selected, Some(one.clone()));
        // A place whose pick is gone shows its tab without a pick.
        *backend.details.lock().unwrap() = Some(lists(&[]));
        app.refresh_repo_view();
        settle(&mut app, |a| view(a).selected.is_none());
        app.repo_view_back();
        app.repo_view_forward();
        assert_eq!(
            (view(&app).tab, view(&app).selected),
            (RepoTab::Files, None)
        );
        for _ in 0..9 {
            app.repo_view_back();
        }
        assert_eq!(view(&app).tab, RepoTab::Branches);
        assert!(!view(&app).trail.can_back());
        app.repo_view_forward();

        // Folders of the tree fold and unfold.
        app.toggle_repo_folder("src/");
        assert!(view(&app).closed.contains("src/"));
        app.toggle_repo_folder("src/");
        assert!(view(&app).closed.is_empty());

        // A repository with changes opens on them.
        app.handle_event(probed("/x/b", 2));
        app.open_repo_view(Path::new("/x/b"));
        assert_eq!(view(&app).tab, RepoTab::Files);
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| view(a).details.is_some());

        // Lists of a repository whose view is not open are dropped.
        app.handle_event(Event::Details {
            repo: "/x/b".into(),
            result: Err("other".into()),
        });
        assert!(matches!(view(&app).details, Some(Ok(_))));
        app.close_repo_view();
        app.refresh_repo_view();
        app.select_in_repo_view(DiffTarget::Commit("aaaa".into()));
        app.switch_repo_tab(RepoTab::Graph);
        app.toggle_repo_folder("src/");
        app.repo_view_back();
        app.repo_view_forward();
        app.handle_event(Event::Details {
            repo: "/x/a".into(),
            result: Err("closed".into()),
        });
        assert!(app.repo_view.is_none());
    }

    #[test]
    fn the_board_switches_between_cards_and_compact_rows() {
        let mut app = app_with(Arc::default(), None);
        assert!(!app.config.compact, "cards when nothing was chosen");
        app.toggle_compact();
        assert!(app.config.compact, "the choice is a setting");
        app.toggle_compact();
        assert!(!app.config.compact);
    }

    #[test]
    fn the_file_lists_switch_between_tree_and_flat_and_commit_folders_fold() {
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        let mut app = app_with(backend, None);
        assert!(app.config.file_tree, "a tree when nothing was chosen");
        app.open_repo_view(Path::new("/x/a"));
        let file = |path: &str| FileChange {
            path: path.into(),
            kind: crate::domain::details::ChangeKind::Modified,
        };
        let commit = CommitDetail {
            hash: "a".repeat(40),
            parents: vec![],
            author: "A".into(),
            email: "a@x".into(),
            committer: None,
            date: String::new(),
            refs: vec![],
            message: "m".into(),
            files: vec![file("src/ui/view.rs"), file("README.md")],
            lines: Default::default(),
        };
        let shape = |app: &App| -> Vec<String> {
            let view = app.repo_view.as_ref().unwrap();
            commit_rows(&commit, view)
                .into_iter()
                .map(|row| match row {
                    CommitRow::Folder(f) => format!("{}{}/", "  ".repeat(f.depth), f.name),
                    CommitRow::File(f, ..) => format!("{}{}", "  ".repeat(f.depth), f.name),
                    CommitRow::Line(..) | CommitRow::Note(_) => "line".into(),
                })
                .collect()
        };
        assert_eq!(shape(&app), ["src/ui/", "  view.rs", "README.md"]);
        app.toggle_commit_folder("src/ui/");
        assert_eq!(shape(&app), ["src/ui/", "README.md"]);
        // Another commit starts unfolded.
        app.select_in_repo_view(DiffTarget::Commit("b".repeat(40)));
        assert_eq!(shape(&app), ["src/ui/", "  view.rs", "README.md"]);

        app.toggle_file_tree();
        assert!(!app.config.file_tree, "the choice is a setting");
        assert_eq!(shape(&app), ["src/ui/view.rs", "README.md"]);
        // A view opened later takes the setting.
        app.close_repo_view();
        app.open_repo_view(Path::new("/x/a"));
        assert!(!app.repo_view.as_ref().unwrap().tree);
    }

    #[test]
    fn a_parent_is_marked_in_the_list_after_more_pages_or_else_in_the_graph() {
        use crate::domain::graph::{GraphCommit, GraphRef, RefKind};
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        *backend.log_length.lock().unwrap() = 1500;
        *backend.branches.lock().unwrap() = Some(branches_data());
        let hash = |i: usize| fake_commit(i).hash;
        let commit = |hash: &str, parent: &str| GraphCommit {
            hash: hash.into(),
            parents: vec![parent.into()],
            author: "Ada".into(),
            subject: "s".into(),
        };
        // The far parent sits in the middle of a folded run of the graph.
        *backend.graph.lock().unwrap() = Some(GraphData {
            commits: vec![
                commit("tip", "p1"),
                commit("p1", &hash(1450)),
                commit(&hash(1450), "p3"),
                commit("p3", "p4"),
            ],
            refs: vec![GraphRef {
                name: "main".into(),
                kind: RefKind::Local,
                hash: "tip".into(),
                time: 0,
            }],
            hidden: 0,
            cut: false,
        });
        let mut app = app_with(backend.clone(), None);
        let view = |app: &App| app.repo_view.clone().unwrap();
        let commits = |app: &App| view(app).details.unwrap().unwrap().commits.len();
        let picked = |i: usize| Some(DiffTarget::Commit(hash(i)));
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            view(a).details.is_some() && matches!(view(a).branches.log, Some(Ok(_)))
        });

        // Branches: a parent of the middle column is marked there; the tab
        // stays.
        assert_eq!(view(&app).tab, RepoTab::Branches);
        app.go_to_parent("main");
        assert_eq!(view(&app).tab, RepoTab::Branches);
        assert_eq!(view(&app).selected, Some(DiffTarget::Commit("main".into())));
        assert_eq!(view(&app).reveal.as_deref(), Some("main"));

        // Commits: a listed parent is marked in the list.
        app.switch_repo_tab(RepoTab::Commits);
        assert_eq!(commits(&app), 100);
        app.go_to_parent(&hash(5));
        assert_eq!(view(&app).selected, picked(5));
        assert_eq!(view(&app).reveal, Some(hash(5)));
        // One not read yet: the list reads on until it holds it.
        app.go_to_parent(&hash(250));
        assert!(view(&app).seek.is_some());
        settle(&mut app, |a| {
            view(a).seek.is_none() && !view(a).loading_commits
        });
        assert_eq!(commits(&app), 300);
        assert_eq!(view(&app).tab, RepoTab::Commits);
        assert_eq!(view(&app).selected, picked(250));
        assert_eq!(view(&app).reveal, Some(hash(250)));
        // Past the pages it may read: the Graph tab, with the parent marked
        // and its folded run unfolded.
        app.go_to_parent(&hash(1450));
        settle(&mut app, |a| view(a).tab == RepoTab::Graph);
        assert_eq!(commits(&app), 300 + parents::SEEK_PAGES * 100);
        settle(&mut app, |a| view(a).graph.is_some());
        assert_eq!(view(&app).selected, picked(1450));
        assert_eq!(view(&app).reveal, Some(hash(1450)));
        assert!(view(&app).graph_open.contains("p1"));
        // Back goes to where the parent was gone to from.
        app.repo_view_back();
        assert_eq!(view(&app).tab, RepoTab::Commits);

        // A parent the middle column of Branches does not hold: the graph.
        app.switch_repo_tab(RepoTab::Branches);
        app.go_to_parent("p3");
        assert_eq!(view(&app).tab, RepoTab::Graph);
        assert_eq!(view(&app).selected, Some(DiffTarget::Commit("p3".into())));
    }

    #[test]
    fn commits_come_in_pages_and_a_commit_unfolds_its_files() {
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        *backend.log_length.lock().unwrap() = 230;
        let mut app = app_with(backend.clone(), None);
        let view = |app: &App| app.repo_view.clone().unwrap();
        let commits = |app: &App| view(app).details.unwrap().unwrap().commits.len();
        app.load_more_commits();
        app.toggle_commit_file("a.rs");
        app.open_repo_view(Path::new("/x/a"));
        app.load_more_commits();
        assert!(!view(&app).loading_commits, "nothing to add to yet");
        settle(&mut app, |a| view(a).details.is_some());
        assert_eq!(commits(&app), 100);
        assert!(view(&app).more_commits);

        // The next page is asked for once, however often the end shows.
        app.load_more_commits();
        app.load_more_commits();
        assert!(view(&app).loading_commits);
        settle(&mut app, |a| !view(a).loading_commits);
        assert_eq!(commits(&app), 200);
        // A page that does not follow the list is dropped.
        app.handle_event(Event::Log {
            repo: "/x/a".into(),
            skip: 100,
            result: Ok(vec![fake_commit(1)]),
            more: true,
        });
        app.handle_event(Event::Log {
            repo: "/x/other".into(),
            skip: 200,
            result: Ok(vec![fake_commit(1)]),
            more: true,
        });
        assert_eq!(commits(&app), 200);
        app.load_more_commits();
        settle(&mut app, |a| !view(a).loading_commits);
        assert_eq!(commits(&app), 230);
        assert!(!view(&app).more_commits, "a short page ends the history");
        app.load_more_commits();
        assert!(!view(&app).loading_commits);
        // A reload reads as many as the list held.
        let read = *backend.details_read.lock().unwrap();
        app.refresh_repo_view();
        settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
        app.handle_events();
        assert_eq!(commits(&app), 230);
        assert!(!view(&app).more_commits);

        // A file of the picked commit unfolds with its diff and folds.
        let hash = fake_commit(3).hash;
        app.toggle_commit_file("src/main.rs");
        assert!(view(&app).unfolded.is_empty(), "no commit picked");
        app.select_in_repo_view(DiffTarget::Commit(hash.clone()));
        settle(&mut app, |a| view(a).diff.is_some());
        app.toggle_commit_file("src/main.rs");
        assert_eq!(view(&app).unfolded.get("src/main.rs"), Some(&None));
        settle(&mut app, |a| view(a).unfolded["src/main.rs"].is_some());
        let diff = view(&app).unfolded["src/main.rs"].clone().unwrap().unwrap();
        assert!(diff.contains("+after in src/main.rs"), "{diff}");
        assert!(view(&app).diff.unwrap().unwrap().contains("Ada Lovelace"));
        // The diff of a file of another commit, or of a folded file, is
        // dropped.
        for (hash, path) in [("ffff", "src/main.rs"), (hash.as_str(), "other.rs")] {
            app.handle_event(Event::Diff {
                repo: "/x/a".into(),
                target: DiffTarget::CommitFile {
                    hash: hash.into(),
                    path: path.into(),
                },
                result: Ok("stale".into()),
            });
        }
        assert_eq!(view(&app).unfolded.len(), 1);
        assert!(
            !view(&app).unfolded["src/main.rs"]
                .clone()
                .unwrap()
                .unwrap()
                .contains("stale")
        );
        app.toggle_commit_file("src/main.rs");
        assert!(view(&app).unfolded.is_empty());
        // Another pick folds everything.
        app.toggle_commit_file("docs/new.md");
        app.select_in_repo_view(DiffTarget::Commit(fake_commit(4).hash));
        assert!(view(&app).unfolded.is_empty());

        // A page that cannot be read ends the list with a word about it.
        *backend.log_length.lock().unwrap() = 100;
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| view(a).details.is_some());
        *backend.log_length.lock().unwrap() = usize::MAX;
        app.load_more_commits();
        settle(&mut app, |a| !view(a).loading_commits);
        assert!(!view(&app).more_commits);
        assert_eq!(app.toasts.len(), 1);
        assert!(app.toasts[0].text.contains("history unreadable"));
    }

    #[test]
    fn the_graph_is_read_for_its_tab_and_keeps_its_pick_while_it_holds_it() {
        use crate::domain::graph::GraphCommit;
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        let commit = |hash: &str| GraphCommit {
            hash: hash.into(),
            parents: vec![],
            author: String::new(),
            subject: String::new(),
        };
        let mut app = app_with(backend.clone(), None);
        let view = |app: &App| app.repo_view.clone().unwrap();
        let read = || *backend.graphs_read.lock().unwrap();
        app.unfold_graph_run("aa");
        app.show_old_branches();
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| view(a).details.is_some());
        app.refresh_repo_view();
        settle(&mut app, |_| *backend.details_read.lock().unwrap() == 2);
        assert_eq!(read(), 0, "nobody looked at the graph yet");

        // The tab reads the graph, once; an unreadable one shows why.
        app.switch_repo_tab(RepoTab::Graph);
        assert_eq!(view(&app).graph, None);
        settle(&mut app, |a| view(a).graph.is_some());
        assert_eq!(view(&app).graph, Some(Err("no graph".into())));
        *backend.graph.lock().unwrap() = Some(GraphData {
            commits: vec![commit("aa"), commit("bb")],
            ..GraphData::default()
        });
        app.switch_repo_tab(RepoTab::Commits);
        app.switch_repo_tab(RepoTab::Graph);
        assert_eq!(read(), 1);
        app.refresh_repo_view();
        settle(&mut app, |a| matches!(view(a).graph, Some(Ok(_))));
        assert_eq!(read(), 2);

        // A commit only the graph has can be picked and outlives a reload.
        let target = DiffTarget::Commit("bb".into());
        app.select_in_repo_view(target.clone());
        app.refresh_repo_view();
        settle(&mut app, |_| read() == 3);
        app.handle_events();
        assert_eq!(view(&app).selected, Some(target.clone()));
        app.unfold_graph_run("aa");
        assert!(view(&app).graph_open.contains("aa"));

        // The old remote branches are asked for once.
        app.show_old_branches();
        app.show_old_branches();
        assert!(view(&app).with_old);
        settle(
            &mut app,
            |a| matches!(&view(a).graph, Some(Ok(graph)) if graph.refs.len() == 1),
        );
        assert_eq!(read(), 4);

        // The pick goes when its commit left the graph, in whatever tab.
        app.switch_repo_tab(RepoTab::Files);
        *backend.graph.lock().unwrap() = Some(GraphData {
            commits: vec![commit("aa")],
            ..GraphData::default()
        });
        app.refresh_repo_view();
        settle(&mut app, |_| read() == 5);
        app.handle_events();
        app.switch_repo_tab(RepoTab::Graph);
        assert_eq!(view(&app).selected, None);
        // A graph of a repository whose view is not open is dropped.
        app.handle_event(Event::Graph {
            repo: "/x/other".into(),
            result: Err("other".into()),
        });
        assert!(matches!(view(&app).graph, Some(Ok(_))));
    }

    /// The Branches tab's data of a clone on `main` with a `topic` branch
    /// that tracks `origin/topic`, and `origin/done` that nobody tracks;
    /// the tag `v1` is on `main`.
    pub fn branches_data() -> crate::domain::branches::BranchesData {
        use crate::domain::branches::{Read, parse_branch_refs};
        use crate::domain::graph::{GraphRef, RefKind};
        let refs = "refs/heads/main\tm\t300\torigin/main\t\t\n\
refs/heads/topic\tt\t200\torigin/topic\tbehind 2\t\n\
refs/remotes/origin/HEAD\tm\t300\t\t\trefs/remotes/origin/main\n\
refs/remotes/origin/main\tm\t300\t\t\t\n\
refs/remotes/origin/topic\tt2\t250\t\t\t\n\
refs/remotes/origin/done\td\t100\t\t\t\n";
        let mut data = parse_branch_refs(&Read {
            refs,
            remotes: "origin\n",
            merged: &["refs/remotes/origin/done".to_owned()]
                .into_iter()
                .collect(),
            current: Some("main"),
        });
        data.refs = vec![GraphRef {
            name: "v1".into(),
            kind: RefKind::Tag,
            hash: "m".into(),
            time: 300,
        }];
        data
    }

    /// The tags the remotes of [`branches_data`] have: `v2`, on a commit
    /// that is here.
    pub fn remote_tags() -> Vec<crate::domain::tags::RemoteTag> {
        vec![crate::domain::tags::RemoteTag {
            name: "v2".into(),
            hash: "c0ffee".into(),
        }]
    }

    #[test]
    fn the_branches_tab_shows_tags_here_and_asks_the_remote_for_its_own() {
        use crate::domain::tags::TagAct;
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        *backend.branches.lock().unwrap() = Some(branches_data());
        let mut app = app_with(backend.clone(), None);
        let view = |app: &App| app.repo_view.clone().unwrap();
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| matches!(view(a).branches.log, Some(Ok(_))));
        assert_eq!(app.local_tags(), ["v1"]);
        app.show_tags(BranchColumn::Local, true);
        assert!(app.shows_tags(BranchColumn::Local));
        // A tag's commits are read by its full name.
        app.pick_branch(BranchPick::Tag("v1".into()));
        settle(&mut app, |a| matches!(view(a).branches.log, Some(Ok(_))));
        assert_eq!(
            backend
                .branch_logs
                .lock()
                .unwrap()
                .last()
                .map(String::as_str),
            Some("refs/tags/v1")
        );
        // The remote cannot be asked: its column says why.
        app.show_tags(BranchColumn::Remote, true);
        settle(&mut app, |a| view(a).branches.remote_tag_list.is_some());
        assert!(matches!(view(&app).branches.remote_tag_list, Some(Err(_))));
        *backend.remote_tags.lock().unwrap() = Some(remote_tags());
        app.pick_remote("origin");
        settle(
            &mut app,
            |a| matches!(&view(a).branches.remote_tag_list, Some(Ok(tags)) if tags.len() == 1),
        );
        // A remote's tag: its commits by its commit, its menu deletes it
        // on that remote.
        let tag = remote_tags().remove(0);
        app.pick_branch(BranchPick::RemoteTag {
            name: tag.name.clone(),
            hash: tag.hash.clone(),
        });
        settle(&mut app, |a| matches!(view(a).branches.log, Some(Ok(_))));
        assert_eq!(
            backend
                .branch_logs
                .lock()
                .unwrap()
                .last()
                .map(String::as_str),
            Some("c0ffee")
        );
        let menu = app.remote_tag_menu(&tag);
        app.tag_act(menu[0].act.clone());
        let (_, question) = app.confirm.clone().unwrap().ask.unwrap();
        assert!(question.contains("v2 on origin"), "{question}");
        assert_eq!(
            app.confirm.clone().unwrap().command,
            "push origin --delete refs/tags/v2"
        );
        app.cancel_run();
        app.tag_act(TagAct::Checkout("refs/tags/v1".into()));
        settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
        assert_eq!(
            backend.runs.lock().unwrap()[0].1,
            ["switch", "--detach", "refs/tags/v1"]
        );
    }

    #[test]
    fn the_branches_tab_reads_its_branches_and_the_picked_one_s_commits() {
        use crate::domain::branches::BranchAct;
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        *backend.branches.lock().unwrap() = Some(branches_data());
        let mut app = app_with(backend.clone(), None);
        let view = |app: &App| app.repo_view.clone().unwrap();
        app.open_repo_view(Path::new("/x/a"));
        assert_eq!(
            view(&app).tab,
            RepoTab::Branches,
            "a clean repository opens on its branches"
        );
        settle(&mut app, |a| matches!(view(a).branches.log, Some(Ok(_))));
        // The checked-out branch and the remote of its upstream come first.
        assert_eq!(
            view(&app).branches.pick,
            Some(BranchPick::Local("main".into()))
        );
        assert_eq!(view(&app).branches.remote.as_deref(), Some("origin"));
        app.pick_branch(BranchPick::Remote("origin/done".into()));
        settle(&mut app, |a| matches!(view(a).branches.log, Some(Ok(_))));
        assert_eq!(
            *backend.branch_logs.lock().unwrap(),
            ["main", "origin/done"]
        );
        // A commit of the middle column outlives a reload and another
        // remote picked over it.
        let commit = Some(DiffTarget::Commit("origin/done".into()));
        app.select_in_repo_view(DiffTarget::Commit("origin/done".into()));
        assert_eq!(view(&app).selected, commit);
        app.refresh_repo_view();
        settle(&mut app, |_| backend.branch_logs.lock().unwrap().len() == 3);
        app.handle_events();
        assert_eq!(view(&app).selected, commit);
        app.pick_remote("origin");
        assert_eq!(view(&app).selected, commit);

        // The menus' entries run their git commands in the repository.
        app.branch_act(BranchAct::FastForward("topic".into()));
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
        app.branch_act(BranchAct::Merge("origin/done".into()));
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
        app.branch_act(BranchAct::RebaseOntoMain);
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 4);
        let runs: Vec<String> = backend
            .runs
            .lock()
            .unwrap()
            .iter()
            .map(|(_, args)| args.join(" "))
            .collect();
        assert_eq!(
            runs,
            [
                "fetch origin topic:topic",
                "merge --no-edit origin/done",
                "fetch origin",
                "rebase --rebase-merges --autostash origin/main"
            ]
        );
        // Deleting on the remote asks first; so does renaming there too.
        app.branch_act(BranchAct::DeleteRemote("origin/done".into()));
        let (_, question) = app.confirm.clone().unwrap().ask.unwrap();
        assert!(question.contains("done on origin"), "{question}");
        app.cancel_run();
        app.branch_act(BranchAct::Rename("topic".into()));
        assert!(matches!(
            &app.name_prompt,
            Some(NamePrompt::Rename { upstream: Some(up), .. }) if up == "origin/topic"
        ));
        app.rename_branch("topic", "bad name", true);
        assert!(app.toasts.iter().any(|t| t.text == "A name has no spaces"));
        app.rename_branch("topic", "feature", true);
        let steps = match app.confirm.clone().unwrap().job {
            Job::Steps(steps) => steps,
            other => panic!("{other:?}"),
        };
        assert_eq!(steps.len(), 3);
        assert_eq!(
            steps[2].join(" "),
            ["push", "origin", "--delete", "topic"].join(" ")
        );
        app.cancel_run();
        // A branch git does not delete because it is not merged is offered
        // to be deleted anyway.
        app.after_delete(
            "topic",
            Some("error: the branch 'topic' is not fully merged"),
        );
        assert_eq!(app.confirm.clone().unwrap().command, "branch -D topic");
        app.cancel_run();
        app.after_delete("topic", Some("error: something else"));
        assert!(app.confirm.is_none());
        // A new remote is shown once it is added.
        app.start_add_remote();
        app.add_remote("up", "");
        assert!(app.toasts.iter().any(|t| t.text == "The URL is empty"));
        app.add_remote("up", "https://example.com/r.git");
        assert_eq!(view(&app).branches.remote.as_deref(), Some("up"));
        app.remove_remote("up");
        assert_eq!(app.confirm.clone().unwrap().command, "remote remove up");
    }

    #[test]
    fn deleting_a_branch_here_or_on_the_remote_reloads_the_branches() {
        use crate::domain::branches::{BranchAct, Read, Tint, parse_branch_refs};
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        *backend.branches.lock().unwrap() = Some(branches_data());
        let mut app = app_with(backend.clone(), None);
        let data = |app: &App| {
            app.repo_view
                .as_ref()
                .and_then(|v| v.branches.data.clone())
                .and_then(Result::ok)
                .unwrap()
        };
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| a.branches_data().is_some());
        let tracked = |d: &crate::domain::branches::BranchesData| {
            d.remote_branch("origin/topic").unwrap().tint()
        };
        assert_eq!(tracked(&data(&app)), Tint::Green);
        // git dropped `topic` and with it what it tracked.
        let without_topic = "refs/heads/main\tm\t300\torigin/main\t\t\n\
refs/remotes/origin/main\tm\t300\t\t\t\n\
refs/remotes/origin/topic\tt2\t250\t\t\t\n";
        *backend.branches.lock().unwrap() = Some(parse_branch_refs(&Read {
            refs: without_topic,
            remotes: "origin\n",
            merged: &Default::default(),
            current: Some("main"),
        }));
        app.branch_act(BranchAct::Delete("topic".into()));
        settle(&mut app, |a| tracked(&data(a)) == Tint::Red);
        // The remote branch `main` tracks is deleted: `main` turns red.
        let main_gone = "refs/heads/main\tm\t300\torigin/main\tgone\t\n";
        *backend.branches.lock().unwrap() = Some(parse_branch_refs(&Read {
            refs: main_gone,
            remotes: "origin\n",
            merged: &Default::default(),
            current: Some("main"),
        }));
        app.branch_act(BranchAct::DeleteRemote("origin/main".into()));
        app.confirm_run();
        settle(&mut app, |a| {
            data(a).local("main").is_some_and(|b| b.tint() == Tint::Red)
        });
    }

    /// An app with sounds on, one card, and what its fake player was given.
    fn sound_app(fail: bool) -> (App, Arc<FakeDesktop>) {
        let desktop = Arc::new(FakeDesktop {
            fail,
            ..FakeDesktop::default()
        });
        let mut app = app_on(Arc::default(), desktop.clone(), None);
        app.config.sounds = true;
        app.cards = vec![Card::new("/x/a".into()), Card::new("/x/b".into())];
        (app, desktop)
    }

    fn counts_event(repo: &str, ahead: u32, behind: u32, cause: ProbeCause) -> Event {
        let upstream = Upstream::Tracking { ahead, behind };
        Event::Probed {
            repo: repo.into(),
            result: Box::new(Ok(snapshot(Counts::default(), upstream, &["main"]))),
            cause,
        }
    }

    #[test]
    fn new_commits_beep_and_boop_once_per_round_and_not_for_own_commands() {
        let (mut app, desktop) = sound_app(false);
        let played = || -> Vec<String> {
            let played = desktop.played.lock().unwrap();
            played.iter().map(|p| title(&p.0)).collect()
        };
        // First probes: no news.
        for repo in ["/x/a", "/x/b"] {
            app.handle_event(counts_event(repo, 0, 0, ProbeCause::Poll));
        }
        assert!(played().is_empty());

        // A background fetch brings remote commits to both cards: one beep.
        app.handle_event(counts_event("/x/a", 0, 2, ProbeCause::Fetch));
        app.handle_event(counts_event("/x/b", 0, 1, ProbeCause::Fetch));
        assert_eq!(played(), ["beep.wav"]);
        // A local commit made elsewhere: the boop has its own quiet time.
        app.handle_event(counts_event("/x/a", 1, 2, ProbeCause::Poll));
        assert_eq!(played(), ["beep.wav", "boop.wav"]);
        // The user's own command changed the counts: silent.
        app.handle_event(counts_event("/x/b", 3, 4, ProbeCause::Command));
        // Counts going down: silent.
        app.handle_event(counts_event("/x/a", 0, 0, ProbeCause::Poll));
        assert_eq!(played().len(), 2);

        // After the quiet time the same sound plays again.
        let later = Instant::now() + Duration::from_secs_f64(audio::QUIET_SECS + 0.1);
        app.sound_news(&[Sound::Beep], later);
        app.sound_news(&[Sound::Beep], later + Duration::from_secs(1));
        assert_eq!(played(), ["beep.wav", "boop.wav", "beep.wav"]);

        // Switched off: nothing.
        app.config.sounds = false;
        app.sound_news(&[Sound::Boop], later + Duration::from_secs(60));
        assert_eq!(played().len(), 3);
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn sound_file_follows_volume_and_the_users_file() {
        let (mut app, desktop) = sound_app(false);
        let last = || desktop.played.lock().unwrap().last().unwrap().1.clone();
        app.play_sound(Sound::Beep);
        let default_wav = last();
        assert_eq!(
            default_wav,
            audio::wav_bytes(&Sound::Beep.default_samples(), SAMPLE_RATE, 60)
        );
        app.config.sound_volume = 10;
        app.play_sound(Sound::Beep);
        assert_ne!(last(), default_wav, "made again at the new volume");

        // The user's own file: decoded and written as WAV at the volume.
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("own.wav");
        std::fs::write(&own, audio::wav_bytes(&[0.5; 400], 8000, 100)).unwrap();
        app.config.set_sound_file(Sound::Beep, Some(own));
        app.config.sound_volume = 100;
        app.play_sound(Sound::Beep);
        assert_eq!(last().len(), 44 + 800);
        assert_eq!(u32::from_le_bytes(last()[24..28].try_into().unwrap()), 8000);

        // A file that is no sound: said once, and the app's tone plays.
        let bad = dir.path().join("bad.mp3");
        std::fs::write(&bad, "text").unwrap();
        app.config.set_sound_file(Sound::Boop, Some(bad));
        app.play_sound(Sound::Boop);
        app.play_sound(Sound::Boop);
        assert_eq!(
            last(),
            audio::wav_bytes(&Sound::Boop.default_samples(), SAMPLE_RATE, 100)
        );
        let toasts: Vec<_> = app.toasts.iter().map(|t| t.text.clone()).collect();
        assert_eq!(toasts.len(), 1, "{toasts:?}");
        assert!(toasts[0].starts_with("Cannot read bad.mp3:"), "{toasts:?}");
    }

    #[test]
    fn a_missing_player_is_said_once_and_the_picker_sets_the_file() {
        let (mut app, _desktop) = sound_app(true);
        app.play_sound(Sound::Beep);
        app.play_sound(Sound::Boop);
        let toasts: Vec<_> = app.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(toasts, ["Cannot play sounds: no audio player found"]);

        app.open_sound_picker(Sound::Boop, || Some(PathBuf::from("/s/boop.ogg")));
        app.open_sound_picker(Sound::Beep, || panic!("second dialog opened"));
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.config.boop_file.is_none() {
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(5));
            app.take_picked_sound();
        }
        assert_eq!(app.config.boop_file, Some(PathBuf::from("/s/boop.ogg")));
        assert_eq!(app.config.beep_file, None);
        // A cancelled dialog changes nothing.
        app.open_sound_picker(Sound::Boop, || None);
        std::thread::sleep(Duration::from_millis(50));
        app.take_picked_sound();
        app.take_picked_sound();
        assert_eq!(app.config.boop_file, Some(PathBuf::from("/s/boop.ogg")));
    }

    #[test]
    fn music_plays_in_the_kawaii_theme_with_music_on_and_nowhere_else() {
        let desktop = Arc::new(FakeDesktop::default());
        let mut app = app_on(Arc::default(), desktop.clone(), None);
        let wait_for_passage = |n: usize| {
            let deadline = Instant::now() + Duration::from_secs(60);
            while desktop.music.lock().unwrap().len() < n {
                assert!(Instant::now() < deadline, "no music");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        app.config.music = true;
        app.sync_music();
        assert!(!app.music_plays(), "not in another theme");
        app.config.theme = Theme::Kawaii;
        app.config.music = false;
        app.sync_music();
        assert!(!app.music_plays(), "not while switched off");

        app.config.music = true;
        app.sync_music();
        app.sync_music();
        assert!(app.music_plays());
        wait_for_passage(1);
        // A slider that is still dragged changes nothing yet; let go, the
        // passage goes on at the new volume in a player of its own.
        app.config.music_volume = 5;
        app.pointer_held = true;
        app.sync_music();
        assert_eq!(app.music_volume_playing(), Some(40));
        app.pointer_held = false;
        app.sync_music();
        assert_eq!(app.music_volume_playing(), Some(5));
        wait_for_passage(2);
        let passages = desktop.music.lock().unwrap().clone();
        assert!(passages[1] <= passages[0], "the rest: {passages:?}");

        // Another theme ends it; back in Kawaii it starts again.
        app.config.theme = Theme::Dark;
        app.sync_music();
        assert!(!app.music_plays());
        app.config.theme = Theme::Kawaii;
        app.sync_music();
        wait_for_passage(3);
        assert_eq!(
            desktop.music.lock().unwrap().len(),
            3,
            "one player at a time"
        );
        assert!(app.toasts.is_empty());
        // The app going away ends the player.
        drop(app);
    }

    #[test]
    fn music_without_a_player_is_said_once_and_not_tried_again() {
        let desktop = Arc::new(FakeDesktop {
            fail: true,
            ..FakeDesktop::default()
        });
        let mut app = app_on(Arc::default(), desktop, None);
        app.config.theme = Theme::Kawaii;
        app.config.music = true;
        app.sync_music();
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.toasts.is_empty() {
            assert!(Instant::now() < deadline, "no error");
            std::thread::sleep(Duration::from_millis(5));
            app.sync_music();
        }
        for _ in 0..5 {
            app.sync_music();
        }
        assert!(!app.music_plays());
        let toasts: Vec<_> = app.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(toasts, ["Cannot play music: no audio player found"]);
        // Switched off and on again, it is tried again.
        app.config.music = false;
        app.sync_music();
        app.config.music = true;
        app.sync_music();
        assert!(app.music_plays());
    }

    #[test]
    fn destructive_bulk_needs_confirmation_single_does_not() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        let repos = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        app.start_run("reset --hard", repos.clone());
        assert!(app.confirm.is_some());
        assert!(app.log.is_empty());
        app.cancel_run();
        assert!(app.confirm.is_none());

        app.start_run("reset --hard", vec![PathBuf::from("/a")]);
        assert!(app.confirm.is_none());
        app.start_run("reset --hard", repos);
        app.confirm_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
        assert_eq!(app.log.len(), 2);
    }

    #[test]
    fn cli_runs_in_marked_repos_and_records_history() {
        let backend = Arc::new(FakeBackend::default());
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dirs(dir.path(), dir.path());
        let mut app = app_with(backend.clone(), Some(paths.clone()));
        app.cards = vec![Card::new("/a".into()), Card::new("/b".into())];
        app.run_cli_line("status");
        assert!(app.log.is_empty(), "nothing marked: nothing runs");
        app.marked.insert("/b".into());
        app.run_cli_line("log --format='%h %s'");
        settle(&mut app, |a| a.cards[1].last_command == Some(true));
        let runs = backend.runs.lock().unwrap().clone();
        assert_eq!(
            runs,
            vec![(
                PathBuf::from("/b"),
                vec!["log".to_owned(), "--format=%h %s".to_owned()]
            )]
        );
        assert_eq!(app.history.entries(), &["log --format='%h %s'"]);
        assert_eq!(store::load_history(&paths.history_file), app.history);
        let run = app.log.runs().next().unwrap();
        assert!(
            matches!(&run.sections[0].state, SectionState::Done(o) if o.stdout == "ran log --format=%h %s")
        );
    }

    #[test]
    fn typed_git_prefix_is_dropped_from_run_and_history() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new("/a".into())];
        app.marked.insert("/a".into());
        app.run_cli_line("git pull --rebase");
        settle(&mut app, |a| a.cards[0].last_command == Some(true));
        assert_eq!(
            backend.runs.lock().unwrap().clone(),
            vec![(
                PathBuf::from("/a"),
                vec!["pull".to_owned(), "--rebase".to_owned()]
            )]
        );
        assert_eq!(app.history.entries(), &["pull --rebase"]);
        assert_eq!(app.log.runs().next().unwrap().command, "pull --rebase");
    }

    #[test]
    fn shell_lines_always_need_confirmation_and_keep_their_bang() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new("/a".into())];
        app.marked.insert("/a".into());
        app.run_cli_line("! ls | wc -l");
        // One repo is enough: a shell line can do anything.
        let pending = app.confirm.clone().unwrap();
        assert_eq!(pending.command, "! ls | wc -l");
        assert_eq!(pending.job, Job::Shell("ls | wc -l".into()));
        assert!(app.log.is_empty());
        assert_eq!(app.history.entries(), &["! ls | wc -l"]);
        app.confirm_run();
        settle(&mut app, |a| a.cards[0].last_command == Some(true));
        assert_eq!(
            backend.shell_runs.lock().unwrap().clone(),
            vec![(PathBuf::from("/a"), "ls | wc -l".to_owned())]
        );
        assert!(backend.runs.lock().unwrap().is_empty());
        assert_eq!(app.log.runs().next().unwrap().command, "! ls | wc -l");

        app.run_cli_line("!   ");
        assert!(app.confirm.is_none(), "an empty shell line runs nothing");
        assert_eq!(app.history.entries().len(), 1);
    }

    #[test]
    fn shell_button_asks_too() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new("/a".into())];
        app.config.buttons = vec![crate::domain::config::ButtonDef::new("make", "!make test")];
        app.run_button(0, Path::new("/a"));
        assert_eq!(
            app.confirm.as_ref().map(|p| &p.job),
            Some(&Job::Shell("make test".into()))
        );
        app.cancel_run();
        assert!(backend.shell_runs.lock().unwrap().is_empty());
    }

    #[test]
    fn unparsable_command_toasts() {
        let mut app = app_with(Arc::default(), None);
        app.start_run("log 'unclosed", vec![PathBuf::from("/a")]);
        assert!(app.log.is_empty());
        assert!(app.toasts[0].text.starts_with("Cannot parse command"));
    }

    #[test]
    fn buttons_run_on_card_or_marked() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.cards = vec![Card::new("/a".into()), Card::new("/b".into())];
        app.run_button(2, Path::new("/a"));
        app.marked
            .extend([PathBuf::from("/a"), PathBuf::from("/b")]);
        app.run_button_on_marked(0);
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
        let mut runs = backend.runs.lock().unwrap().clone();
        runs.sort();
        assert_eq!(
            runs,
            vec![
                (
                    PathBuf::from("/a"),
                    vec!["pull".to_owned(), "--ff-only".to_owned()]
                ),
                (PathBuf::from("/a"), vec!["push".to_owned()]),
                (
                    PathBuf::from("/b"),
                    vec!["pull".to_owned(), "--ff-only".to_owned()]
                ),
            ]
        );
    }

    #[test]
    fn tick_polls_fetches_and_persists_config() {
        let backend = Arc::new(FakeBackend::default());
        *backend.snapshot.lock().unwrap() =
            Some(snapshot(Counts::default(), Upstream::None, &["main"]));
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dirs(dir.path(), dir.path());
        let mut app = app_with(backend.clone(), Some(paths.clone()));
        app.cards = vec![Card::new("/a".into())];
        app.config.concurrency = 3;
        app.tick(Instant::now());
        settle(&mut app, |a| {
            a.cards[0].snapshot().is_some() && !a.vocab.subcommands.is_empty()
        });
        let runs = backend.runs.lock().unwrap().clone();
        assert_eq!(
            runs,
            vec![(
                PathBuf::from("/a"),
                vec!["fetch".to_owned(), "--all".to_owned(), "--prune".to_owned()]
            )]
        );
        assert_eq!(
            store::load_config(&paths.config_file).unwrap().concurrency,
            3
        );
    }

    /// An app whose cards are `paths`, each on a branch that tracks its
    /// upstream, and whose backend probes them as on `main` and `probed`.
    fn tracking_cards(paths: &[&str]) -> (Arc<FakeBackend>, App) {
        let backend = Arc::new(FakeBackend::default());
        let tracking = Upstream::Tracking {
            ahead: 0,
            behind: 0,
        };
        *backend.snapshot.lock().unwrap() =
            Some(snapshot(Counts::default(), tracking, &["main", "probed"]));
        let mut app = app_with(backend.clone(), None);
        app.cards = paths
            .iter()
            .map(|p| {
                let mut card = Card::new(PathBuf::from(p));
                card.probe = Some(Ok(snapshot(Counts::default(), tracking, &["main"])));
                card
            })
            .collect();
        (backend, app)
    }

    /// Wait until every card was probed after the tick.
    fn settle_probes(app: &mut App) {
        settle(app, |a| {
            a.cards
                .iter()
                .all(|c| c.snapshot().is_some_and(|s| s.refs.branches.len() == 2))
        });
    }

    /// The repositories fetched, in name order.
    fn fetched(backend: &FakeBackend) -> Vec<PathBuf> {
        let runs = backend.runs.lock().unwrap();
        let mut repos: Vec<PathBuf> = runs
            .iter()
            .filter(|(_, args)| args.first().is_some_and(|a| a == "fetch"))
            .map(|(repo, _)| repo.clone())
            .collect();
        // The fetches run on threads of their own, in any order.
        repos.sort();
        repos
    }

    #[test]
    fn autofetch_takes_only_shown_repositories_with_an_upstream() {
        let (backend, mut app) =
            tracking_cards(&["/app-a", "/app-none", "/app-detached", "/other"]);
        app.cards[1].probe = Some(Ok(snapshot(Counts::default(), Upstream::None, &["main"])));
        let mut detached = snapshot(Counts::default(), Upstream::None, &["main"]);
        detached.status.head = Head::Detached("abc1234".into());
        app.cards[2].probe = Some(Ok(detached));
        app.filter = "app".into();
        app.tick(Instant::now());
        settle_probes(&mut app);
        assert_eq!(fetched(&backend), [PathBuf::from("/app-a")]);
    }

    #[test]
    fn autofetch_off_fetches_nothing_but_refreshes_every_card() {
        let (backend, mut app) = tracking_cards(&["/a", "/b"]);
        let now = Instant::now();
        assert_eq!(app.autofetch_label(now), "Autofetch: on");
        app.toggle_autofetch();
        assert!(!app.config.autofetch);
        assert_eq!(app.autofetch_label(now), "Autofetch: off");
        app.tick(now);
        settle_probes(&mut app);
        assert_eq!(fetched(&backend), Vec::<PathBuf>::new());
    }

    #[test]
    fn the_fetch_cap_pauses_autofetch_but_not_the_user() {
        let (backend, mut app) = tracking_cards(&["/a", "/b", "/c"]);
        app.config.fetch_cap_per_hour = 2;
        let now = Instant::now();
        app.tick(now);
        settle_probes(&mut app);
        assert_eq!(
            fetched(&backend),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        let said = |app: &App| {
            app.toasts
                .iter()
                .filter(|t| t.text == "Fetch limit of 2/h reached, paused for 15 min")
                .count()
        };
        assert_eq!(said(&app), 1);
        assert_eq!(app.autofetch_label(now), "Autofetch: paused 15 min");
        let later = now + Duration::from_secs(150);
        assert_eq!(app.autofetch_label(later), "Autofetch: paused 13 min");

        // The next due fetch only refreshes: still paused, and the toast
        // (gone by then) is not said again.
        let interval = Duration::from_secs(app.config.effective_fetch_interval_secs());
        app.tick(now + interval);
        assert_eq!(fetched(&backend).len(), 2);
        assert_eq!(said(&app), 0);

        // The user's fetch runs all the same.
        app.start_run("fetch", vec![PathBuf::from("/c")]);
        settle(&mut app, |_| fetched(&backend).len() == 3);
        assert_eq!(said(&app), 0);
    }

    #[test]
    fn the_users_fetches_and_pushes_count_toward_the_cap() {
        let mut app = app_with(Arc::default(), None);
        app.config.fetch_cap_per_hour = 2;
        let repo = || vec![PathBuf::from("/r")];
        app.start_run("status", repo());
        app.start_run("fetch", repo());
        assert!(app.toasts.is_empty());
        assert_eq!(app.autofetch_label(Instant::now()), "Autofetch: on");
        app.start_run("push", repo());
        let texts: Vec<_> = app.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["Fetch limit of 2/h reached, paused for 15 min"]);
        assert!(
            app.autofetch_label(Instant::now())
                .starts_with("Autofetch: paused"),
        );
    }

    #[test]
    fn the_app_starts_with_the_output_panel_as_it_was_left() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dirs(dir.path(), dir.path());
        let mut app = app_with(Arc::default(), Some(paths.clone()));
        assert!(!app.config.output_hidden, "shown at the first start");
        app.config.output_hidden = true;
        app.tick(Instant::now());
        let stored = store::load_config(&paths.config_file).unwrap();
        assert!(stored.output_hidden);
        // The next start reads it.
        let mut next = App::<()>::new(
            Ok(stored),
            Some(paths),
            History::default(),
            Arc::new(FakeBackend::default()),
            Arc::new(FakeDesktop::default()),
            Arc::new(|| {}),
        );
        // Dropping it must not take away the scratch folders of other tests.
        next.scratch = dir.path().join("scratch");
        assert!(next.config.output_hidden);
    }

    #[test]
    fn config_error_disables_saving() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dirs(dir.path(), dir.path());
        let mut app = App::<()>::new(
            Err("broken".into()),
            Some(paths.clone()),
            History::default(),
            Arc::new(FakeBackend::default()),
            Arc::new(FakeDesktop::default()),
            Arc::new(|| {}),
        );
        app.scratch = dir.path().join("scratch");
        app.config.concurrency = 9;
        app.tick(Instant::now());
        assert!(!paths.config_file.exists());
    }

    #[test]
    fn options_requested_once_for_builtins_only() {
        let mut app = app_with(Arc::default(), None);
        app.tick(Instant::now());
        settle(&mut app, |a| !a.vocab.subcommands.is_empty());
        app.request_options("pull");
        app.request_options("pull");
        settle(&mut app, |a| a.vocab.options.contains_key("pull"));
        assert_eq!(app.vocab.options["pull"], vec!["--rebase".to_owned()]);
        app.request_options("my-alias");
        assert_eq!(app.vocab.options["my-alias"], Vec::<String>::new());
    }

    #[test]
    fn repo_values_from_marked_only() {
        let mut app = app_with(Arc::default(), None);
        for (name, branches) in [("/a", vec!["main", "x"]), ("/b", vec!["main"])] {
            let mut card = Card::new(name.into());
            card.probe = Some(Ok(snapshot(Counts::default(), Upstream::None, &branches)));
            app.cards.push(card);
        }
        app.marked.insert("/b".into());
        let values = app.repo_values();
        assert_eq!(values.total, 1);
        assert_eq!(values.branches.keys().collect::<Vec<_>>(), vec!["main"]);
    }

    #[test]
    fn a_card_button_in_the_open_view_reads_the_view_again_when_it_ends() {
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        let mut app = app_with(backend.clone(), None);
        app.config.buttons = vec![
            crate::domain::config::ButtonDef::new("log", "log -5 --oneline"),
            crate::domain::config::ButtonDef::new("tidy", "gc --quiet"),
        ];
        // No view is open: nothing runs.
        app.run_button_in_view(1);
        assert!(app.log.is_empty());
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });

        // The repository has no card that could notice a change: the run
        // itself has the view read again.
        let read = *backend.details_read.lock().unwrap();
        app.run_button_in_view(1);
        assert!(!app.log.is_empty(), "the run is in the output panel");
        settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
        let runs = backend.runs.lock().unwrap().clone();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].0, PathBuf::from("/x/a"));
        assert_eq!(runs[0].1.join(" "), "gc --quiet");
        assert!(app.view_runs.is_empty());
        // A button that is not there does nothing.
        app.run_button_in_view(7);
        assert_eq!(app.log.len(), 1);
    }

    #[test]
    fn fetch_pull_and_push_in_the_view_follow_the_state_of_the_branch() {
        use crate::domain::remote::Remote;
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        let mut app = app_with(backend.clone(), None);
        app.cards.push(Card::new(PathBuf::from("/x/a")));
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        // The card is read again after every command: git and the card
        // say the same.
        let state = |app: &mut App, snap: Snapshot| {
            settle(app, |a| !a.is_busy(Path::new("/x/a")));
            app.handle_events();
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        let tracking = |ahead, behind| {
            let mut snap = snapshot(
                Counts::default(),
                Upstream::Tracking { ahead, behind },
                &["main"],
            );
            snap.status.tracking = Some("origin/main".into());
            snap
        };
        let new_branch = |remotes: &[&str]| {
            let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
            snap.remotes = remotes
                .iter()
                .map(|name| Remote {
                    name: (*name).to_owned(),
                    url: String::new(),
                })
                .collect();
            snap
        };
        let ran = || -> Vec<String> {
            let runs = backend.runs.lock().unwrap();
            runs.iter().map(|run| run.1.join(" ")).collect()
        };
        let wait = |app: &mut App, count: usize| {
            settle(app, |_| backend.runs.lock().unwrap().len() >= count);
        };
        let said = |app: &App, text: &str| app.toasts.iter().any(|t| t.text == text);

        // Not read yet: only Fetch runs. Its output is in the panel, and
        // the view reads again.
        app.pull_in_view();
        app.push_in_view();
        assert!(said(&app, "The repository is not read yet"));
        assert!(app.log.is_empty());
        let read = *backend.details_read.lock().unwrap();
        app.fetch_in_view();
        wait(&mut app, 1);
        assert_eq!(ran(), ["fetch --all --prune"]);
        assert_eq!(app.log.len(), 1);
        settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);

        // Behind: Pull fast-forwards, Push has nothing to push.
        state(&mut app, tracking(0, 2));
        app.pull_in_view();
        wait(&mut app, 2);
        assert_eq!(ran()[1], "pull --ff-only");
        app.push_in_view();
        assert!(said(&app, "Nothing to push; the branch is behind"));
        assert!(app.confirm.is_none() && app.run_ask.is_none());

        // Ahead: Push pushes.
        state(&mut app, tracking(1, 0));
        app.push_in_view();
        wait(&mut app, 3);
        assert_eq!(ran()[2], "push");

        // Both moved: Pull asks how, and Cancel runs nothing.
        state(&mut app, tracking(2, 3));
        app.pull_in_view();
        let ask = app.run_ask.clone().expect("asks");
        assert_eq!(ask.title, "The branch and its upstream both moved");
        let labels: Vec<&str> = ask.choices.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(labels, ["Rebase onto upstream", "Merge upstream"]);
        app.cancel_run_ask();
        assert!(app.run_ask.is_none());
        app.pull_in_view();
        app.answer_run_ask(0);
        wait(&mut app, 4);
        assert_eq!(ran()[3], "pull --rebase=merges --autostash");
        assert!(app.run_ask.is_none());
        state(&mut app, tracking(2, 3));
        app.pull_in_view();
        app.answer_run_ask(1);
        wait(&mut app, 5);
        assert_eq!(ran()[4], "pull --no-rebase --no-edit --autostash");

        // Parted: Push is a force push, and asks first.
        state(&mut app, tracking(2, 3));
        app.push_in_view();
        let pending = app.confirm.clone().expect("asks");
        assert_eq!(
            pending.ask,
            Some((
                "Force push".to_owned(),
                "Force push main to origin/main? 3 commits on origin/main are replaced.".to_owned()
            ))
        );
        app.cancel_run();
        assert_eq!(ran().len(), 5);
        app.push_in_view();
        app.confirm_run();
        wait(&mut app, 6);
        assert_eq!(ran()[5], "push --force-with-lease --force-if-includes");

        // No upstream: the branch is published, on origin or the only
        // remote; several without origin are asked for.
        state(&mut app, new_branch(&["fork", "origin"]));
        app.push_in_view();
        wait(&mut app, 7);
        assert_eq!(ran()[6], "push -u origin HEAD");
        state(&mut app, new_branch(&["fork", "mirror"]));
        app.push_in_view();
        let ask = app.run_ask.clone().expect("asks");
        assert_eq!(ask.title, "Publish main to");
        let labels: Vec<&str> = ask.choices.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(labels, ["fork", "mirror"]);
        app.answer_run_ask(1);
        wait(&mut app, 8);
        assert_eq!(ran()[7], "push -u mirror HEAD");
        state(&mut app, new_branch(&[]));
        app.push_in_view();
        assert!(said(&app, "The repository has no remote"));
        app.pull_in_view();
        assert!(said(&app, "The branch has no upstream"));

        // A gone upstream: neither.
        let mut gone = snapshot(Counts::default(), Upstream::Gone, &["main"]);
        gone.status.tracking = Some("origin/main".into());
        state(&mut app, gone);
        app.pull_in_view();
        app.push_in_view();
        assert!(said(&app, "The upstream branch is gone"));

        // A stopped operation: only Fetch.
        let mut stopped = tracking(1, 1);
        stopped.state = RepoState::Rebasing;
        state(&mut app, stopped);
        app.pull_in_view();
        app.push_in_view();
        assert!(said(&app, "Not while an operation is stopped"));
        assert!(app.confirm.is_none() && app.run_ask.is_none());
        assert_eq!(ran().len(), 8);
        app.fetch_in_view();
        wait(&mut app, 9);
        assert_eq!(ran()[8], "fetch --all --prune");

        // Closing the view closes its question.
        state(&mut app, tracking(2, 3));
        app.pull_in_view();
        assert!(app.run_ask.is_some());
        app.close_repo_view();
        assert!(app.run_ask.is_none());
        app.fetch_in_view();
        app.pull_in_view();
        app.push_in_view();
        assert_eq!(ran().len(), 9, "no view, nothing runs");
    }

    #[test]
    fn a_branch_without_upstream_is_published_from_the_board() {
        use crate::domain::remote::Remote;
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.cards.push(Card::new(PathBuf::from("/x/a")));
        app.cards.push(Card::new(PathBuf::from("/x/b")));
        // The card is read again after every command: git and the card
        // say the same.
        let state = |app: &mut App, snap: Snapshot| {
            settle(app, |a| !a.is_busy(Path::new("/x/a")));
            app.handle_events();
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        let new_branch = |remotes: &[&str]| {
            let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
            snap.remotes = remotes
                .iter()
                .map(|name| Remote {
                    name: (*name).to_owned(),
                    url: String::new(),
                })
                .collect();
            snap
        };
        let ran = || -> Vec<(PathBuf, String)> {
            let runs = backend.runs.lock().unwrap();
            runs.iter()
                .map(|run| (run.0.clone(), run.1.join(" ")))
                .collect()
        };
        let wait = |app: &mut App, count: usize| {
            settle(app, |_| backend.runs.lock().unwrap().len() >= count);
        };

        // Not read yet, or no remote: nothing.
        app.publish(Path::new("/x/a"));
        state(&mut app, new_branch(&[]));
        app.publish(Path::new("/x/a"));
        app.publish(Path::new("/x/unknown"));
        assert!(app.log.is_empty() && app.run_ask.is_none());

        // On origin, in that one repository whatever is marked; the run is
        // in the output panel.
        state(&mut app, new_branch(&["fork", "origin"]));
        app.marked.insert(PathBuf::from("/x/b"));
        app.publish(Path::new("/x/a"));
        wait(&mut app, 1);
        assert_eq!(
            ran(),
            [(PathBuf::from("/x/a"), "push -u origin HEAD".to_owned())]
        );
        assert_eq!(app.log.len(), 1);
        assert_eq!(
            app.log.last().map(|run| run.command.as_str()),
            Some("push -u origin HEAD")
        );
        assert!(app.confirm.is_none(), "no question first");

        // Several remotes and no origin: the question, without a view.
        state(&mut app, new_branch(&["fork", "mirror"]));
        app.publish(Path::new("/x/a"));
        let ask = app.run_ask.clone().expect("asks");
        assert_eq!(ask.repo, PathBuf::from("/x/a"));
        assert_eq!(ask.title, "Publish main to");
        let labels: Vec<&str> = ask.choices.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(labels, ["fork", "mirror"]);
        app.cancel_run_ask();
        assert_eq!(ran().len(), 1);
        app.publish(Path::new("/x/a"));
        assert!(app.repo_view.is_none());
        app.answer_run_ask(1);
        wait(&mut app, 2);
        assert_eq!(
            ran()[1],
            (PathBuf::from("/x/a"), "push -u mirror HEAD".to_owned())
        );
        assert!(app.run_ask.is_none());

        // A branch with an upstream, no branch, a stopped operation:
        // nothing.
        let mut tracking = snapshot(
            Counts::default(),
            Upstream::Tracking {
                ahead: 1,
                behind: 0,
            },
            &["main"],
        );
        tracking.remotes = new_branch(&["origin"]).remotes;
        state(&mut app, tracking);
        app.publish(Path::new("/x/a"));
        let mut detached = new_branch(&["origin"]);
        detached.status.head = Head::Detached("abc1234".into());
        state(&mut app, detached);
        app.publish(Path::new("/x/a"));
        let mut stopped = new_branch(&["origin"]);
        stopped.state = RepoState::Merging;
        state(&mut app, stopped);
        app.publish(Path::new("/x/a"));
        assert!(app.run_ask.is_none() && app.confirm.is_none());
        assert_eq!(ran().len(), 2);
    }

    #[test]
    fn publish_and_back_to_main_run_on_the_marked_cards_they_fit() {
        use crate::domain::remote::Remote;
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        let names = ["a", "b", "c", "d", "e", "f", "g"];
        let path = |name: &str| PathBuf::from(format!("/x/{name}"));
        for name in names {
            app.cards.push(Card::new(path(name)));
        }
        let new_branch = |remotes: &[&str]| {
            let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
            snap.remotes = remotes
                .iter()
                .map(|name| Remote {
                    name: (*name).to_owned(),
                    url: String::new(),
                })
                .collect();
            snap
        };
        let gone = |branch: &str| {
            let mut snap = snapshot(Counts::default(), Upstream::Gone, &["main", "topic"]);
            snap.status.head = Head::Branch(branch.into());
            snap.status.tracking = Some(format!("origin/{branch}"));
            snap.remote_heads = vec!["origin/main".to_owned()];
            snap.remotes = new_branch(&["origin"]).remotes;
            snap
        };
        // a and b have a new branch, b with nobody to ask; c and g are on
        // a branch whose upstream is gone; d is on main, whose upstream
        // is gone; e has no remote; f is not read yet. The cards are read
        // again after every command, so they are set before each press.
        let set = |app: &mut App| {
            settle(app, |a| names.iter().all(|name| !a.is_busy(&path(name))));
            app.handle_events();
            let states = [
                Some(new_branch(&["upstream"])),
                Some(new_branch(&["fork", "mirror"])),
                Some(gone("topic")),
                Some(gone("main")),
                Some(new_branch(&[])),
                None,
                Some(gone("topic")),
            ];
            for (card, state) in app.cards.iter_mut().zip(states) {
                card.probe = state.map(Ok);
            }
        };
        let ran = || -> Vec<(PathBuf, String)> {
            let runs = backend.runs.lock().unwrap();
            let mut ran: Vec<_> = runs
                .iter()
                .map(|run| (run.0.clone(), run.1.join(" ")))
                .collect();
            ran.sort();
            ran
        };
        let wait = |app: &mut App, count: usize| {
            settle(app, |_| backend.runs.lock().unwrap().len() >= count);
        };
        let toasts = |app: &App| -> Vec<String> {
            app.toasts.iter().map(|toast| toast.text.clone()).collect()
        };

        // The marks and the filters: new is what can be published, gone
        // what can go back to main.
        set(&mut app);
        assert_eq!(app.filter_count(MarkBy::New), 2);
        assert_eq!(app.filter_count(MarkBy::Gone), 2);
        app.press_mark(MarkBy::New, false);
        assert_eq!(app.marked_repos(), [path("a"), path("b")]);
        app.press_mark(MarkBy::Gone, false);
        assert_eq!(app.marked_repos(), [path("c"), path("g")]);
        app.filter_by(MarkBy::Gone);
        assert_eq!(app.shown_cards().len(), 2);
        assert_eq!(app.marked_repos(), [path("c"), path("g")]);
        app.filter_by(MarkBy::New);
        assert_eq!(app.marked_repos(), [path("a"), path("b")]);
        app.filter_by(MarkBy::All);

        // Nothing marked: nothing, and nothing to say.
        app.press_mark(MarkBy::All, true);
        app.publish_marked();
        app.back_marked();
        assert!(app.log.is_empty() && app.toasts.is_empty());

        // Nothing marked fits: a toast, and no run.
        app.marked.insert(path("c"));
        app.publish_marked();
        assert_eq!(toasts(&app), ["No marked repository has a new branch"]);
        app.marked.clear();
        app.marked.insert(path("a"));
        app.back_marked();
        assert_eq!(
            toasts(&app).last().map(String::as_str),
            Some("No marked repository has a gone upstream")
        );
        assert!(app.log.is_empty());
        assert!(ran().is_empty());

        // Publish: all but g are marked. One run for a, as a click on its
        // `no upstream` starts it, and one that names the skipped.
        for name in ["a", "b", "c", "d", "e", "f"] {
            app.marked.insert(path(name));
        }
        app.publish_marked();
        assert!(
            app.run_ask.is_none() && app.confirm.is_none(),
            "nobody asks"
        );
        assert_eq!(app.log.len(), 2);
        let commands: Vec<&str> = app.log.runs().map(|run| run.command.as_str()).collect();
        assert_eq!(commands, ["push -u upstream HEAD", "# Publish: skipped"]);
        let skipped = app.log.last().unwrap();
        assert_eq!(skipped.outcome(), Some(true), "done at once, no failure");
        assert_eq!(
            skipped.text("# Publish: skipped", None),
            "# Publish: skipped\n\
             \n== /x/b (exit 0) ==\nb: skipped, several remotes and no origin\n\
             \n== /x/c (exit 0) ==\nc: skipped, the branch has an upstream\n\
             \n== /x/d (exit 0) ==\nd: skipped, the branch has an upstream\n\
             \n== /x/e (exit 0) ==\ne: skipped, no remote\n\
             \n== /x/f (exit 0) ==\nf: skipped, no status\n"
        );
        wait(&mut app, 1);
        assert_eq!(ran(), [(path("a"), "push -u upstream HEAD".to_owned())]);

        // Back to main: c and g go, and local changes would be skipped
        // there without a question.
        set(&mut app);
        app.marked.insert(path("g"));
        app.marked.remove(&path("f"));
        app.log.clear();
        app.back_marked();
        assert!(
            app.run_ask.is_none() && app.confirm.is_none(),
            "nobody asks"
        );
        let commands: Vec<&str> = app.log.runs().map(|run| run.command.as_str()).collect();
        let back = "switch main && git pull --ff-only && git branch -d topic";
        assert_eq!(commands, [back, back, "# Back to main: skipped"]);
        assert_eq!(
            app.log
                .last()
                .unwrap()
                .text("# Back to main: skipped", None),
            "# Back to main: skipped\n\
             \n== /x/a (exit 0) ==\na: skipped, the upstream is not gone\n\
             \n== /x/b (exit 0) ==\nb: skipped, the upstream is not gone\n\
             \n== /x/d (exit 0) ==\nd: skipped, on the main branch\n\
             \n== /x/e (exit 0) ==\ne: skipped, the upstream is not gone\n"
        );
        wait(&mut app, 3);
        assert_eq!(
            ran(),
            [
                (path("a"), "push -u upstream HEAD".to_owned()),
                (path("c"), "back origin topic Skip".to_owned()),
                (path("g"), "back origin topic Skip".to_owned()),
            ]
        );
        set(&mut app);
        assert!(app.confirm.is_none(), "and nobody asks afterwards");

        // A marked card the board hides is left alone.
        app.log.clear();
        app.marked.clear();
        app.marked.insert(path("a"));
        app.marked.insert(path("c"));
        app.filter = "c".to_owned();
        app.publish_marked();
        assert!(app.log.is_empty());
        app.filter = "a".to_owned();
        app.publish_marked();
        assert_eq!(app.log.len(), 1, "no run for skipped ones: there are none");
    }

    #[test]
    fn a_branch_whose_upstream_is_gone_goes_back_to_main() {
        use crate::domain::back::stopped_line;
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.cards.push(Card::new(PathBuf::from("/x/a")));
        app.cards.push(Card::new(PathBuf::from("/x/b")));
        let a = Path::new("/x/a");
        // The card is read again after every command: git and the card
        // say the same.
        let state = |app: &mut App, snap: Snapshot| {
            settle(app, |a| !a.is_busy(Path::new("/x/a")));
            app.handle_events();
            *backend.snapshot.lock().unwrap() = Some(snap.clone());
            app.cards[0].probe = Some(Ok(snap));
        };
        let gone = |heads: &[&str]| {
            let mut snap = snapshot(Counts::default(), Upstream::Gone, &["main", "topic"]);
            snap.status.head = Head::Branch("topic".into());
            snap.status.tracking = Some("origin/topic".into());
            snap.remote_heads = heads.iter().map(|head| (*head).to_owned()).collect();
            snap
        };
        let ran = || -> Vec<(PathBuf, String)> {
            let runs = backend.runs.lock().unwrap();
            runs.iter()
                .map(|run| (run.0.clone(), run.1.join(" ")))
                .collect()
        };
        let wait = |app: &mut App, count: usize| {
            settle(app, |_| backend.runs.lock().unwrap().len() >= count);
        };

        // Not read yet, or unknown: nothing.
        assert!(app.back_to_main(a, LocalChanges::Stop).is_none());
        assert!(
            app.back_to_main(Path::new("/x/unknown"), LocalChanges::Stop)
                .is_none()
        );
        assert!(app.log.is_empty());

        // In that one repository whatever is marked, with no question
        // first; the run is in the output panel, named by its commands.
        state(&mut app, gone(&["origin/main"]));
        app.marked.insert(PathBuf::from("/x/b"));
        assert!(app.back_to_main(a, LocalChanges::Stop).is_some());
        assert!(app.confirm.is_none(), "no question first");
        wait(&mut app, 1);
        assert_eq!(
            ran(),
            [(a.to_path_buf(), "back origin topic Stop".to_owned())]
        );
        assert_eq!(app.log.len(), 1);
        assert_eq!(
            app.log.last().map(|run| run.command.as_str()),
            Some("switch main && git pull --ff-only && git branch -d topic")
        );
        settle(&mut app, |a| a.view_runs.is_empty());
        assert!(app.confirm.is_none(), "it went well: nothing is offered");

        // A clone that does not know the main branch: it is asked for on
        // the way.
        state(&mut app, gone(&[]));
        app.back_to_main(a, LocalChanges::Stop);
        wait(&mut app, 2);
        assert_eq!(
            app.log.last().map(|run| run.command.as_str()),
            Some("switch <main> && git pull --ff-only && git branch -d topic")
        );

        // Local changes stopped the switch: the offer of the Graph tab's
        // checkout, and its answer stashes and goes on.
        state(&mut app, gone(&["origin/main"]));
        let ended = |app: &mut App, run: u64, stderr: String| {
            app.handle_event(Event::Section {
                run,
                repo: "/x/a".into(),
                state: SectionState::Done(ProcessOutput {
                    exit_code: Some(1),
                    stdout: String::new(),
                    stderr,
                }),
            });
        };
        let run = app.back_to_main(a, LocalChanges::Stop).unwrap();
        let refusal = format!("error: would be overwritten\n{}\n", stopped_line("main"));
        ended(&mut app, run, refusal.clone());
        let offer = app.confirm.clone().expect("the offer");
        assert_eq!(
            offer.ask,
            Some((
                "Stash and check out".to_owned(),
                "Local changes stop the checkout of main. Stash them, untracked files too, \
                 and check out? The stash stays in the Stash tab."
                    .to_owned()
            ))
        );
        assert_eq!(offer.repos, [a.to_path_buf()]);
        assert_eq!(
            offer.command,
            "stash push --include-untracked && git switch main && git pull --ff-only \
             && git branch -d topic"
        );
        // Cancel runs nothing more.
        wait(&mut app, 3);
        app.cancel_run();
        state(&mut app, gone(&["origin/main"]));
        assert_eq!(ran().len(), 3);
        app.confirm = Some(offer);
        app.confirm_run();
        wait(&mut app, 4);
        assert_eq!(
            ran()[3],
            (a.to_path_buf(), "back origin topic Stash".to_owned())
        );
        assert!(app.confirm.is_none());

        // Any other failure, a pull that cannot fast-forward for one,
        // offers nothing; and nobody is asked where nobody shall be.
        state(&mut app, gone(&["origin/main"]));
        let run = app.back_to_main(a, LocalChanges::Stop).unwrap();
        ended(
            &mut app,
            run,
            "fatal: Not possible to fast-forward, aborting.\n".to_owned(),
        );
        assert!(app.confirm.is_none());
        state(&mut app, gone(&["origin/main"]));
        let run = app.back_to_main(a, LocalChanges::Skip).unwrap();
        ended(&mut app, run, refusal);
        assert!(app.confirm.is_none());
        wait(&mut app, 6);
        assert_eq!(
            ran()[5],
            (a.to_path_buf(), "back origin topic Skip".to_owned())
        );

        // The main branch itself, a branch with an upstream, a stopped
        // operation: nothing.
        state(&mut app, gone(&["origin/topic"]));
        assert!(app.back_to_main(a, LocalChanges::Stop).is_none());
        let mut tracking = gone(&["origin/main"]);
        tracking.status.upstream = Upstream::Tracking {
            ahead: 0,
            behind: 0,
        };
        state(&mut app, tracking);
        assert!(app.back_to_main(a, LocalChanges::Stop).is_none());
        let mut stopped = gone(&["origin/main"]);
        stopped.state = RepoState::Merging;
        state(&mut app, stopped);
        assert!(app.back_to_main(a, LocalChanges::Stop).is_none());
        assert_eq!(ran().len(), 6);
    }

    #[test]
    fn a_pull_git_cannot_fast_forward_asks_how_to_pull() {
        let backend = Arc::new(FakeBackend::default());
        *backend.details.lock().unwrap() = Some(Details::default());
        // The upstream moved since the card was read: it knows of nothing
        // to pull.
        let mut snap = snapshot(
            Counts::default(),
            Upstream::Tracking {
                ahead: 1,
                behind: 0,
            },
            &["main"],
        );
        snap.status.tracking = Some("origin/main".into());
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        let mut app = app_with(backend.clone(), None);
        let mut card = Card::new(PathBuf::from("/x/a"));
        card.probe = Some(Ok(snap));
        app.cards.push(card);
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        let failed = |text: &str| {
            SectionState::Done(ProcessOutput {
                exit_code: Some(128),
                stdout: String::new(),
                stderr: text.to_owned(),
            })
        };

        // Any other failure only shows in the output.
        app.pull_in_view();
        assert!(app.run_ask.is_none());
        let run = *app.view_runs.keys().next().unwrap();
        app.handle_event(Event::Section {
            run,
            repo: "/x/a".into(),
            state: failed("fatal: unable to access 'https://example.org/x.git/'\n"),
        });
        assert!(app.run_ask.is_none());
        assert!(app.view_runs.is_empty());

        app.pull_in_view();
        let run = *app.view_runs.keys().next().unwrap();
        app.handle_event(Event::Section {
            run,
            repo: "/x/a".into(),
            state: failed(
                "hint: Diverging branches can't be fast-forwarded, you need to either:\n\
                 fatal: Not possible to fast-forward, aborting.\n",
            ),
        });
        let ask = app.run_ask.clone().expect("asks how to pull");
        assert_eq!(ask.choices.len(), 2);
        assert_eq!(
            ask.choices[0].1.join(" "),
            "pull --rebase=merges --autostash"
        );
        // The answer runs like one picked at once.
        app.answer_run_ask(1);
        settle(&mut app, |_| {
            let runs = backend.runs.lock().unwrap();
            runs.iter()
                .any(|run| run.1.join(" ") == "pull --no-rebase --no-edit --autostash")
        });
    }

    /// An open repository view on `main` whose lists are `details`, for
    /// the teach mode tests.
    fn teach_app(backend: &Arc<FakeBackend>, details: Details) -> App {
        *backend.details.lock().unwrap() = Some(details);
        let snap = snapshot(Counts::default(), Upstream::None, &["main"]);
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        let mut app = app_with(backend.clone(), None);
        app.cards.push(Card::new(PathBuf::from("/x/a")));
        app.cards[0].probe = Some(Ok(snap));
        app.open_repo_view(Path::new("/x/a"));
        settle(&mut app, |a| {
            a.repo_view.as_ref().unwrap().details.is_some()
        });
        app
    }

    #[test]
    fn teach_mode_shows_what_an_action_runs_once_before_it_runs() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = teach_app(&backend, Details::default());
        let ran = || backend.runs.lock().unwrap().len();
        let wait = |app: &mut App, count: usize| {
            settle(app, |_| backend.runs.lock().unwrap().len() >= count);
        };

        // Off: Fetch runs at once.
        app.fetch_in_view();
        assert!(app.teach.is_none());
        wait(&mut app, 1);

        // On: the teach box first, with each command and what it does.
        app.config.teach = true;
        app.fetch_in_view();
        let ask = app.teach.clone().expect("the teach box");
        assert_eq!(ask.lesson, Lesson::Fetch);
        assert_eq!(ask.repos, [PathBuf::from("/x/a")]);
        let args = ["fetch", "--all", "--prune"].map(str::to_owned);
        assert_eq!(
            ask.commands,
            [(
                "git fetch --all --prune".to_owned(),
                teach::explained(&args).expect("explained")
            )]
        );
        assert_eq!(app.log.len(), 1, "nothing ran yet");

        // Cancel runs nothing, and the box comes again.
        app.cancel_teach();
        assert!(app.teach.is_none());
        assert!(app.config.taught.is_empty());
        app.fetch_in_view();
        assert!(app.teach.is_some());

        // Run runs it, and the action is seen.
        app.teach_run();
        assert!(app.teach.is_none());
        assert!(app.config.taught.contains("fetch"));
        wait(&mut app, 2);
        settle(&mut app, |a| !a.is_busy(Path::new("/x/a")));

        // Seen: it runs at once.
        app.fetch_in_view();
        assert!(app.teach.is_none());
        wait(&mut app, 3);
        settle(&mut app, |a| !a.is_busy(Path::new("/x/a")));

        // Show all again: the box comes once more.
        app.teach_again();
        assert!(app.config.taught.is_empty());
        app.fetch_in_view();
        assert!(app.teach.is_some());
        assert_eq!(ran(), 3);
    }

    #[test]
    fn an_action_that_asks_asks_first_and_the_teach_box_follows() {
        use crate::domain::rewrite::ResetMode;
        let backend = Arc::new(FakeBackend::default());
        let mut app = teach_app(&backend, Details::default());
        app.config.teach = true;
        app.reset_to(ResetMode::Hard, "aaaa1111bbbb");
        assert!(app.confirm.is_some(), "the question first");
        assert!(app.teach.is_none());
        app.confirm_run();
        assert!(app.confirm.is_none());
        let ask = app.teach.clone().expect("then the teach box");
        assert_eq!(ask.lesson, Lesson::ResetHard);
        assert_eq!(ask.commands[0].0, "git reset --hard aaaa1111bbbb");
        assert!(backend.runs.lock().unwrap().is_empty());
        app.teach_run();
        settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
        assert_eq!(
            backend.runs.lock().unwrap()[0].1.join(" "),
            "reset --hard aaaa1111bbbb"
        );
        assert!(app.config.taught.contains("reset-hard"));
    }

    #[test]
    fn a_commit_waits_in_its_dialog_while_the_teach_box_is_open() {
        use crate::domain::details::ChangeKind;
        use crate::domain::staging::FileState;
        let backend = Arc::new(FakeBackend::default());
        let details = Details {
            files: vec![FileChange {
                path: "a.rs".into(),
                kind: ChangeKind::Modified,
            }],
            states: [(
                "a.rs".to_string(),
                FileState {
                    index: 'M',
                    worktree: '.',
                },
            )]
            .into_iter()
            .collect(),
            ..Details::default()
        };
        let mut app = teach_app(&backend, details);
        app.config.teach = true;
        app.start_commit();
        app.commit_dialog.as_mut().expect("the dialog").text = "Fix it".into();
        app.send_commit();
        let ask = app.teach.clone().expect("the teach box");
        assert_eq!(ask.lesson, Lesson::Commit);
        assert!(ask.commands[0].0.starts_with("git commit --file "));
        let dialog = app.commit_dialog.clone().expect("the dialog stays");
        assert_eq!((dialog.text.as_str(), dialog.running), ("Fix it", None));
        app.teach_run();
        assert!(app.commit_dialog.as_ref().unwrap().running.is_some());
        settle(&mut app, |a| a.commit_dialog.is_none());
    }

    #[test]
    fn card_buttons_typed_lines_and_seen_actions_run_without_a_teach_box() {
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        app.config.teach = true;
        app.cards = vec![Card::new("/a".into())];
        app.run_button(2, Path::new("/a"));
        app.start_run("status", vec![PathBuf::from("/a")]);
        assert!(app.teach.is_none());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);

        // A menu entry of the card is a built-in action.
        app.run_entry("switch main", PathBuf::from("/a"));
        assert_eq!(app.teach.as_ref().map(|t| t.lesson), Some(Lesson::Switch));
        app.cancel_teach();
        app.config.taught.insert("switch".into());
        app.run_entry("switch main", PathBuf::from("/a"));
        assert!(app.teach.is_none());
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
    }

    #[test]
    fn one_teach_box_stands_for_an_action_on_all_marked_cards() {
        use crate::domain::remote::Remote;
        let backend = Arc::new(FakeBackend::default());
        let mut app = app_with(backend.clone(), None);
        let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
        snap.remotes = vec![Remote {
            name: "origin".into(),
            url: String::new(),
        }];
        for name in ["/x/a", "/x/b"] {
            let mut card = Card::new(name.into());
            card.probe = Some(Ok(snap.clone()));
            app.cards.push(card);
            app.marked.insert(name.into());
        }
        app.config.teach = true;
        app.publish_marked();
        let ask = app.teach.clone().expect("one teach box");
        assert_eq!(ask.lesson, Lesson::Publish);
        assert_eq!(ask.repos, [PathBuf::from("/x/a"), PathBuf::from("/x/b")]);
        assert_eq!(ask.commands.len(), 1);
        assert!(ask.commands[0].0.ends_with(" -u origin HEAD"));
        app.teach_run();
        settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
    }
}
