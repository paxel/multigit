//! The read-only view of one repository, over the board: its tabs
//! (Files, Branches, Commits, Graph, Stash, Reflog), a list on the left and what is picked in it on
//! the right, and Back and Forward through what was looked at.

mod branches;

use crate::app::{BranchPick, CommitRow, commit_rows};
use crate::domain::branches::BranchAct;
use crate::domain::checkout::{Checkout, checkouts};
use crate::domain::details::{
    ChangeKind, Details, DiffTarget, LineKind, LogEntry, RepoTab, author_hue, file_rows, initials,
    parse_commit, short_age,
};
use crate::domain::graph::{GraphData, GraphRow, LabelKind, RowKind, graph_rows, labels};
use crate::domain::naming::title;
use crate::domain::patch::{changed_lines, hunk_lines};
use crate::domain::rewrite::{ResetMode, RewriteAct, meld_parent};
use crate::domain::staging::{
    FileAct, FileState, LinesAct, Section, SectionLine, Staged, StashAct, files_of, section_diff,
    section_lines, staged,
};
use crate::domain::status::RepoState;
use crate::domain::stopped::{Side, StopAct, stop_acts, stopped_text};
use crate::domain::sync::{Pull, Push};
use crate::domain::tags::{TagAct, tag_entries};
use crate::ui::app::{App, RepoView};
use crate::ui::text_menu::{self, TextOf};
use crate::ui::view::{BoardAction, card_buttons, ok_color};
use egui::{Color32, RichText, Ui};
use std::collections::BTreeSet;

/// What was clicked in the repository view.
enum Act {
    Close,
    Refresh,
    Back,
    Forward,
    Tab(RepoTab),
    /// Fold or unfold the folder with this path.
    Fold(String),
    /// Unfold or fold the diff of this file of the picked commit.
    Unfold(String),
    /// Fold or unfold this folder of the picked commit's files.
    FoldCommit(String),
    /// Flip the file lists between a tree and a flat list.
    Tree,
    /// Commit what is staged.
    Commit,
    /// Amend the newest commit.
    Amend,
    /// "Amend into…": wait for the commit that takes what is staged.
    AmendInto,
    /// Amend what is staged into this picked commit.
    PickAmend(String),
    /// Esc while the commit to amend into is picked.
    CancelPick,
    /// Ask for the message of a stash of the file or folder at this path.
    StartStash(String),
    /// Edit the file at this path in the working tree.
    Edit(String),
    /// Take the file or folder at this path out of this commit.
    TakeOut(String, String),
    /// Pick the line at this place of the diff of the file at this path;
    /// with `true` the lines from where the picking started.
    PickLine(String, usize, bool),
    /// Take the picked lines out of the picked commit.
    TakeOutLines,
    /// Pick the line at this place of this section of the Files tab's
    /// pane; with `true` the lines from where the picking started.
    PickSectionLine(Section, usize, bool),
    /// Stage, unstage or discard these lines of the picked file.
    Lines(LinesAct, BTreeSet<usize>),
    /// Check out a branch or a commit of the graph.
    Checkout(Checkout),
    /// Take this commit to the board, to apply it to other repositories.
    Apply(String),
    /// Reset the branch to this commit.
    Reset(ResetMode, String),
    /// Revert this commit: a new commit that undoes it.
    Revert(String),
    /// Reword or drop this commit, or amend it with what is staged.
    Rewrite(RewriteAct, String),
    /// Meld this commit into its parent, after asking for the message.
    Meld(String),
    /// Apply, pop or drop the stash git names so.
    Stash(StashAct, String),
    /// Stage the file or folder at this path, or unstage it when it is
    /// staged whole.
    Stage(String),
    /// Stage, unstage or discard the file or folder at this path.
    File(FileAct, String),
    /// Continue, skip or abort the operation the repository stopped in.
    Stop(StopAct),
    /// Solve the conflicted file at this path with one side's version.
    Take(Side, String),
    /// Fetch all remotes of the repository.
    Fetch,
    /// Pull the checked-out branch.
    Pull,
    /// Push the checked-out branch.
    Push,
    /// Run the card button with this index in the repository.
    Button(usize),
    /// The end of the commit list came into view.
    More,
    /// Unfold the run of the graph that starts with this commit.
    Run(String),
    /// Draw the old remote branches too.
    Old,
    Select(DiffTarget),
    /// Put this text on the clipboard; the click was there.
    Copy(String, egui::Pos2),
    /// What a branch's menu entry says.
    Branch(BranchAct),
    /// Show the commits of this branch in the Branches tab.
    PickBranch(BranchPick),
    /// Tags (`true`) or branches in a column of the Branches tab.
    ShowTags(crate::app::BranchColumn, bool),
    /// Show the branches of this remote.
    PickRemote(String),
    /// Ask for the name and URL of a new remote.
    AddRemote,
    /// Remove this remote, after asking.
    RemoveRemote(String),
    /// What a tag entry says.
    Tag(TagAct),
    /// Go to this parent of the shown commit.
    GoToParent(String),
    /// The list scrolled to the commit gone to.
    Revealed,
}

impl App {
    /// A question or dialog is open over the view: its keys are its own.
    fn over_view(&self) -> bool {
        self.confirm.is_some()
            || self.teach.is_some()
            || self.meld.is_some()
            || self.run_ask.is_some()
            || self.commit_dialog.is_some()
            || self.stash_prompt.is_some()
            || self.name_prompt.is_some()
            || self.tag_prompt.is_some()
    }

    pub(super) fn repo_view_dialog(&mut self, ui: &Ui) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let mut act = None;
        let screen = ui.ctx().content_rect();
        egui::Modal::new(egui::Id::unique("repo-view")).show(ui.ctx(), |ui| {
            ui.set_width((screen.width() - 80.0).max(400.0));
            ui.set_height((screen.height() - 80.0).max(300.0));
            let detached = self.view_detached();
            let amendable = self.amendable();
            let reset = self.can_reset();
            let state = self.view_state();
            let tag_remote = self.view_tag_remote();
            let tag_remote = tag_remote.as_deref();
            ui.horizontal(|ui| {
                ui.heading(title(&view.repo));
                ui.weak(view.repo.display().to_string());
                if let Some(detached) = &detached {
                    ui.colored_label(ui.visuals().warn_fg_color, detached);
                }
                if let Some(stopped) = stopped_text(state) {
                    ui.colored_label(ui.visuals().warn_fg_color, stopped);
                }
                for stop_act in stop_acts(state) {
                    let hover = match stop_act {
                        StopAct::Continue => "Go on once the conflicts are solved and staged",
                        StopAct::Skip => "Leave this commit out and go on",
                        StopAct::Abort => "Give up: the branch goes back to where it was",
                    };
                    if ui.button(stop_act.label()).on_hover_text(hover).clicked() {
                        act = Some(Act::Stop(*stop_act));
                    }
                }
                let fetch = ui
                    .button("Fetch")
                    .on_hover_text("Fetch all remotes, and forget branches that are gone there");
                if fetch.clicked() {
                    act = Some(Act::Fetch);
                }
                let pull = self.view_pull();
                let why = match pull {
                    Pull::No(why) => Some(why),
                    Pull::FastForward | Pull::Ask => None,
                };
                let hover = if pull == Pull::Ask {
                    "The branch and its upstream both moved: rebase or merge"
                } else {
                    "Fast-forward the branch to its upstream"
                };
                let pull = ui
                    .add_enabled(why.is_none(), egui::Button::new("Pull"))
                    .on_hover_text(hover)
                    .on_disabled_hover_text(why.unwrap_or_default());
                if pull.clicked() {
                    act = Some(Act::Pull);
                }
                let push = self.view_push();
                let (why, hover) = match &push {
                    Push::No(why) => (Some(*why), ""),
                    Push::Plain => (None, "Push the branch to its upstream"),
                    Push::Force { .. } => (
                        None,
                        "The branch parted from its upstream: replace it there, after asking",
                    ),
                    Push::Publish(_) | Push::AskRemote(_) => (
                        None,
                        "Publish the branch: push it and make that its upstream",
                    ),
                };
                let push = ui
                    .add_enabled(why.is_none(), egui::Button::new(push.label()))
                    .on_hover_text(hover)
                    .on_disabled_hover_text(why.unwrap_or_default());
                if push.clicked() {
                    act = Some(Act::Push);
                }
                // The card's buttons, drawn as on the card. Buttons added
                // to this line go before them.
                if let Some(card) = self.cards.iter().find(|card| card.path == view.repo) {
                    let mut clicked = Vec::new();
                    card_buttons(ui, card, &self.config.buttons, &mut clicked);
                    if let Some(BoardAction::Button(index, _)) = clicked.first() {
                        act = Some(Act::Button(*index));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        act = Some(Act::Close);
                    }
                    if ui
                        .button("Refresh")
                        .on_hover_text("Read the repository again now")
                        .clicked()
                    {
                        act = Some(Act::Refresh);
                    }
                });
            });
            ui.horizontal(|ui| navigation(ui, view, &mut act));
            ui.separator();
            match &view.details {
                None => {
                    ui.weak("loading");
                }
                Some(Err(error)) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                Some(Ok(_)) if view.tab == RepoTab::Branches => {
                    self.branches_tab(ui, view, &mut act);
                }
                Some(Ok(details)) => {
                    // Each tab has a width of its own, kept while the app
                    // runs; the graph needs room for lanes, names and titles.
                    let width = match view.tab {
                        RepoTab::Files
                        | RepoTab::Branches
                        | RepoTab::Commits
                        | RepoTab::Stash
                        | RepoTab::Reflog => LIST_WIDTH,
                        RepoTab::Graph => (ui.available_width() * GRAPH_SHARE).max(LIST_WIDTH),
                    };
                    egui::Panel::left(egui::Id::unique(("repo-view-lists", view.tab)))
                        .resizable(true)
                        .default_size(width)
                        .show(ui, |ui| {
                            // A panel is as wide as what it shows. While a
                            // list only says "loading" that is one word,
                            // and the panel would keep that width.
                            ui.take_available_width();
                            match view.tab {
                                RepoTab::Files => file_list(ui, details, view, state, &mut act),
                                // Drawn by itself above.
                                RepoTab::Branches => {}
                                RepoTab::Commits => {
                                    commit_list(
                                        ui, details, view, amendable, reset, tag_remote, &mut act,
                                    );
                                }
                                RepoTab::Graph => {
                                    graph_list(ui, details, view, reset, tag_remote, &mut act);
                                }
                                RepoTab::Stash => stash_list(ui, details, view, &mut act),
                                RepoTab::Reflog => {
                                    reflog_list(ui, details, view, reset, &mut act);
                                }
                            }
                        });
                    // Files and lines are taken out of a commit of the
                    // Commits tab while the branch can be rewritten.
                    let take_out = match &view.selected {
                        Some(DiffTarget::Commit(hash)) => self.can_take_out(hash),
                        _ => false,
                    };
                    let editable = match &view.selected {
                        Some(DiffTarget::File(file)) => self.can_edit(&file.path),
                        _ => false,
                    };
                    // The pane's keys are not for a question or dialog over
                    // the view.
                    let keys = !self.over_view();
                    egui::CentralPanel::default().show(ui, |ui| {
                        diff_pane(ui, view, take_out, editable, keys, &mut act);
                    });
                }
            }
            // Esc in a question or dialog over the view is theirs.
            let over = self.over_view();
            if !over && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                act = Some(if view.amend_picking {
                    Act::CancelPick
                } else {
                    Act::Close
                });
            }
        });
        match act {
            Some(Act::Close) => self.close_repo_view(),
            Some(Act::Refresh) => self.refresh_repo_view_and_chips(),
            Some(Act::Back) => self.repo_view_back(),
            Some(Act::Forward) => self.repo_view_forward(),
            Some(Act::Tab(tab)) => self.switch_repo_tab(tab),
            Some(Act::Fold(path)) => self.toggle_repo_folder(&path),
            Some(Act::Unfold(path)) => self.toggle_commit_file(&path),
            Some(Act::FoldCommit(path)) => self.toggle_commit_folder(&path),
            Some(Act::Tree) => self.toggle_file_tree(),
            Some(Act::Commit) => self.start_commit(),
            Some(Act::Amend) => self.start_amend(),
            Some(Act::AmendInto) => self.start_amend_into(),
            Some(Act::PickAmend(hash)) => self.pick_amend_into(&hash),
            Some(Act::CancelPick) => self.cancel_amend_pick(),
            Some(Act::StartStash(path)) => self.start_stash(&path),
            Some(Act::Edit(path)) => self.edit_file(&path),
            Some(Act::TakeOut(hash, path)) => self.take_out_path(&hash, &path),
            Some(Act::PickLine(path, at, extend)) => self.pick_line(&path, at, extend),
            Some(Act::TakeOutLines) => self.take_out_lines(),
            Some(Act::PickSectionLine(section, at, extend)) => {
                self.pick_section_line(section, at, extend);
            }
            Some(Act::Lines(lines_act, lines)) => self.lines_act(lines_act, &lines),
            Some(Act::Checkout(way)) => self.check_out(way),
            Some(Act::Apply(hash)) => self.start_apply(&hash),
            Some(Act::Reset(mode, hash)) => self.reset_to(mode, &hash),
            Some(Act::Revert(hash)) => self.revert(&hash),
            Some(Act::Rewrite(rewrite, hash)) => self.start_rewrite(rewrite, &hash),
            Some(Act::Meld(hash)) => self.start_meld(&hash),
            Some(Act::Stash(stash_act, name)) => self.stash_act(stash_act, &name),
            Some(Act::Stage(path)) => self.toggle_staged(&path),
            Some(Act::File(file_act, path)) => self.file_act(file_act, &path),
            Some(Act::Stop(stop_act)) => self.stop_act(stop_act),
            Some(Act::Take(side, path)) => self.take_side(side, &path),
            Some(Act::Fetch) => self.fetch_in_view(),
            Some(Act::Pull) => self.pull_in_view(),
            Some(Act::Push) => self.push_in_view(),
            Some(Act::Button(index)) => self.run_button_in_view(index),
            Some(Act::More) => self.load_more_commits(),
            Some(Act::Run(first)) => self.unfold_graph_run(&first),
            Some(Act::Old) => self.show_old_branches(),
            Some(Act::Select(target)) => self.select_in_repo_view(target),
            Some(Act::Copy(text, at)) => self.copy(ui, text, at),
            Some(Act::Branch(branch_act)) => self.branch_act(branch_act),
            Some(Act::PickBranch(pick)) => self.pick_branch(pick),
            Some(Act::ShowTags(column, tags)) => self.show_tags(column, tags),
            Some(Act::PickRemote(remote)) => self.pick_remote(&remote),
            Some(Act::AddRemote) => self.start_add_remote(),
            Some(Act::RemoveRemote(remote)) => self.remove_remote(&remote),
            Some(Act::Tag(tag_act)) => self.tag_act(tag_act),
            Some(Act::GoToParent(hash)) => self.go_to_parent(&hash),
            Some(Act::Revealed) => {
                if let Some(view) = &mut self.repo_view {
                    view.reveal = None;
                }
            }
            None => {}
        }
        self.meld_window(ui);
        self.commit_dialog_window(ui);
        self.stash_prompt_window(ui);
        self.name_prompt_window(ui);
        self.tag_prompt_window(ui);
    }

    /// The question how to pull, or where to publish, when it is open:
    /// its entries and Cancel.
    pub(super) fn run_ask_window(&mut self, ui: &Ui) {
        let Some(ask) = &self.run_ask else {
            return;
        };
        let (mut picked, mut cancel) = (None, false);
        egui::Modal::new(egui::Id::unique("run-ask")).show(ui.ctx(), |ui| {
            ui.set_width(420.0);
            ui.heading(&ask.title);
            for (index, (label, _)) in ask.choices.iter().enumerate() {
                if ui.button(label).clicked() {
                    picked = Some(index);
                }
            }
            ui.separator();
            cancel |= ui.button("Cancel").clicked();
            cancel |= ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
        if let Some(index) = picked {
            self.answer_run_ask(index);
        } else if cancel {
            self.cancel_run_ask();
        }
    }
}

/// How wide the left side of the Files and Commits tabs is when it opens,
/// and which share of the dialog the left side of the Graph tab takes.
const LIST_WIDTH: f32 = 380.0;
const GRAPH_SHARE: f32 = 0.6;

/// Back and Forward, then the three tabs.
fn navigation(ui: &mut Ui, view: &RepoView, act: &mut Option<Act>) {
    let back = ui
        .add_enabled(view.trail.can_back(), egui::Button::new("Back"))
        .on_hover_text("What was looked at before");
    if back.clicked() {
        *act = Some(Act::Back);
    }
    let forward = ui
        .add_enabled(view.trail.can_forward(), egui::Button::new("Forward"))
        .on_hover_text("Where Back was pressed");
    if forward.clicked() {
        *act = Some(Act::Forward);
    }
    ui.separator();
    for tab in RepoTab::ALL {
        if ui
            .add(egui::Button::selectable(view.tab == tab, tab.label()))
            .clicked()
        {
            *act = Some(Act::Tab(tab));
        }
    }
}

/// A list of the view under its heading, scrolling on its own. Each tab's
/// list keeps its own scroll position.
fn list(ui: &mut Ui, heading: &str, tab: RepoTab, rows: impl FnOnce(&mut Ui)) {
    if !heading.is_empty() {
        ui.strong(heading);
    }
    egui::ScrollArea::vertical()
        .id_salt(tab)
        .auto_shrink([false, false])
        .show(ui, rows);
}

/// The switch at the right end of a file list's heading: the files as a
/// tree of folders, or flat. Both lists share it.
fn tree_switch(ui: &mut Ui, view: &RepoView, act: &mut Option<Act>) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        tree_toggle(ui, view, act);
    });
}

/// The Tree button itself.
fn tree_toggle(ui: &mut Ui, view: &RepoView, act: &mut Option<Act>) {
    let hover = if view.tree {
        "Folders: click for a flat list of the files"
    } else {
        "Flat list: click to show the folders"
    };
    let switch = egui::Button::selectable(view.tree, "Tree");
    if ui.add(switch).on_hover_text(hover).clicked() {
        *act = Some(Act::Tree);
    }
}

/// A row of a list; a click picks its target for the right pane.
fn row(
    ui: &mut Ui,
    view: &RepoView,
    target: DiffTarget,
    text: impl Into<egui::WidgetText>,
    hover: &str,
    act: &mut Option<Act>,
) -> egui::Response {
    let picked = view.selected.as_ref() == Some(&target);
    let entry = egui::Button::selectable(picked, text.into()).truncate();
    let response = ui.add(entry).on_hover_text(hover);
    if response.clicked() {
        *act = Some(Act::Select(target));
    }
    response
}

/// The color that says how a file changed.
pub(super) fn change_color(ui: &Ui, kind: ChangeKind) -> Color32 {
    match kind {
        ChangeKind::Added => ok_color(ui),
        ChangeKind::Modified => ui.visuals().warn_fg_color,
        ChangeKind::Deleted | ChangeKind::Conflict => ui.visuals().error_fg_color,
    }
}

/// How far a row of the tree is moved in for each level.
const INDENT: f32 = 14.0;

/// How long a side of the fold triangle is.
const FOLD_SIDE: f32 = 8.0;

/// The three corners of the fold triangle in a square box around `center`:
/// all sides of the same length, pointing right when folded (`▸`) and down
/// when open (`▾`).
pub(super) fn fold_triangle(center: egui::Pos2, open: bool) -> [egui::Pos2; 3] {
    // Height of a triangle whose sides are all FOLD_SIDE long.
    let height = FOLD_SIDE * 3f32.sqrt() / 2.0;
    let (half, third) = (FOLD_SIDE / 2.0, height / 3.0);
    if open {
        [
            egui::pos2(center.x - half, center.y - third),
            egui::pos2(center.x + half, center.y - third),
            egui::pos2(center.x, center.y + 2.0 * third),
        ]
    } else {
        [
            egui::pos2(center.x - third, center.y - half),
            egui::pos2(center.x + 2.0 * third, center.y),
            egui::pos2(center.x - third, center.y + half),
        ]
    }
}

/// The fold triangle of a folder or a file row, in the color its widget
/// state gives it.
fn fold_icon(ui: &Ui, open: bool, response: &egui::Response) {
    let color = ui.style().interact(response).fg_stroke.color;
    let points = fold_triangle(response.rect.center(), open).to_vec();
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
}

/// The Files tab: the changed files as a tree. A folder folds on a click
/// on its arrow or a double click on its name
/// ([mgit-1089](https://github.com/paxel/multigit/issues/174)); a file is picked for the right pane. `doing` is what the repository is
/// in the middle of; it names the sides of a conflicted file.
fn file_list(
    ui: &mut Ui,
    details: &Details,
    view: &RepoView,
    doing: RepoState,
    act: &mut Option<Act>,
) {
    ui.horizontal(|ui| {
        ui.strong(format!("Changed files ({})", details.files.len()));
        // Both at the right end: anything after the right-to-left part
        // would make the list wider than its panel.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let commit = ui
                .button("Commit")
                .on_hover_text("Commit what is staged (lazygit: c)");
            if commit.clicked() {
                *act = Some(Act::Commit);
            }
            let amend = ui
                .button("Amend into\u{2026}")
                .on_hover_text("Put what is staged into a commit you pick in the Commits tab");
            if amend.clicked() {
                *act = Some(Act::AmendInto);
            }
            tree_toggle(ui, view, act);
        });
    });
    list(ui, "", RepoTab::Files, |ui| {
        if details.files.is_empty() {
            ui.weak("none: the working tree is clean");
        }
        for entry in file_rows(&details.files, &view.closed, view.tree) {
            ui.horizontal(|ui| {
                ui.add_space(entry.depth as f32 * INDENT);
                let paths: Vec<&str> = files_of(&details.files, &entry.path)
                    .iter()
                    .map(|f| f.path.as_str())
                    .collect();
                stage_box(ui, staged(&details.states, &paths), &entry.path, act);
                let Some(file) = entry.file else {
                    let size = egui::vec2(INDENT, ui.spacing().interact_size.y);
                    let (_, icon) = ui.allocate_exact_size(size, egui::Sense::click());
                    fold_icon(ui, entry.open, &icon);
                    let name = egui::Button::new(format!("{}/", entry.name)).frame(false);
                    let hover = if entry.open {
                        "Double click to fold"
                    } else {
                        "Double click to unfold"
                    };
                    let name = ui.add(name).on_hover_text(hover);
                    // The name folds on a double click, the arrow on a click.
                    if name.double_clicked() || icon.clicked() {
                        *act = Some(Act::Fold(entry.path.clone()));
                    }
                    file_menu(&name, &view.repo, &entry.path, None, act);
                    return;
                };
                let state = details.states.get(&file.path).copied();
                let state = state.unwrap_or(FileState::guessed(file.kind));
                let letters = state_text(ui, state, &entry.name);
                let hover = format!("{}: {}", file.kind.label(), file.path);
                let path = file.path.clone();
                let sides = (file.kind == ChangeKind::Conflict).then_some(doing);
                let target = DiffTarget::File(file);
                let shown = row(ui, view, target, letters, &hover, act);
                file_menu(&shown, &view.repo, &path, sides, act);
            });
        }
    });
}

/// The checkbox in front of a file or folder: checked when all of it is
/// staged, half filled when a part is. A click stages it, or unstages it
/// when it is staged whole.
fn stage_box(ui: &mut Ui, staged: Staged, path: &str, act: &mut Option<Act>) {
    let mut checked = staged == Staged::All;
    let hover = match staged {
        Staged::All => "Staged: click to unstage",
        Staged::Partly => "Partly staged: click to stage all of it",
        Staged::Nothing => "Not staged: click to stage",
    };
    let check = egui::Checkbox::without_text(&mut checked).indeterminate(staged == Staged::Partly);
    if ui.add(check).on_hover_text(hover).clicked() {
        *act = Some(Act::Stage(path.to_owned()));
    }
}

/// A file's two status letters and its name, colored as lazygit colors
/// them: the staged letter green, the unstaged one red, and the name green
/// when all of it is staged, red when anything is not.
fn state_text(ui: &Ui, state: FileState, name: &str) -> egui::text::LayoutJob {
    let (green, red) = (ok_color(ui), ui.visuals().error_fg_color);
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let body = egui::TextStyle::Body.resolve(ui.style());
    let part = |font: &egui::FontId, color| egui::TextFormat {
        font_id: font.clone(),
        color,
        ..Default::default()
    };
    let mut text = egui::text::LayoutJob::default();
    let letters: Vec<char> = state.letters().chars().collect();
    let index = letters.first().copied().unwrap_or(' ');
    let worktree = letters.get(1).copied().unwrap_or(' ');
    let index_color = if state.untracked() { red } else { green };
    text.append(&index.to_string(), 0.0, part(&mono, index_color));
    text.append(&worktree.to_string(), 0.0, part(&mono, red));
    let name_color = if state.unstaged() { red } else { green };
    text.append(&format!(" {name}"), 0.0, part(&body, name_color));
    text
}

/// The right-click menu of a file or folder in the Files tab. A file in
/// conflict has `sides`: what the repository is in the middle of, which
/// names the two versions it can be solved with.
fn file_menu(
    response: &egui::Response,
    repo: &std::path::Path,
    path: &str,
    sides: Option<RepoState>,
    act: &mut Option<Act>,
) {
    response.context_menu(|ui| {
        if !path.ends_with('/') {
            edit_entry(ui, repo, path, act);
        }
        if let Some(state) = sides {
            for side in [Side::Ours, Side::Theirs] {
                if ui.button(side.label(state)).clicked() {
                    *act = Some(Act::Take(side, path.to_owned()));
                }
            }
        }
        for file_act in [
            FileAct::Stage,
            FileAct::Unstage,
            FileAct::DiscardAll,
            FileAct::DiscardUnstaged,
        ] {
            if ui.button(file_act.label()).clicked() {
                *act = Some(Act::File(file_act, path.to_owned()));
            }
        }
        if ui.button("Stash\u{2026}").clicked() {
            *act = Some(Act::StartStash(path.to_owned()));
        }
    });
}

/// "Edit": today's copy of the file in the working tree; greyed out when
/// it is not there.
fn edit_entry(ui: &mut Ui, repo: &std::path::Path, path: &str, act: &mut Option<Act>) {
    let there = repo.join(path).is_file();
    let edit = ui
        .add_enabled(there, egui::Button::new("Edit"))
        .on_disabled_hover_text("Not in the working tree");
    if edit.clicked() {
        *act = Some(Act::Edit(path.to_owned()));
    }
}

/// The Reflog tab: where HEAD has been, newest first. A click picks the
/// commit of a step for the right pane. With `reset` its menu offers to
/// reset the branch to it.
fn reflog_list(
    ui: &mut Ui,
    details: &Details,
    view: &RepoView,
    reset: bool,
    act: &mut Option<Act>,
) {
    list(ui, "Where HEAD has been", RepoTab::Reflog, |ui| {
        if details.reflog.is_empty() {
            ui.weak("no steps yet");
        }
        let mono = egui::TextStyle::Monospace.resolve(ui.style());
        let body = egui::TextStyle::Body.resolve(ui.style());
        for step in &details.reflog {
            let mut text = egui::text::LayoutJob::default();
            let weak = ui.visuals().weak_text_color();
            text.append(
                &format!("{} ", step.short),
                0.0,
                egui::TextFormat::simple(mono.clone(), weak),
            );
            text.append(
                &format!("{} ", step.action),
                0.0,
                egui::TextFormat::simple(body.clone(), ui.visuals().warn_fg_color),
            );
            text.append(
                &step.message,
                0.0,
                egui::TextFormat::simple(body.clone(), ui.visuals().text_color()),
            );
            let hover = format!("{}: {}: {}", step.name, step.action, step.message);
            let target = DiffTarget::Commit(step.hash.clone());
            let shown = row(ui, view, target, text, &hover, act);
            shown.context_menu(|ui| {
                apply_entry(ui, &step.hash, act);
                if reset {
                    reset_entries(ui, &step.hash, act);
                }
            });
        }
    });
}

/// The Stash tab: the stashes, newest first. A click picks one for the
/// right pane; its right-click menu applies, pops or drops it.
fn stash_list(ui: &mut Ui, details: &Details, view: &RepoView, act: &mut Option<Act>) {
    list(ui, "Stashes", RepoTab::Stash, |ui| {
        if details.stashes.is_empty() {
            ui.weak("no stashes");
        }
        for stash in &details.stashes {
            let mut text = egui::text::LayoutJob::default();
            let mono = egui::TextStyle::Monospace.resolve(ui.style());
            let body = egui::TextStyle::Body.resolve(ui.style());
            text.append(
                &format!("{} ", stash.name),
                0.0,
                egui::TextFormat::simple(mono, ui.visuals().weak_text_color()),
            );
            text.append(
                &stash.subject,
                0.0,
                egui::TextFormat::simple(body, ui.visuals().text_color()),
            );
            let target = DiffTarget::Commit(stash.hash.clone());
            let shown = row(ui, view, target, text, &stash.subject, act);
            shown.context_menu(|ui| {
                for stash_act in [StashAct::Apply, StashAct::Pop, StashAct::Drop] {
                    if ui.button(stash_act.label()).clicked() {
                        *act = Some(Act::Stash(stash_act, stash.name.clone()));
                    }
                }
            });
        }
    });
}

/// The color of an author: the same for the same name everywhere.
fn author_color(ui: &Ui, author: &str) -> Color32 {
    let value = if ui.visuals().dark_mode { 0.95 } else { 0.6 };
    egui::ecolor::Hsva::new(author_hue(author), 0.6, value, 1.0).into()
}

/// Seconds since 1970, for the ages in the commit list.
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// What the menu of a commit row offers, in its hover.
const COMMIT_MENU_HINT: &str = "Right-click: reword, drop, amend, meld, reset, revert, tags";

/// A row of the commit list: the author's initials in the author's color,
/// the short hash and the title, and the age at the right edge; its menu
/// is the commit menu, with `amend` and `reset` as there.
fn commit_row(
    ui: &mut Ui,
    view: &RepoView,
    commit: &LogEntry,
    now: i64,
    (amend, reset): (bool, bool),
    tag_remote: Option<&str>,
    act: &mut Option<Act>,
) {
    // A row of its own height: a centered layout left to itself takes all
    // the height there is.
    let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.weak(short_age(now, commit.time))
            .on_hover_text(&commit.date);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let mono = egui::TextStyle::Monospace.resolve(ui.style());
            let body = egui::TextStyle::Body.resolve(ui.style());
            let part = |font: &egui::FontId, color| egui::TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            };
            let mut text = egui::text::LayoutJob::default();
            let author = part(&mono, author_color(ui, &commit.author));
            text.append(&format!("{:<2} ", initials(&commit.author)), 0.0, author);
            let hash = part(&mono, ui.visuals().weak_text_color());
            text.append(&format!("{} ", commit.short), 0.0, hash);
            for tag in &commit.tags {
                let mut name = part(&mono, ui.visuals().warn_fg_color);
                name.background = ui.visuals().faint_bg_color;
                text.append(&format!(" {tag} "), 0.0, name);
                text.append(" ", 0.0, part(&mono, Color32::TRANSPARENT));
            }
            let title = part(&body, ui.visuals().text_color());
            text.append(&commit.subject, 0.0, title);
            let mut hover = format!("{}, {}\n{}", commit.author, commit.date, commit.subject);
            // The rewrites are found in the menu only when the hover names it.
            if reset {
                hover.push('\n');
                hover.push_str(COMMIT_MENU_HINT);
            }
            // Picking the commit to amend into: a click picks it, a merge
            // cannot be picked, and no menu opens.
            if view.amend_picking {
                let entry = egui::Button::selectable(false, text).truncate();
                let shown = ui
                    .add_enabled(!commit.merge, entry)
                    .on_hover_text("Amend what is staged into this commit")
                    .on_disabled_hover_text("A merge cannot be amended into");
                if shown.clicked() {
                    *act = Some(Act::PickAmend(commit.hash.clone()));
                }
                return;
            }
            let target = DiffTarget::Commit(commit.hash.clone());
            let shown = row(ui, view, target, text, &hover, act);
            if view.reveal.as_deref() == Some(commit.hash.as_str()) {
                shown.scroll_to_me(Some(egui::Align::Center));
                act.get_or_insert(Act::Revealed);
            }
            let offer = MenuCommit {
                hash: &commit.hash,
                tags: &commit.tags,
                amend,
                listed: Some(commit),
            };
            shown.context_menu(|ui| commit_menu(ui, view, &offer, reset, tag_remote, act));
        });
    });
}

/// A commit as its menu sees it: its hash and tags, whether it is the
/// newest that can be amended, and its entry in the Commits tab's list,
/// where the rewrites look it up.
struct MenuCommit<'a> {
    hash: &'a str,
    tags: &'a [String],
    amend: bool,
    listed: Option<&'a LogEntry>,
}

/// The menu of a commit of the Commits tab, and of the Branches tab's
/// middle column ([mgit-1093](https://github.com/paxel/multigit/issues/178)):
/// with `amend` it offers to amend it, with `reset` to reset the branch to
/// it and, when the Commits tab lists it and it is no merge, to revert,
/// reword and drop it (the first commit of the repository is not
/// dropped), to meld it into its parent (when that is listed and no
/// merge) and, when something is staged, to amend it with that.
fn commit_menu(
    ui: &mut Ui,
    view: &RepoView,
    commit: &MenuCommit,
    reset: bool,
    tag_remote: Option<&str>,
    act: &mut Option<Act>,
) {
    let hash = commit.hash;
    apply_entry(ui, hash, act);
    if commit.amend {
        let entry = ui
            .button("Amend\u{2026}")
            .on_hover_text("Add what is staged to it, change its message, or both");
        if entry.clicked() {
            *act = Some(Act::Amend);
        }
    }
    if reset && let Some(listed) = commit.listed.filter(|c| !c.merge) {
        let entry = ui
            .button("Revert")
            .on_hover_text("A new commit that undoes this one");
        if entry.clicked() {
            *act = Some(Act::Revert(hash.to_owned()));
        }
        let entry = ui
            .button("Reword\u{2026}")
            .on_hover_text("Change its message; the commits after it are rebased");
        if entry.clicked() {
            *act = Some(Act::Rewrite(RewriteAct::Reword, hash.to_owned()));
        }
        if !listed.root {
            let entry = ui
                .button("Drop\u{2026}")
                .on_hover_text("Remove it from the branch; the commits after it are rebased");
            if entry.clicked() {
                *act = Some(Act::Rewrite(RewriteAct::Drop, hash.to_owned()));
            }
        }
        // Looked up here, where the menu is open, not for every row.
        let meld = matches!(&view.details, Some(Ok(details))
            if meld_parent(&details.commits, hash).is_some());
        if meld {
            let entry = ui
                .button("Fixup into parent\u{2026}")
                .on_hover_text("Put its changes into the commit below it, and choose the message");
            if entry.clicked() {
                *act = Some(Act::Meld(hash.to_owned()));
            }
        }
        let staged = matches!(&view.details, Some(Ok(details))
            if details.states.values().any(|s| s.staged()));
        if staged {
            let entry = ui.button("Amend with staged").on_hover_text(
                "Put what is staged into it; its message stays, \
                 and the commits after it are rebased",
            );
            if entry.clicked() {
                *act = Some(Act::Rewrite(RewriteAct::AmendStaged, hash.to_owned()));
            }
        }
    }
    if reset {
        reset_entries(ui, hash, act);
    }
    tag_menu(ui, hash, commit.tags, tag_remote, act);
}

/// The tag entries of a commit's menu: a new tag, and for each of its
/// tags pushing and deleting it.
fn tag_menu(ui: &mut Ui, hash: &str, tags: &[String], remote: Option<&str>, act: &mut Option<Act>) {
    ui.separator();
    for entry in tag_entries(hash, tags, remote) {
        if ui.button(&entry.label).clicked() {
            *act = Some(Act::Tag(entry.act));
        }
    }
}

/// "Apply to repositories…": the commit goes to the board, where the
/// repositories it goes to are marked.
fn apply_entry(ui: &mut Ui, hash: &str, act: &mut Option<Act>) {
    let entry = ui
        .button("Apply to repositories\u{2026}")
        .on_hover_text("Mark them on the board, then Apply");
    if entry.clicked() {
        *act = Some(Act::Apply(hash.to_owned()));
    }
}

/// "Reset to here": the three ways to move the branch to this commit,
/// under their heading.
fn reset_entries(ui: &mut Ui, hash: &str, act: &mut Option<Act>) {
    ui.separator();
    ui.weak("Reset to here");
    for mode in ResetMode::ALL {
        if ui.button(mode.label()).clicked() {
            *act = Some(Act::Reset(mode, hash.to_owned()));
        }
    }
}

/// The Commits tab: the history of the checked-out branch. The next page
/// is read when the end of the list comes into view. `amendable` is the
/// commit that can be amended, when there is one; with `reset` the branch
/// can be reset to any of them.
fn commit_list(
    ui: &mut Ui,
    details: &Details,
    view: &RepoView,
    amendable: Option<&str>,
    reset: bool,
    tag_remote: Option<&str>,
    act: &mut Option<Act>,
) {
    if view.amend_picking {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Pick the commit to amend into \u{2014} Esc cancels",
        );
    }
    list(ui, "Commits", RepoTab::Commits, |ui| {
        if details.commits.is_empty() {
            ui.weak("no commits yet");
            return;
        }
        let now = now();
        for commit in &details.commits {
            let amend = amendable == Some(commit.hash.as_str());
            commit_row(ui, view, commit, now, (amend, reset), tag_remote, act);
        }
        if view.more_commits {
            let end = ui.weak("more commits are read\u{2026}");
            if act.is_none() && ui.is_rect_visible(end.rect) {
                *act = Some(Act::More);
            }
        }
    });
}

/// How wide a lane of the graph is.
const LANE: f32 = 14.0;

/// The color of a lane: neighbours far apart on the color wheel.
fn lane_color(ui: &Ui, lane: usize) -> Color32 {
    let value = if ui.visuals().dark_mode { 0.95 } else { 0.65 };
    let hue = (lane as f32 * 0.381_966).fract();
    egui::ecolor::Hsva::new(hue, 0.65, value, 1.0).into()
}

/// The lines and the dot of one row of the graph, in the `gutter`.
fn graph_lines(ui: &Ui, gutter: egui::Rect, entry: &GraphRow) {
    let painter = ui.painter_at(gutter);
    let x = |lane: usize| gutter.left() + LANE * (lane as f32 + 0.5);
    let (top, middle, bottom) = (gutter.top(), gutter.center().y, gutter.bottom());
    let line = |lane: usize| egui::Stroke::new(1.5, lane_color(ui, lane));
    for lane in &entry.through {
        let (from, to) = (egui::pos2(x(*lane), top), egui::pos2(x(*lane), bottom));
        painter.line_segment([from, to], line(*lane));
    }
    let dot = egui::pos2(x(entry.lane), middle);
    if entry.up {
        painter.line_segment([egui::pos2(dot.x, top), dot], line(entry.lane));
    }
    if entry.down {
        painter.line_segment([dot, egui::pos2(dot.x, bottom)], line(entry.lane));
    }
    for lane in &entry.into {
        painter.line_segment([egui::pos2(x(*lane), top), dot], line(*lane));
    }
    for lane in &entry.out {
        painter.line_segment([dot, egui::pos2(x(*lane), bottom)], line(*lane));
    }
    let color = lane_color(ui, entry.lane);
    match &entry.kind {
        // A merge is a ring, any other commit a dot.
        RowKind::Commit { merge: true, .. } => {
            painter.circle_filled(dot, 4.5, ui.visuals().panel_fill);
            painter.circle_stroke(dot, 4.5, egui::Stroke::new(1.5, color));
        }
        RowKind::Commit { .. } => {
            painter.circle_filled(dot, 4.0, color);
        }
        // A folded run: three small dots on its line.
        RowKind::Fold { .. } => {
            for offset in [-5.0, 0.0, 5.0] {
                painter.circle_filled(egui::pos2(dot.x, dot.y + offset), 1.5, color);
            }
        }
    }
}

/// The Graph tab: all branches as a condensed graph. A click on a commit
/// picks it for the right pane; a click on a folded run unfolds it. With
/// `reset` the menu of a commit offers to reset the branch to it.
fn graph_list(
    ui: &mut Ui,
    details: &Details,
    view: &RepoView,
    reset: bool,
    tag_remote: Option<&str>,
    act: &mut Option<Act>,
) {
    let graph = match &view.graph {
        None => {
            ui.weak("loading");
            return;
        }
        Some(Err(error)) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
            return;
        }
        Some(Ok(graph)) => graph,
    };
    let head = details.branches.iter().find(|b| b.current);
    let names = labels(&graph.refs, head.map(|b| b.name.as_str()));
    let rows = graph_rows(&graph.commits, &names, &view.graph_open);
    let ways = |hash: &str| checkouts(&graph.refs, hash, head.map(|b| b.name.as_str()));
    let lanes = rows.iter().map(GraphRow::width).max().unwrap_or(1);
    ui.strong("All branches");
    graph_notes(ui, graph, view, act);
    if rows.is_empty() {
        ui.weak("no commits yet");
        return;
    }
    // A row is as high as one of the Commits tab with the space below it,
    // and nothing lies between two rows: the lines of one meet the next's.
    let pitch = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let offset = reveal_offset(ui, view, &rows, pitch, act);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = egui::ScrollArea::both()
            .id_salt(RepoTab::Graph)
            .auto_shrink([false, false]);
        if let Some(offset) = offset {
            area = area.vertical_scroll_offset(offset);
        }
        area.show_rows(ui, pitch, rows.len(), |ui, shown| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for entry in rows.get(shown).unwrap_or_default() {
                ui.horizontal(|ui| {
                    ui.set_height(pitch);
                    let size = egui::vec2(lanes as f32 * LANE, pitch);
                    let (gutter, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    graph_lines(ui, gutter, entry);
                    graph_row_text(ui, view, entry, &ways, (reset, tag_remote), act);
                });
            }
        });
    });
}

/// Where a list of graph rows `pitch` high scrolls to, once, to put the
/// commit gone to in its middle
/// ([mgit-1095](https://github.com/paxel/multigit/issues/180)).
fn reveal_offset(
    ui: &Ui,
    view: &RepoView,
    rows: &[GraphRow],
    pitch: f32,
    act: &mut Option<Act>,
) -> Option<f32> {
    let hash = view.reveal.as_deref()?;
    let index = rows.iter().position(
        |row| matches!(&row.kind, RowKind::Commit { hash: there, .. } if there == hash),
    )?;
    act.get_or_insert(Act::Revealed);
    Some((index as f32 * pitch - ui.available_height() / 2.0).max(0.0))
}

/// The lines above the graph: old remote branches left out, and a history
/// too long to be read whole.
fn graph_notes(ui: &mut Ui, graph: &GraphData, view: &RepoView, act: &mut Option<Act>) {
    if graph.hidden > 0 && !view.with_old {
        let text = if graph.hidden == 1 {
            "1 old remote branch hidden".to_owned()
        } else {
            format!("{} old remote branches hidden", graph.hidden)
        };
        let hover =
            "Remote branches nobody has locally, without a commit for 90 days. Click to show them.";
        if ui.link(text).on_hover_text(hover).clicked() {
            *act = Some(Act::Old);
        }
    }
    if graph.cut {
        ui.weak("older history is not shown");
    }
}

/// What stands beside the lines of a row: the names on the commit and its
/// title, or how many commits a folded run holds.
fn graph_row_text(
    ui: &mut Ui,
    view: &RepoView,
    entry: &GraphRow,
    ways: &dyn Fn(&str) -> Vec<Checkout>,
    (reset, tag_remote): (bool, Option<&str>),
    act: &mut Option<Act>,
) {
    match &entry.kind {
        RowKind::Fold { count, first } => {
            let text = RichText::new(format!("{count} commits")).weak();
            let run = egui::Button::new(text).frame(false);
            if ui.add(run).on_hover_text("Show these commits").clicked() {
                *act = Some(Act::Run(first.clone()));
            }
        }
        RowKind::Commit {
            hash,
            author,
            subject,
            labels,
            ..
        } => {
            for label in labels {
                let fill = match label.kind {
                    LabelKind::Local | LabelKind::Both => lane_color(ui, entry.lane),
                    LabelKind::Remote => ui.visuals().weak_text_color(),
                    LabelKind::Tag => ui.visuals().warn_fg_color,
                };
                let mut text = RichText::new(format!(" {} ", label.text))
                    .monospace()
                    .background_color(fill.gamma_multiply(0.3))
                    .color(ui.visuals().strong_text_color());
                if label.head {
                    text = text.strong().underline();
                }
                let hover = match (label.kind, label.head) {
                    (_, true) => "The checked-out branch",
                    (LabelKind::Local, _) => "A local branch",
                    (LabelKind::Remote, _) => "A remote branch",
                    (LabelKind::Both, _) => {
                        "A local branch and its remote branch, on the same commit"
                    }
                    (LabelKind::Tag, _) => "A tag",
                };
                ui.label(text).on_hover_text(hover);
            }
            let target = DiffTarget::Commit(hash.clone());
            let hover = format!("{author}\n{subject}");
            let shown = row(ui, view, target, RichText::new(subject), &hover, act);
            shown.context_menu(|ui| {
                for way in ways(hash) {
                    if ui.button(&way.label).clicked() {
                        *act = Some(Act::Checkout(way));
                    }
                }
                ui.separator();
                apply_entry(ui, hash, act);
                if reset {
                    reset_entries(ui, hash, act);
                }
                let tags: Vec<String> = labels
                    .iter()
                    .filter(|l| l.kind == LabelKind::Tag)
                    .map(|l| l.text.clone())
                    .collect();
                tag_menu(ui, hash, &tags, tag_remote, act);
            });
        }
    }
}

/// What is picked, on the right: a commit, or a file with the content of
/// an added one, what is gone of a deleted one, and the diff of any other.
fn diff_pane(
    ui: &mut Ui,
    view: &RepoView,
    take_out: bool,
    editable: bool,
    keys: bool,
    act: &mut Option<Act>,
) {
    let (target, diff) = match (&view.selected, &view.diff) {
        (None, _) => {
            ui.weak(match view.tab {
                RepoTab::Files => "Pick a file to see its changes.",
                RepoTab::Branches | RepoTab::Commits | RepoTab::Graph => "Pick a commit to see it.",
                RepoTab::Stash => "Pick a stash to see it.",
                RepoTab::Reflog => "Pick a step to see its commit.",
            });
            return;
        }
        (Some(_), None) => {
            ui.weak("loading");
            return;
        }
        (Some(_), Some(Err(error))) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
            return;
        }
        (Some(target), Some(Ok(diff))) => (target, diff),
    };
    let file = match target {
        DiffTarget::File(file) => file,
        DiffTarget::Commit(_) => return commit_pane(ui, view, diff, take_out, act),
        // Shown inside its commit, never picked.
        DiffTarget::CommitFile { .. } => return,
    };
    ui.horizontal(|ui| {
        let color = change_color(ui, file.kind);
        ui.label(RichText::new(file.kind.label()).color(color));
        ui.label(RichText::new(&file.path).monospace().strong());
    });
    ui.separator();
    files_pane(ui, view, &file.path, diff, editable, keys, act);
}

/// The picked file's pane in the Files tab: "Unstaged" over "Staged", each
/// git's diff ([mgit-1091](https://github.com/paxel/multigit/issues/176)).
/// A click picks a changed line, Shift+click the lines up to it; Space
/// stages or unstages the picked lines and `d` discards them; a right
/// click on a line offers what can be done to the picked lines and to its
/// hunk, Copy and Edit.
fn files_pane(
    ui: &mut Ui,
    view: &RepoView,
    path: &str,
    diff: &str,
    editable: bool,
    keys: bool,
    act: &mut Option<Act>,
) {
    let rows = section_lines(diff);
    if rows.is_empty() {
        ui.weak("no difference");
        return;
    }
    let picked = view
        .picked_lines
        .as_ref()
        .filter(|p| p.path == path)
        .and_then(|p| Some((p.section?, &p.lines)));
    let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
    let (added, removed) = (ok_color(ui), ui.visuals().error_fg_color);
    let shown = egui::ScrollArea::both()
        .id_salt("repo-view-sections")
        .auto_shrink([false, false])
        .show_rows(ui, row_height, rows.len(), |ui, range| {
            // Rows keep their width: a long line must not wrap.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for row in rows.get(range).unwrap_or_default() {
                let Some(at) = row.at else {
                    ui.label(RichText::new(row.text).monospace().strong().underline());
                    continue;
                };
                let mut text = RichText::new(row.text).monospace();
                text = match row.kind {
                    LineKind::Added => text.color(added),
                    LineKind::Removed => text.color(removed),
                    LineKind::Header => text.strong(),
                    LineKind::Plain => text,
                };
                if picked
                    .is_some_and(|(section, lines)| section == row.section && lines.contains(&at))
                {
                    text = text.background_color(ui.visuals().selection.bg_fill);
                }
                let line = ui
                    .add(egui::Label::new(text).sense(egui::Sense::click()))
                    .on_hover_text(
                        "A click picks a changed line, Shift+click the lines up to it; \
                         Space stages or unstages them, d discards them; \
                         a right click offers more",
                    );
                if line.clicked() {
                    let extend = ui.input(|i| i.modifiers.shift);
                    *act = Some(Act::PickSectionLine(row.section, at, extend));
                }
                line.context_menu(|ui| {
                    lines_menu(ui, view, diff, row, at, editable, act);
                });
            }
        });
    // A drag copies and `y` copies; the right click is the lines' menu.
    text_menu::area(ui, shown.inner_rect, TextOf::Pane);
    // Space and `d` act on the picked lines, while no text field, question
    // or dialog has the keys.
    let Some((section, lines)) = picked else {
        return;
    };
    if !keys || ui.ctx().text_edit_focused() {
        return;
    }
    let (space, d) = ui.input(|i| {
        let plain = i.modifiers.is_none();
        (
            plain && i.key_pressed(egui::Key::Space),
            plain && i.key_pressed(egui::Key::D),
        )
    });
    if space {
        *act = Some(Act::Lines(LinesAct::toggle(section), lines.clone()));
    } else if d && section == Section::Unstaged {
        *act = Some(Act::Lines(LinesAct::Discard, lines.clone()));
    }
}

/// The right-click menu of the line at `at` of `row`'s section: what can
/// be done to the picked lines of that section and to the line's hunk,
/// Copy (the picked lines, else the whole pane) and Edit.
fn lines_menu(
    ui: &mut Ui,
    view: &RepoView,
    diff: &str,
    row: &SectionLine,
    at: usize,
    editable: bool,
    act: &mut Option<Act>,
) {
    let section_text = section_diff(diff, row.section);
    let changed = changed_lines(section_text);
    let picked: BTreeSet<usize> = view
        .picked_lines
        .as_ref()
        .filter(|p| p.section == Some(row.section))
        .map(|p| {
            p.lines
                .iter()
                .copied()
                .filter(|l| changed.contains(l))
                .collect()
        })
        .unwrap_or_default();
    let hunk: BTreeSet<usize> = hunk_lines(section_text, at).into_iter().collect();
    let acts: &[LinesAct] = match row.section {
        Section::Unstaged => &[LinesAct::Stage, LinesAct::Discard],
        Section::Staged => &[LinesAct::Unstage],
    };
    for lines_act in acts {
        if !picked.is_empty() && ui.button(lines_act.label(false)).clicked() {
            *act = Some(Act::Lines(*lines_act, picked.clone()));
        }
        if !hunk.is_empty() && ui.button(lines_act.label(true)).clicked() {
            *act = Some(Act::Lines(*lines_act, hunk.clone()));
        }
    }
    let copy = if picked.is_empty() {
        view.text_of(&TextOf::Pane)
    } else {
        let lines: Vec<&str> = section_text
            .lines()
            .enumerate()
            .filter(|(i, _)| picked.contains(i))
            .map(|(_, line)| line)
            .collect();
        Some(lines.join("\n"))
    };
    let label = if picked.is_empty() {
        "Copy all"
    } else {
        "Copy lines"
    };
    let copied = ui.button(label);
    if copied.clicked()
        && let Some(text) = copy
    {
        *act = Some(Act::Copy(text, copied.rect.center()));
    }
    let edit = ui.add_enabled(editable, egui::Button::new("Edit"));
    if edit.clicked()
        && let Some(DiffTarget::File(file)) = &view.selected
    {
        *act = Some(Act::Edit(file.path.clone()));
    }
}

/// A value of the commit pane that goes to the clipboard on a click, like
/// the values of a card; `hover` says what is copied.
fn copy_value(ui: &mut Ui, text: RichText, copy: &str, hover: &str, act: &mut Option<Act>) {
    let value = ui
        .add(egui::Label::new(text).sense(egui::Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hover);
    if value.clicked() {
        let at = value
            .interact_pointer_pos()
            .unwrap_or_else(|| value.rect.center());
        *act = Some(Act::Copy(copy.to_owned(), at));
    }
}

/// The lines added and taken away, each in its color.
fn line_counts(ui: &mut Ui, (added, removed): (u32, u32)) {
    ui.label(RichText::new(format!("+{added}")).color(ok_color(ui)));
    ui.label(RichText::new(format!("{MINUS}{removed}")).color(ui.visuals().error_fg_color));
}

/// The sign before the lines a commit took away.
pub(super) const MINUS: char = '\u{2212}';

/// The picked commit: its header, which stays in place, and under it the
/// files it changed. A click on a file unfolds its diff in place. With
/// `take_out` files, folders and picked lines can be taken out of it.
fn commit_pane(ui: &mut Ui, view: &RepoView, raw: &str, take_out: bool, act: &mut Option<Act>) {
    let Some(commit) = parse_commit(raw) else {
        ui.weak("this commit cannot be read");
        return;
    };
    ui.horizontal_wrapped(|ui| {
        let short: String = commit.hash.chars().take(10).collect();
        let hover = format!("{}\nA click copies the hash", commit.hash);
        let short = RichText::new(short).monospace().strong();
        copy_value(ui, short, &commit.hash, &hover, act);
        for name in &commit.refs {
            let label = RichText::new(format!(" {name} "))
                .monospace()
                .background_color(ui.visuals().faint_bg_color)
                .color(ui.visuals().strong_text_color());
            copy_value(ui, label, name, "A click copies the name", act);
        }
    });
    ui.horizontal_wrapped(|ui| {
        let color = author_color(ui, &commit.author);
        ui.label(
            RichText::new(initials(&commit.author))
                .monospace()
                .color(color),
        );
        let author = RichText::new(&commit.author);
        copy_value(ui, author, &commit.author, "A click copies the name", act);
        let mail = RichText::new(format!("<{}>", commit.email));
        copy_value(ui, mail, &commit.email, "A click copies the address", act);
        let date = RichText::new(&commit.date).weak();
        copy_value(ui, date, &commit.date, "A click copies the date", act);
    });
    if let Some((name, mail)) = &commit.committer {
        ui.weak(format!("committed by {name} <{mail}>"));
    }
    if !commit.parents.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.weak(if commit.parents.len() == 1 {
                "parent"
            } else {
                "parents"
            });
            for parent in &commit.parents {
                let short: String = parent.chars().take(10).collect();
                let go = ui
                    .link(RichText::new(short).monospace())
                    .on_hover_text("Go to this commit");
                // Straight there, the list's mark too
                // ([mgit-1095](https://github.com/paxel/multigit/issues/180)).
                if go.clicked() {
                    *act = Some(Act::GoToParent(parent.clone()));
                }
            }
        });
    }
    let message = egui::ScrollArea::vertical()
        .id_salt("repo-view-message")
        .max_height(140.0)
        .show(ui, |ui| {
            ui.label(&commit.message);
        });
    text_menu::area(ui, message.inner_rect, TextOf::Message);
    ui.separator();
    let count = commit.files.len();
    ui.horizontal(|ui| {
        ui.strong(if count == 1 {
            "1 file changed".to_owned()
        } else {
            format!("{count} files changed")
        });
        if count > 0 {
            line_counts(ui, commit.total_lines());
        }
        tree_switch(ui, view, act);
    });
    let rows = commit_rows(&commit, view);
    let row_height = ui.spacing().interact_size.y;
    let (added, removed) = (ok_color(ui), ui.visuals().error_fg_color);
    let files = egui::ScrollArea::both()
        .id_salt("repo-view-commit")
        .auto_shrink([false, false])
        .show_rows(ui, row_height, rows.len(), |ui, shown| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for entry in rows.get(shown).unwrap_or_default() {
                ui.horizontal(|ui| {
                    ui.set_height(row_height);
                    match entry {
                        CommitRow::Folder(folder) => {
                            ui.add_space(folder.depth as f32 * INDENT);
                            let size = egui::vec2(INDENT, row_height);
                            let (_, icon) = ui.allocate_exact_size(size, egui::Sense::click());
                            fold_icon(ui, folder.open, &icon);
                            let name = egui::Button::new(format!("{}/", folder.name)).frame(false);
                            let hover = if folder.open { "Fold" } else { "Unfold" };
                            if ui.add(name).on_hover_text(hover).clicked() || icon.clicked() {
                                *act = Some(Act::FoldCommit(folder.path.clone()));
                            }
                            if take_out && remove_button(ui, "Take all files of this folder out of this commit; they stay in the working tree") {
                                *act = Some(Act::TakeOut(commit.hash.clone(), folder.path.clone()));
                            }
                        }
                        CommitRow::File(row, open, lines) => {
                            let file = row.file;
                            ui.add_space(row.depth as f32 * INDENT);
                            let size = egui::vec2(INDENT, row_height);
                            let (_, icon) = ui.allocate_exact_size(size, egui::Sense::click());
                            fold_icon(ui, *open, &icon);
                            let text = format!("{} {}", file.kind.letter(), row.name);
                            let text = RichText::new(text).color(change_color(ui, file.kind));
                            let name = egui::Button::new(text).frame(false);
                            let hover = if *open { "Fold" } else { "Show what changed" };
                            let name = ui.add(name).on_hover_text(hover);
                            if name.clicked() || icon.clicked() {
                                *act = Some(Act::Unfold(file.path.clone()));
                            }
                            // A right click here opens the pane's text menu, so
                            // Edit is a button of the row.
                            let there = view.repo.join(&file.path).is_file();
                            let edit =
                                egui::Button::new(RichText::new("edit").small()).frame(false);
                            let edit = ui
                                .add_enabled(there, edit)
                                .on_hover_text("Edit the file in the working tree")
                                .on_disabled_hover_text("Not in the working tree");
                            if edit.clicked() {
                                *act = Some(Act::Edit(file.path.clone()));
                            }
                            if take_out && remove_button(ui, "Take the file out of this commit; it stays in the working tree") {
                                *act = Some(Act::TakeOut(commit.hash.clone(), file.path.clone()));
                            }
                            match lines {
                                Some(lines) => line_counts(ui, *lines),
                                None => {
                                    ui.weak("binary");
                                }
                            }
                            let picked = view
                                .picked_lines
                                .as_ref()
                                .is_some_and(|p| p.path == file.path && !p.lines.is_empty());
                            if take_out && picked {
                                let remove = ui.button("Remove from commit").on_hover_text(
                                    "Take the picked lines out of this commit; \
                                     they stay in the working tree",
                                );
                                if remove.clicked() {
                                    *act = Some(Act::TakeOutLines);
                                }
                            }
                        }
                        CommitRow::Line(kind, line, place) => {
                            ui.add_space(INDENT);
                            let mut text = RichText::new(*line).monospace();
                            text = match kind {
                                LineKind::Added => text.color(added),
                                LineKind::Removed => text.color(removed),
                                LineKind::Header => text.strong(),
                                LineKind::Plain => text,
                            };
                            match place.filter(|_| take_out) {
                                None => {
                                    ui.label(text);
                                }
                                Some((path, at)) => {
                                    let picked = view
                                        .picked_lines
                                        .as_ref()
                                        .is_some_and(|p| p.path == path && p.lines.contains(&at));
                                    if picked {
                                        text = text.background_color(ui.visuals().selection.bg_fill);
                                    }
                                    let line = ui
                                        .add(egui::Label::new(text).sense(egui::Sense::click()))
                                        .on_hover_text(
                                            "A click picks the line to remove from the commit, \
                                             Shift+click the lines up to it",
                                        );
                                    if line.clicked() {
                                        let extend = ui.input(|i| i.modifiers.shift);
                                        *act = Some(Act::PickLine(path.to_owned(), at, extend));
                                    }
                                }
                            }
                        }
                        CommitRow::Note(note) => {
                            ui.add_space(INDENT);
                            ui.weak(*note);
                        }
                    }
                });
            }
        });
    text_menu::area(ui, files.inner_rect, TextOf::Pane);
}

/// The small "remove" button of a file or folder row of a commit, with
/// what it does as `hover`; whether it was clicked.
fn remove_button(ui: &mut Ui, hover: &str) -> bool {
    let remove = egui::Button::new(RichText::new("remove").small()).frame(false);
    ui.add(remove).on_hover_text(hover).clicked()
}
