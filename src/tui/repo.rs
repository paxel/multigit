//! The read-only view of one repository in the terminal: its tabs, a list
//! on the left, what is picked in it on the right, Back and Forward.

use super::App;
use super::actions::Action;
use super::actions::copy;
use super::board::{Part, cols, record, width_of};
use super::commits::PaneRow;
use super::state::Mode;
use super::widgets::{Item, Menu, plain};
use crate::app::{MeldAsk, RepoView, RunAsk};
use crate::domain::details::{ChangeKind, DiffTarget, LineKind, RepoTab, file_rows};
use crate::domain::naming::title;
use crate::domain::patch::{changed_lines, hunk_lines};
use crate::domain::rewrite::{MeldKeep, ResetMode, RewriteAct};
use crate::domain::staging::{
    FileAct, FileState, LinesAct, Section, StashAct, section_diff, section_lines,
};
use crate::domain::status::RepoState;
use crate::domain::stopped::{Side, StopAct, stop_acts, stopped_text};
use crate::domain::sync::Push;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use std::collections::BTreeSet;

/// What picking a row of a list does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// A heading or a note.
    Nothing,
    /// Fold or unfold the folder with this path.
    Fold(String),
    /// Show this in the right pane.
    Select(DiffTarget),
    /// Unfold the folded run of the graph whose newest commit this is.
    Unfold(String),
    /// Draw the old remote branches too.
    Old,
}

/// One row of a list.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewRow {
    pub line: Line<'static>,
    pub pick: Pick,
}

impl ViewRow {
    fn note(text: impl Into<String>) -> Self {
        Self {
            line: Line::styled(text.into(), dim()),
            pick: Pick::Nothing,
        }
    }
}

fn dim() -> Style {
    Style::new().fg(Color::DarkGray)
}

/// The color of how a file changed.
pub fn change_color(kind: ChangeKind) -> Color {
    match kind {
        ChangeKind::Added => Color::Green,
        ChangeKind::Modified => Color::Yellow,
        ChangeKind::Deleted | ChangeKind::Conflict => Color::Red,
    }
}

/// The color of a diff line.
pub fn line_style(kind: LineKind) -> Style {
    match kind {
        LineKind::Added => Style::new().fg(Color::Green),
        LineKind::Removed => Style::new().fg(Color::Red),
        LineKind::Header => Style::new().fg(Color::Cyan),
        LineKind::Plain => Style::new(),
    }
}

/// A changed file's row: its two status letters and its name, colored as
/// lazygit colors them: the staged letter green, the unstaged one red, and
/// the name green when all of it is staged, red when anything is not.
fn state_line(indent: &str, state: FileState, name: &str) -> Line<'static> {
    let letters: Vec<char> = state.letters().chars().collect();
    let index = letters.first().copied().unwrap_or(' ');
    let worktree = letters.get(1).copied().unwrap_or(' ');
    let red = Style::new().fg(Color::Red);
    let green = Style::new().fg(Color::Green);
    Line::from(vec![
        Span::raw(format!("{indent}  ")),
        Span::styled(
            index.to_string(),
            if state.untracked() { red } else { green },
        ),
        Span::styled(worktree.to_string(), red),
        Span::styled(
            format!(" {name}"),
            if state.unstaged() { red } else { green },
        ),
    ])
}

/// The path of a Files tab row: a file's, or a folder's with its `/`.
fn row_path(row: &ViewRow) -> Option<String> {
    match &row.pick {
        Pick::Fold(path) => Some(path.clone()),
        Pick::Select(DiffTarget::File(file)) => Some(file.path.clone()),
        _ => None,
    }
}

/// The menu of a Files tab row: stage, unstage and the two discards, or
/// the discards alone. A file in conflict has `sides`: what the repository
/// is in the middle of, which names the two versions it can be solved
/// with; they come first.
fn file_menu(path: &str, discard_only: bool, editable: bool, sides: Option<RepoState>) -> Menu {
    let acts: &[FileAct] = if discard_only {
        &[FileAct::DiscardAll, FileAct::DiscardUnstaged]
    } else {
        &[
            FileAct::Stage,
            FileAct::Unstage,
            FileAct::DiscardAll,
            FileAct::DiscardUnstaged,
        ]
    };
    let mut items: Vec<Item> = acts
        .iter()
        .map(|act| Item::new(act.label(), Action::File(*act, path.to_owned())))
        .collect();
    if !discard_only {
        items.push(Item::new(
            "Stash\u{2026}",
            Action::StartStash(path.to_owned()),
        ));
        if !path.ends_with('/') {
            let edit = if editable {
                Item::new("Edit", Action::Edit(path.to_owned()))
            } else {
                Item::disabled("Edit (not in the working tree)")
            };
            items.insert(0, edit);
        }
    }
    if let Some(state) = sides {
        let at = usize::from(items.first().is_some_and(|i| i.label.starts_with("Edit")));
        for side in [Side::Theirs, Side::Ours] {
            let take = Item::new(side.label(state), Action::Take(side, path.to_owned()));
            items.insert(at, take);
        }
    }
    Menu::new(path.to_owned(), items)
}

/// What the repository is in the middle of, when the Files tab row at
/// `path` is a file in conflict.
fn sides_of(app: &App, path: &str) -> Option<RepoState> {
    app.conflicted(path).then(|| app.view_state())
}

/// The key that does `act` to a stopped operation, and how the head line
/// names it.
fn stop_key(act: StopAct) -> (char, &'static str) {
    match act {
        StopAct::Continue => ('C', "C continue"),
        StopAct::Skip => ('S', "S skip"),
        StopAct::Abort => ('X', "X abort"),
    }
}

/// The card buttons, for the repository of the open view: the first nine
/// with the digit that runs them while the menu is open.
fn buttons_menu(app: &App) -> Menu {
    let repo = app.repo_view.as_ref().map(|view| view.repo.clone());
    let card = app
        .cards
        .iter()
        .find(|card| Some(&card.path) == repo.as_ref());
    // As on the board: no button on a repository that could not be read.
    let items = if card.is_none_or(|card| card.snapshot().is_none()) {
        vec![Item::disabled("the repository is not read yet")]
    } else if app.config.buttons.is_empty() {
        vec![Item::disabled("no card buttons: add them in the settings")]
    } else {
        app.config
            .buttons
            .iter()
            .enumerate()
            .map(|(i, button)| {
                let label = if i < 9 {
                    format!("{} {}", i.saturating_add(1), button.label)
                } else {
                    button.label.clone()
                };
                Item::new(label, Action::Button(i))
            })
            .collect()
    };
    let name = repo.as_deref().map(title).unwrap_or_default();
    Menu::new(format!("run in {name}"), items)
}

/// The name git gives the stash of a Stash tab row (`stash@{0}`).
fn stash_name(app: &App, row: &ViewRow) -> Option<String> {
    let Pick::Select(DiffTarget::Commit(hash)) = &row.pick else {
        return None;
    };
    let view = app.repo_view.as_ref().filter(|v| v.tab == RepoTab::Stash)?;
    let Some(Ok(details)) = &view.details else {
        return None;
    };
    let stash = details.stashes.iter().find(|s| &s.hash == hash)?;
    Some(stash.name.clone())
}

/// The commit of a Graph tab row.
fn graph_commit(app: &App, row: &ViewRow) -> Option<String> {
    let Pick::Select(DiffTarget::Commit(hash)) = &row.pick else {
        return None;
    };
    app.repo_view
        .as_ref()
        .filter(|v| v.tab == RepoTab::Graph)
        .map(|_| hash.clone())
}

/// The menu of a graph row: its branches and the commit to check out.
fn checkout_menu(app: &App, hash: &str) -> Menu {
    let items = app
        .checkouts_of(hash)
        .into_iter()
        .map(|way| Item::new(way.label.clone(), Action::Checkout(way)))
        .collect();
    Menu::new("check out", items)
}

/// `o` on a graph row: its one branch straight away; with several or
/// none the menu.
fn check_out_row(app: &mut App, hash: &str) {
    let ways = app.checkouts_of(hash);
    let mut branches = ways.iter().filter(|w| w.branch);
    match (branches.next(), branches.next()) {
        (Some(only), None) => {
            let only = only.clone();
            app.check_out(only);
        }
        _ => app.gui.mode = Mode::Menu(checkout_menu(app, hash)),
    }
}

/// "Apply to repositories…" for this commit, as in the window's menus.
fn apply_item(hash: &str) -> Item {
    Item::new(
        "Apply to repositories\u{2026}",
        Action::Apply(hash.to_owned()),
    )
}

/// The commit of a Commits or Reflog tab row.
fn listed_commit(app: &App, row: &ViewRow) -> Option<String> {
    let Pick::Select(DiffTarget::Commit(hash)) = &row.pick else {
        return None;
    };
    app.repo_view
        .as_ref()
        .filter(|v| matches!(v.tab, RepoTab::Commits | RepoTab::Reflog))
        .map(|_| hash.clone())
}

/// The commit of a Commits, Graph or Reflog row, when the branch can be
/// reset to it. A stash is a commit too, and no place for a branch.
fn reset_commit(app: &App, row: &ViewRow) -> Option<String> {
    let Pick::Select(DiffTarget::Commit(hash)) = &row.pick else {
        return None;
    };
    let tab = app.repo_view.as_ref()?.tab;
    let listed = matches!(
        tab,
        RepoTab::Commits | RepoTab::Graph | RepoTab::Reflog | RepoTab::Branches
    );
    (listed && app.can_reset()).then(|| hash.clone())
}

/// The commit of a Commits, Graph or Branches row, which can be tagged.
fn tag_commit(app: &App, row: &ViewRow) -> Option<String> {
    let Pick::Select(DiffTarget::Commit(hash)) = &row.pick else {
        return None;
    };
    let tab = app.repo_view.as_ref()?.tab;
    matches!(tab, RepoTab::Commits | RepoTab::Graph | RepoTab::Branches).then(|| hash.clone())
}

/// "Tags…" in the menu of a commit: what `T` does.
fn tags_item() -> Item {
    Item::new("Tags\u{2026}", Action::Key(KeyCode::Char('T')))
}

/// "Reset to here…" in the menu of a commit: what `R` does.
fn reset_item() -> Item {
    Item::new("Reset to here\u{2026}", Action::Key(KeyCode::Char('R')))
}

/// The three ways to reset the branch to this commit.
fn reset_menu(hash: &str) -> Menu {
    let short: String = hash.chars().take(10).collect();
    let items = ResetMode::ALL
        .into_iter()
        .map(|mode| Item::new(mode.label(), Action::Reset(mode, hash.to_owned())))
        .collect();
    Menu::new(format!("reset to {short}"), items)
}

/// The commit of a Commits row, when it can be reverted.
fn revert_commit(app: &App, row: &ViewRow) -> Option<String> {
    let Pick::Select(DiffTarget::Commit(hash)) = &row.pick else {
        return None;
    };
    app.can_revert(hash).then(|| hash.clone())
}

/// The commit of a Commits row, when it can be reworded, dropped or
/// amended with what is staged.
fn rewrite_commit(app: &App, row: &ViewRow, act: RewriteAct) -> Option<String> {
    let Pick::Select(DiffTarget::Commit(hash)) = &row.pick else {
        return None;
    };
    app.can_rewrite_commit(act, hash).then(|| hash.clone())
}

/// The commit of a Commits row, when it can be melded into its parent.
fn meld_commit(app: &App, row: &ViewRow) -> Option<String> {
    let Pick::Select(DiffTarget::Commit(hash)) = &row.pick else {
        return None;
    };
    app.can_meld(hash).then(|| hash.clone())
}

/// The question which message a meld keeps, as a menu: the warning when
/// there is one, greyed, then the three entries.
pub fn meld_menu(ask: &MeldAsk) -> Menu {
    let mut items: Vec<Item> = ask.warning.iter().map(Item::disabled).collect();
    let offset = items.len();
    items.extend(
        ask.labels()
            .into_iter()
            .map(|label| Item::new(label, Action::Nothing)),
    );
    let mut menu = Menu::new(ask.title(), items);
    menu.selected = offset.saturating_add(ask.selected);
    menu
}

/// A key in the question of a meld: up and down, Enter picks, Esc closes.
pub fn meld_key(app: &mut App, key: KeyEvent) {
    let Some(ask) = &mut app.meld else {
        return;
    };
    let last = MeldKeep::ALL.len().saturating_sub(1);
    match key.code {
        KeyCode::Char('j') | KeyCode::Down => {
            ask.selected = ask.selected.saturating_add(1).min(last)
        }
        KeyCode::Char('k') | KeyCode::Up => ask.selected = ask.selected.saturating_sub(1),
        KeyCode::Enter => {
            if let Some(keep) = MeldKeep::ALL.get(ask.selected).copied() {
                app.meld_with(keep);
            }
        }
        KeyCode::Esc => app.cancel_meld(),
        _ => {}
    }
}

/// A click while the question of a meld is open: on an entry it picks it,
/// beside the menu it closes it.
pub fn meld_click(app: &mut App, row: u16) {
    let Some(ask) = &app.meld else {
        return;
    };
    let offset = usize::from(ask.warning.is_some());
    let hit = app.gui.menu_rows.iter().find(|(y, _)| *y == row);
    match hit {
        Some(&(_, index)) => {
            let keep = index.checked_sub(offset).and_then(|i| MeldKeep::ALL.get(i));
            if let Some(keep) = keep.copied() {
                app.meld_with(keep);
            }
        }
        None => app.cancel_meld(),
    }
}

/// The question how to pull, or where to publish, as a menu: its entries
/// and Cancel.
pub fn run_ask_menu(ask: &RunAsk) -> Menu {
    let mut items: Vec<Item> = ask
        .choices
        .iter()
        .map(|(label, _)| Item::new(label.clone(), Action::Nothing))
        .collect();
    items.push(Item::new("Cancel", Action::Nothing));
    let mut menu = Menu::new(ask.title.clone(), items);
    menu.selected = ask.selected;
    menu
}

/// A key in that question: up and down, Enter picks, Esc closes.
pub fn run_ask_key(app: &mut App, key: KeyEvent) {
    let Some(ask) = &mut app.run_ask else {
        return;
    };
    // Cancel is the entry after the last.
    let last = ask.choices.len();
    match key.code {
        KeyCode::Char('j') | KeyCode::Down => {
            ask.selected = ask.selected.saturating_add(1).min(last)
        }
        KeyCode::Char('k') | KeyCode::Up => ask.selected = ask.selected.saturating_sub(1),
        KeyCode::Enter => {
            let selected = ask.selected;
            app.answer_run_ask(selected);
        }
        KeyCode::Esc => app.cancel_run_ask(),
        _ => {}
    }
}

/// A click while that question is open: on an entry it picks it, beside
/// the menu it closes it.
pub fn run_ask_click(app: &mut App, row: u16) {
    let hit = app.gui.menu_rows.iter().find(|(y, _)| *y == row);
    match hit {
        Some(&(_, index)) => app.answer_run_ask(index),
        None => app.cancel_run_ask(),
    }
}

/// What the menu of a commit offers besides what every commit has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Offered {
    amend: bool,
    revert: bool,
    reword: bool,
    drop: bool,
    meld: bool,
    amend_staged: bool,
    reset: bool,
}

/// The menu of the commit of a Commits, Reflog or Branches row: what is
/// offered for it, and its tag entries where it can be tagged.
pub fn full_commit_menu(app: &App, row: &ViewRow, hash: &str) -> Menu {
    let offered = Offered {
        amend: amendable_row(app, row),
        revert: revert_commit(app, row).is_some(),
        reword: rewrite_commit(app, row, RewriteAct::Reword).is_some(),
        drop: rewrite_commit(app, row, RewriteAct::Drop).is_some(),
        meld: meld_commit(app, row).is_some(),
        amend_staged: rewrite_commit(app, row, RewriteAct::AmendStaged).is_some(),
        reset: reset_commit(app, row).is_some(),
    };
    let mut menu = commit_menu(hash, offered);
    if tag_commit(app, row).is_some() {
        menu.items.push(tags_item());
    }
    menu
}

/// The menu of a Commits or Reflog row: what `a`, `c` and `p` do there,
/// and of what is offered what `A`, `V`, `W`, `D`, `F`, `M` and `R` do.
fn commit_menu(hash: &str, offered: Offered) -> Menu {
    let Offered {
        amend,
        revert,
        reword,
        drop,
        meld,
        amend_staged,
        reset,
    } = offered;
    let short: String = hash.chars().take(10).collect();
    let mut items = vec![
        apply_item(hash),
        Item::new("Copy\u{2026}", Action::Key(KeyCode::Char('c'))),
        Item::new("Go to parent\u{2026}", Action::Key(KeyCode::Char('p'))),
    ];
    if amend {
        items.push(Item::new("Amend\u{2026}", Action::Key(KeyCode::Char('A'))));
    }
    if revert {
        items.push(Item::new("Revert", Action::Key(KeyCode::Char('V'))));
    }
    if reword {
        items.push(Item::new("Reword\u{2026}", Action::Key(KeyCode::Char('W'))));
    }
    if drop {
        items.push(Item::new("Drop\u{2026}", Action::Key(KeyCode::Char('D'))));
    }
    if meld {
        items.push(Item::new(
            "Fixup into parent\u{2026}",
            Action::Key(KeyCode::Char('F')),
        ));
    }
    if amend_staged {
        items.push(Item::new(
            "Amend with staged",
            Action::Key(KeyCode::Char('M')),
        ));
    }
    if reset {
        items.push(reset_item());
    }
    Menu::new(short, items)
}

/// The row is the newest commit of the Commits tab and can be amended.
fn amendable_row(app: &App, row: &ViewRow) -> bool {
    let Pick::Select(DiffTarget::Commit(hash)) = &row.pick else {
        return false;
    };
    app.amendable() == Some(hash.as_str())
}

/// The menu of a stash: apply, pop, drop.
fn stash_menu(name: &str) -> Menu {
    let items = [StashAct::Apply, StashAct::Pop, StashAct::Drop]
        .into_iter()
        .map(|act| Item::new(act.label(), Action::Stash(act, name.to_owned())))
        .collect();
    Menu::new(name.to_owned(), items)
}

/// The rows of the shown tab's list.
pub fn rows(app: &App) -> Vec<ViewRow> {
    let Some(view) = &app.repo_view else {
        return Vec::new();
    };
    let details = match &view.details {
        None => return vec![ViewRow::note("loading")],
        Some(Err(error)) => {
            return vec![ViewRow {
                line: Line::styled(error.clone(), Style::new().fg(Color::Red)),
                pick: Pick::Nothing,
            }];
        }
        Some(Ok(details)) => details,
    };
    match view.tab {
        // Its columns are drawn by themselves.
        RepoTab::Branches => Vec::new(),
        RepoTab::Files => {
            if details.files.is_empty() {
                return vec![ViewRow::note("none: the working tree is clean")];
            }
            file_rows(&details.files, &view.closed, view.tree)
                .into_iter()
                .map(|entry| {
                    let indent = "  ".repeat(entry.depth);
                    match entry.file {
                        None => {
                            let arrow = if entry.open { "\u{25be}" } else { "\u{25b8}" };
                            ViewRow {
                                line: Line::raw(format!("{indent}{arrow} {}/", entry.name)),
                                pick: Pick::Fold(entry.path),
                            }
                        }
                        Some(file) => ViewRow {
                            line: state_line(
                                &indent,
                                details
                                    .states
                                    .get(&file.path)
                                    .copied()
                                    .unwrap_or(FileState::guessed(file.kind)),
                                &entry.name,
                            ),
                            pick: Pick::Select(DiffTarget::File(file)),
                        },
                    }
                })
                .collect()
        }
        RepoTab::Commits => super::commits::rows(details, view),
        RepoTab::Graph => super::graph::rows(details, view),
        RepoTab::Reflog => {
            if details.reflog.is_empty() {
                return vec![ViewRow::note("no steps yet")];
            }
            details
                .reflog
                .iter()
                .map(|step| ViewRow {
                    line: Line::from(vec![
                        Span::styled(format!("{} ", step.short), dim()),
                        Span::styled(format!("{} ", step.action), Style::new().fg(Color::Yellow)),
                        Span::raw(step.message.clone()),
                    ]),
                    pick: Pick::Select(DiffTarget::Commit(step.hash.clone())),
                })
                .collect()
        }
        RepoTab::Stash => {
            if details.stashes.is_empty() {
                return vec![ViewRow::note("no stashes")];
            }
            details
                .stashes
                .iter()
                .map(|stash| ViewRow {
                    line: Line::from(vec![
                        Span::styled(format!("{} ", stash.name), dim()),
                        Span::raw(stash.subject.clone()),
                    ]),
                    pick: Pick::Select(DiffTarget::Commit(stash.hash.clone())),
                })
                .collect()
        }
    }
}

/// The cursor's row in the shown tab: the picked one when there is one and
/// the cursor was not moved, else where it was left.
pub fn cursor(app: &App, count: usize) -> usize {
    let tab = app.repo_view.as_ref().map_or(RepoTab::Files, |v| v.tab);
    app.gui
        .view_cursor
        .get(&tab)
        .copied()
        .unwrap_or(0)
        .min(count.saturating_sub(1))
}

fn set_cursor(app: &mut App, at: usize) {
    if let Some(view) = &app.repo_view {
        app.gui.view_cursor.insert(view.tab, at);
    }
}

/// At the end of the Commits tab the next page of the history is read.
fn read_on(app: &mut App, last: usize) {
    let at_end = cursor(app, last.saturating_add(1)) == last;
    let more = app
        .repo_view
        .as_ref()
        .is_some_and(|v| v.tab == RepoTab::Commits && v.more_commits && !v.loading_commits);
    if at_end && more {
        app.load_more_commits();
    }
}

/// Pick the row under the cursor.
pub fn pick(app: &mut App, row: &ViewRow) {
    match &row.pick {
        Pick::Nothing => {}
        Pick::Fold(path) => app.toggle_repo_folder(path),
        Pick::Unfold(first) => app.unfold_graph_run(first),
        Pick::Old => app.show_old_branches(),
        Pick::Select(target) => {
            app.select_in_repo_view(target.clone());
            app.gui.pane_scroll = 0;
        }
    }
}

/// The right pane's rows.
pub fn pane_rows(view: &RepoView) -> Vec<PaneRow> {
    pane_lines(view)
}

fn pane_lines(view: &RepoView) -> Vec<PaneRow> {
    let text = |line: Line<'static>| vec![PaneRow::text(line)];
    let (target, diff) = match (&view.selected, &view.diff) {
        (None, _) => {
            let hint = match view.tab {
                RepoTab::Files => "Pick a file to see its changes.",
                RepoTab::Branches | RepoTab::Commits | RepoTab::Graph => "Pick a commit to see it.",
                RepoTab::Stash => "Pick a stash to see it.",
                RepoTab::Reflog => "Pick a step to see its commit.",
            };
            return text(Line::styled(hint, dim()));
        }
        (Some(_), None) => return text(Line::styled("loading", dim())),
        (Some(_), Some(Err(error))) => {
            return text(Line::styled(error.clone(), Style::new().fg(Color::Red)));
        }
        (Some(target), Some(Ok(diff))) => (target, diff),
    };
    let file = match target {
        DiffTarget::File(file) => file,
        DiffTarget::Commit(_) => return super::commits::pane(view, diff),
        // Shown inside its commit, never picked.
        DiffTarget::CommitFile { .. } => return Vec::new(),
    };
    let mut rows = vec![PaneRow::text(Line::from(vec![
        Span::styled(
            format!("{} ", file.kind.label()),
            Style::new().fg(change_color(file.kind)),
        ),
        Span::styled(file.path.clone(), Style::new().add_modifier(Modifier::BOLD)),
    ]))];
    // What is not staged over what is, each a diff of its own
    // ([mgit-1091](https://github.com/paxel/multigit/issues/176)).
    let body = section_lines(diff);
    if body.is_empty() {
        rows.push(PaneRow::text(Line::styled("no difference", dim())));
    }
    rows.extend(body.into_iter().map(|line| {
        let style = match line.at {
            None => Style::new().add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            Some(_) => line_style(line.kind),
        };
        PaneRow {
            section_at: Some((line.section, line.at)),
            ..PaneRow::text(Line::styled(line.text.to_owned(), style))
        }
    }));
    rows
}

/// Give the right pane the keys and pick this row of it, as Tab, moving
/// there and Enter do.
pub fn pick_pane_row(app: &mut App, index: usize) {
    app.gui.pane_focus = true;
    app.gui.pane_cursor = index;
    pane_key(app, plain(KeyCode::Enter));
}

/// A key while the right pane has the keys: move, and fold a commit's
/// file.
fn pane_key(app: &mut App, key: KeyEvent) {
    let Some(view) = app.repo_view.clone() else {
        return;
    };
    let rows = pane_rows(&view);
    let last = rows.len().saturating_sub(1);
    let at = app.gui.pane_cursor.min(last);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    let take_out = take_out_commit(app);
    match key.code {
        KeyCode::Tab => app.gui.pane_focus = false,
        KeyCode::Esc => esc(app),
        KeyCode::Char('e') => {
            if let Some(path) = rows.get(at).and_then(|row| row.file.clone()) {
                app.edit_file(&path);
            }
        }
        KeyCode::Char('x') => {
            if let Some(hash) = &take_out {
                take_out_row(app, hash, rows.get(at));
            }
        }
        // In the Files tab Space stages or unstages and `d` discards the
        // selected lines, else the hunk under the cursor
        // ([mgit-1091](https://github.com/paxel/multigit/issues/176)).
        KeyCode::Char(' ') if files_tab(app) => lines_key(app, &rows, at, false),
        KeyCode::Char('d') if files_tab(app) => lines_key(app, &rows, at, true),
        // Shift and an arrow select the lines the cursor goes over
        // ([mgit-1097](https://github.com/paxel/multigit/issues/182)) and,
        // where they can be taken out of the commit, pick them for that.
        KeyCode::Down | KeyCode::Up
            if shift && (take_out.is_some() || super::selection::offered(app)) =>
        {
            let next = if key.code == KeyCode::Down {
                at.saturating_add(1).min(last)
            } else {
                at.saturating_sub(1)
            };
            super::selection::extend_lines(app, at, next);
            app.gui.pane_cursor = next;
            if take_out.is_none() {
                return;
            }
            if let Some((path, line)) = rows.get(at).and_then(|row| row.line_at.clone()) {
                let started = view
                    .picked_lines
                    .as_ref()
                    .is_some_and(|p| p.path == path && p.lines.contains(&line));
                if !started {
                    app.pick_line(&path, line, false);
                }
            }
            if let Some((path, line)) = rows.get(next).and_then(|row| row.line_at.clone()) {
                app.pick_line(&path, line, true);
            }
        }
        KeyCode::Char('j') | KeyCode::Down => {
            app.clear_picked_lines();
            super::selection::clear(app);
            app.gui.pane_cursor = at.saturating_add(1).min(last);
        }
        KeyCode::Char('k') | KeyCode::Up => {
            app.clear_picked_lines();
            super::selection::clear(app);
            app.gui.pane_cursor = at.saturating_sub(1);
        }
        KeyCode::Char('g') | KeyCode::Home => app.gui.pane_cursor = 0,
        KeyCode::Char('G') | KeyCode::End => app.gui.pane_cursor = last,
        // Folding changes the rows the selection was made on.
        KeyCode::Enter | KeyCode::Char(' ') => match rows.get(at) {
            Some(PaneRow {
                folder: Some(path), ..
            }) => {
                super::selection::clear(app);
                app.toggle_commit_folder(&path.clone());
            }
            Some(PaneRow {
                file: Some(path), ..
            }) => {
                super::selection::clear(app);
                app.toggle_commit_file(&path.clone());
            }
            _ => {}
        },
        _ => list_key(app, key),
    }
}

/// The diff of `section` of the file picked in the Files tab.
fn section_text(app: &App, section: Section) -> String {
    match app.repo_view.as_ref().and_then(|v| v.diff.as_ref()) {
        Some(Ok(diff)) => section_diff(diff, section).to_owned(),
        _ => String::new(),
    }
}

/// The places in the diff of `section` of the rows the selected lines
/// (Shift and the arrows) reach in the Files tab's pane `rows`. A
/// selection of characters is for copying and picks no lines.
fn selected_lines(app: &App, rows: &[PaneRow], section: Section) -> BTreeSet<usize> {
    let Some(selection) = super::selection::current(app).filter(|s| s.lines) else {
        return BTreeSet::new();
    };
    rows.iter()
        .enumerate()
        .filter(|(i, _)| selection.cells(*i).is_some())
        .filter_map(|(_, row)| match row.section_at {
            Some((of, Some(at))) if of == section => Some(at),
            _ => None,
        })
        .collect()
}

/// Space (or with `discard` `d`) on row `at` of the Files tab's pane: the
/// selected lines of its section are staged or unstaged (discarded),
/// else the hunk under the cursor. Only unstaged lines are discarded.
fn lines_key(app: &mut App, rows: &[PaneRow], at: usize, discard: bool) {
    let Some((section, place)) = rows.get(at).and_then(|row| row.section_at) else {
        return;
    };
    let act = match (discard, section) {
        (false, section) => LinesAct::toggle(section),
        (true, Section::Unstaged) => LinesAct::Discard,
        (true, Section::Staged) => {
            app.toast("Only unstaged lines are discarded; unstage them first");
            return;
        }
    };
    let lines = selected_lines(app, rows, section);
    // The rows change with the act, and may keep their count.
    super::selection::clear(app);
    if !lines.is_empty() {
        app.lines_act(act, &lines);
        return;
    }
    match place {
        Some(place) => app.hunk_act(act, place),
        None => app.toast("No hunk here"),
    }
}

/// The right-click menu of row `index` of the Files tab's pane: what can
/// be done to the selected lines of its section and to the hunk under
/// it, then Copy and Edit.
fn lines_menu(app: &App, rows: &[PaneRow], index: usize) -> Menu {
    let mut items = Vec::new();
    if let Some((section, place)) = rows.get(index).and_then(|row| row.section_at) {
        let diff = section_text(app, section);
        let changed = changed_lines(&diff);
        let lines: BTreeSet<usize> = selected_lines(app, rows, section)
            .into_iter()
            .filter(|at| changed.contains(at))
            .collect();
        let hunk: BTreeSet<usize> = place
            .map(|at| hunk_lines(&diff, at).into_iter().collect())
            .unwrap_or_default();
        let acts: &[LinesAct] = match section {
            Section::Unstaged => &[LinesAct::Stage, LinesAct::Discard],
            Section::Staged => &[LinesAct::Unstage],
        };
        for act in acts {
            if !lines.is_empty() {
                items.push(Item::new(
                    act.label(false),
                    Action::Lines(*act, lines.clone()),
                ));
            }
            if !hunk.is_empty() {
                items.push(Item::new(
                    act.label(true),
                    Action::Lines(*act, hunk.clone()),
                ));
            }
        }
    }
    items.extend(super::selection::menu(app).items);
    let path = match app.repo_view.as_ref().and_then(|v| v.selected.as_ref()) {
        Some(DiffTarget::File(file)) => Some(file.path.clone()),
        _ => None,
    };
    if let Some(path) = path {
        items.push(if app.can_edit(&path) {
            Item::new("Edit in $EDITOR", Action::Edit(path))
        } else {
            Item::disabled("Edit in $EDITOR (not in the working tree)")
        });
    }
    Menu::new("lines", items)
}

/// The picked commit, when files and lines can be taken out of it
/// ([mgit-1064](https://github.com/paxel/multigit/issues/147)).
fn take_out_commit(app: &App) -> Option<String> {
    let view = app.repo_view.as_ref()?;
    let Some(DiffTarget::Commit(hash)) = &view.selected else {
        return None;
    };
    app.can_take_out(hash).then(|| hash.clone())
}

/// `x` on a row of the commit pane: its file or folder is taken out of
/// the commit `hash`; on a line the commit changed, the picked lines, or
/// that line when it is not among them.
fn take_out_row(app: &mut App, hash: &str, row: Option<&PaneRow>) {
    let Some(row) = row else {
        return;
    };
    if let Some(path) = row.file.as_ref().or(row.folder.as_ref()) {
        app.take_out_path(hash, path);
        return;
    }
    let Some((path, line)) = &row.line_at else {
        return;
    };
    let picked = app.repo_view.as_ref().is_some_and(|v| {
        v.picked_lines
            .as_ref()
            .is_some_and(|p| &p.path == path && p.lines.contains(line))
    });
    if !picked {
        app.pick_line(path, *line, false);
    }
    app.take_out_lines();
}

/// A key while the view is open.
pub fn key(app: &mut App, key: KeyEvent) {
    // Picking the commit to amend into: Enter picks the row under the
    // cursor, Esc cancels; the other keys move as always.
    if app.amend_picking() {
        match key.code {
            KeyCode::Esc => {
                app.cancel_amend_pick();
                return;
            }
            KeyCode::Enter => {
                app.gui.pane_focus = false;
                let all = rows(app);
                let at = cursor(app, all.len());
                if let Some(hash) = all.get(at).and_then(|row| listed_commit(app, row)) {
                    app.pick_amend_into(&hash);
                }
                return;
            }
            _ => {}
        }
    }
    // The Branches tab's commit pane is the fourth stop of Tab and
    // Shift+Tab after its three columns
    // ([mgit-1094](https://github.com/paxel/multigit/issues/179)).
    if branches_tab(app) {
        if app.gui.pane_focus {
            match key.code {
                KeyCode::Tab => {
                    app.gui.pane_focus = false;
                    app.gui.branch_column = super::branches::LOCAL;
                }
                KeyCode::BackTab => {
                    app.gui.pane_focus = false;
                    app.gui.branch_column = super::branches::REMOTE;
                }
                _ => pane_key(app, key),
            }
        } else if !super::branches::key(app, key) {
            list_key(app, key);
        }
        return;
    }
    if app.gui.pane_focus {
        pane_key(app, key);
    } else {
        list_key(app, key);
    }
}

/// Esc in the view ([mgit-1090](https://github.com/paxel/multigit/issues/175)):
/// what is selected or picked in the pane goes first
/// ([mgit-1097](https://github.com/paxel/multigit/issues/182)), else the
/// view is left for the board. What is open above the view (a menu, a
/// dialog, a text entry, picking the commit to amend into) has taken Esc
/// before.
fn esc(app: &mut App) {
    let selected = super::selection::current(app).is_some();
    super::selection::clear(app);
    let picked = app
        .repo_view
        .as_ref()
        .is_some_and(|v| v.picked_lines.is_some());
    if picked {
        app.clear_picked_lines();
    } else if !selected {
        leave(app);
    }
}

/// Leave the repository view for the board.
pub fn leave(app: &mut App) {
    app.close_repo_view();
    app.gui.view_cursor.clear();
    app.gui.pane_focus = false;
}

/// The Branches tab is shown: its columns take the keys and the mouse.
fn branches_tab(app: &App) -> bool {
    app.repo_view
        .as_ref()
        .is_some_and(|v| v.tab == RepoTab::Branches)
}

/// The Files tab is shown.
fn files_tab(app: &App) -> bool {
    app.repo_view
        .as_ref()
        .is_some_and(|v| v.tab == RepoTab::Files)
}

fn list_key(app: &mut App, key: KeyEvent) {
    let all = rows(app);
    let at = cursor(app, all.len());
    // The keys of a commit act on the row under the cursor; in Branches
    // on the commit under the middle column's cursor while that column
    // has the keys ([mgit-1093](https://github.com/paxel/multigit/issues/178)).
    let row = if branches_tab(app) {
        super::branches::commit_row(app)
    } else {
        all.get(at).cloned()
    };
    let row = row.as_ref();
    let last = all.len().saturating_sub(1);
    // The Branches tab has no list beside the pane: a page is the pane's.
    let page_of = if branches_tab(app) {
        app.gui.pane_area
    } else {
        app.gui.list_area
    };
    let page = usize::from(page_of.height.max(1));
    match key.code {
        KeyCode::Esc => esc(app),
        KeyCode::Char('q') => leave(app),
        KeyCode::Char('1') => app.switch_repo_tab(RepoTab::Files),
        KeyCode::Char('2') => app.switch_repo_tab(RepoTab::Branches),
        KeyCode::Char('3') => app.switch_repo_tab(RepoTab::Commits),
        KeyCode::Char('4') => app.switch_repo_tab(RepoTab::Graph),
        KeyCode::Char('5') => app.switch_repo_tab(RepoTab::Stash),
        KeyCode::Char('6') => app.switch_repo_tab(RepoTab::Reflog),
        KeyCode::Char('<') | KeyCode::Backspace => app.repo_view_back(),
        KeyCode::Char('>') => app.repo_view_forward(),
        KeyCode::Char('r') => app.refresh_repo_view_and_chips(),
        KeyCode::Char('f') => app.fetch_in_view(),
        KeyCode::Char('u') => app.pull_in_view(),
        KeyCode::Char('U') => app.push_in_view(),
        KeyCode::Char('m') => app.gui.mode = Mode::Menu(buttons_menu(app)),
        KeyCode::Char('`') => app.toggle_file_tree(),
        KeyCode::Char('?') => app.gui.help = true,
        KeyCode::Tab => {
            app.gui.pane_focus = true;
            app.gui.pane_cursor = 0;
        }
        KeyCode::Char('c') if files_tab(app) => {
            app.gui.commit_cursor = usize::MAX;
            app.start_commit();
        }
        KeyCode::Char('a') if files_tab(app) => {
            app.gui.pane_focus = false;
            app.start_amend_into();
        }
        KeyCode::Char('c') => {
            if let Some(commit) = super::commits::picked(app) {
                app.gui.mode = Mode::Menu(super::commits::copy_menu(&commit));
            }
        }
        KeyCode::Char('a')
            if app
                .repo_view
                .as_ref()
                .is_some_and(|v| v.tab != RepoTab::Stash) =>
        {
            if let Some(commit) = super::commits::picked(app) {
                app.start_apply(&commit.hash);
                app.gui.view_cursor.clear();
                app.gui.pane_focus = false;
            }
        }
        // One parent is gone to straight away, a merge's are a menu
        // ([mgit-1095](https://github.com/paxel/multigit/issues/180)).
        KeyCode::Char('p') => {
            if let Some(commit) = super::commits::picked(app) {
                match commit.parents.as_slice() {
                    [only] => app.go_to_parent(only),
                    _ => app.gui.mode = Mode::Menu(super::commits::parents_menu(&commit)),
                }
            }
        }
        KeyCode::Char('A') => {
            if row.is_some_and(|row| amendable_row(app, row)) {
                app.gui.commit_cursor = usize::MAX;
                app.start_amend();
            }
        }
        KeyCode::Char('R') => {
            if let Some(hash) = row.and_then(|row| reset_commit(app, row)) {
                app.gui.mode = Mode::Menu(reset_menu(&hash));
            }
        }
        KeyCode::Char('T') => {
            if let Some(hash) = row.and_then(|row| tag_commit(app, row)) {
                let short: String = hash.chars().take(10).collect();
                let items = super::actions::tag_items(app, &hash);
                app.gui.mode = Mode::Menu(Menu::new(format!("tags of {short}"), items));
            }
        }
        KeyCode::Char('V') => {
            if let Some(hash) = row.and_then(|row| revert_commit(app, row)) {
                app.revert(&hash);
            }
        }
        KeyCode::Char('W') => {
            if let Some(hash) = row.and_then(|row| rewrite_commit(app, row, RewriteAct::Reword)) {
                app.gui.commit_cursor = usize::MAX;
                app.start_rewrite(RewriteAct::Reword, &hash);
            }
        }
        KeyCode::Char('D') => {
            if let Some(hash) = row.and_then(|row| rewrite_commit(app, row, RewriteAct::Drop)) {
                app.start_rewrite(RewriteAct::Drop, &hash);
            }
        }
        KeyCode::Char('F') => {
            if let Some(hash) = row.and_then(|row| meld_commit(app, row)) {
                // The commit box of "Both, edit…" starts at its end.
                app.gui.commit_cursor = usize::MAX;
                app.start_meld(&hash);
            }
        }
        KeyCode::Char('M') => {
            if let Some(hash) =
                row.and_then(|row| rewrite_commit(app, row, RewriteAct::AmendStaged))
            {
                app.start_rewrite(RewriteAct::AmendStaged, &hash);
            } else if row.is_some_and(|row| rewrite_commit(app, row, RewriteAct::Reword).is_some())
            {
                // Only what is staged keeps the commit from being amended.
                app.toast("Nothing is staged");
            }
        }
        // Nothing happens while no operation is stopped.
        KeyCode::Char('C') => app.stop_act(StopAct::Continue),
        KeyCode::Char('S') => app.stop_act(StopAct::Skip),
        KeyCode::Char('X') => app.stop_act(StopAct::Abort),
        KeyCode::Char('j') | KeyCode::Down => {
            set_cursor(app, at.saturating_add(1).min(last));
            read_on(app, last);
        }
        KeyCode::Char('k') | KeyCode::Up => set_cursor(app, at.saturating_sub(1)),
        KeyCode::Char('g') | KeyCode::Home => set_cursor(app, 0),
        KeyCode::Char('G') | KeyCode::End => {
            set_cursor(app, last);
            read_on(app, last);
        }
        KeyCode::Char(' ' | 'P' | 'd')
            if all.get(at).and_then(|r| stash_name(app, r)).is_some() =>
        {
            if let Some(name) = all.get(at).and_then(|r| stash_name(app, r)) {
                let act = match key.code {
                    KeyCode::Char(' ') => StashAct::Apply,
                    KeyCode::Char('P') => StashAct::Pop,
                    _ => StashAct::Drop,
                };
                app.stash_act(act, &name);
            }
        }
        KeyCode::Char(' ') if files_tab(app) => {
            if let Some(path) = all.get(at).and_then(row_path) {
                app.toggle_staged(&path);
            }
        }
        KeyCode::Char('o') if all.get(at).and_then(|r| graph_commit(app, r)).is_some() => {
            if let Some(hash) = all.get(at).and_then(|r| graph_commit(app, r)) {
                check_out_row(app, &hash);
            }
        }
        KeyCode::Char('e') if files_tab(app) => {
            if let Some(path) = all.get(at).and_then(row_path).filter(|p| !p.ends_with('/')) {
                app.edit_file(&path);
            }
        }
        KeyCode::Char('d') if files_tab(app) => {
            if let Some(path) = all.get(at).and_then(row_path) {
                let sides = sides_of(app, &path);
                app.gui.mode = Mode::Menu(file_menu(&path, true, false, sides));
            }
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            if let Some(row) = all.get(at) {
                pick(app, row);
            }
        }
        KeyCode::Char('J') => app.gui.pane_scroll = app.gui.pane_scroll.saturating_add(1),
        KeyCode::Char('K') => app.gui.pane_scroll = app.gui.pane_scroll.saturating_sub(1),
        KeyCode::PageDown => {
            app.gui.pane_scroll = app.gui.pane_scroll.saturating_add(page);
        }
        KeyCode::PageUp => app.gui.pane_scroll = app.gui.pane_scroll.saturating_sub(page),
        // The selection, else the whole pane
        // ([mgit-1097](https://github.com/paxel/multigit/issues/182)).
        KeyCode::Char('y') => {
            if let Some(text) = super::selection::copy_text(app) {
                copy(app, text);
            }
        }
        _ => {}
    }
}

/// Draw the view over the whole screen.
pub fn draw(frame: &mut Frame, app: &mut App) {
    let Some(view) = app.repo_view.clone() else {
        return;
    };
    let [head, tabs, body, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    // Under a menu or a box the view takes no click.
    let live = app.gui.mode == Mode::Board
        && app.confirm.is_none()
        && app.teach.is_none()
        && app.meld.is_none()
        && app.run_ask.is_none()
        && app.commit_dialog.is_none()
        && !app.gui.help;
    let focused = app.gui.pane_focus;
    let mut head_spans = vec![
        Span::styled(title(&view.repo), Style::new().add_modifier(Modifier::BOLD)),
        Span::styled(
            app.view_detached()
                .map(|d| format!("  {d}"))
                .unwrap_or_default(),
            Style::new().fg(Color::Yellow),
        ),
        Span::raw(" "),
    ];
    let path = Span::styled(format!("  {}", view.repo.display()), dim());
    // A stopped operation comes first: the head line has no room to spare.
    let state = app.view_state();
    if let Some(stopped) = stopped_text(state) {
        head_spans.push(Span::styled(
            format!(" {stopped}"),
            Style::new().fg(Color::Yellow),
        ));
    }
    let mut hints: Vec<(&str, KeyCode)> = stop_acts(state)
        .iter()
        .map(|act| {
            let (key, label) = stop_key(*act);
            (label, KeyCode::Char(key))
        })
        .collect();
    // What each key does now: with the keys in the pane Tab gives them
    // back.
    // Keys added to this line go between refresh and the card buttons.
    // In the Branches tab `f` fast-forwards the branch under the cursor.
    let f = if view.tab == RepoTab::Branches {
        "f fast-forward"
    } else {
        "f fetch"
    };
    hints.extend([("r refresh", KeyCode::Char('r')), (f, KeyCode::Char('f'))]);
    // A stopped operation is ended first: no pull and no push meanwhile.
    if state == RepoState::Normal {
        let push = match app.view_push() {
            Push::Force { .. } => "U force push",
            _ => "U push",
        };
        hints.extend([("u pull", KeyCode::Char('u')), (push, KeyCode::Char('U'))]);
    }
    hints.extend([
        ("m buttons", KeyCode::Char('m')),
        (
            if view.tree { "` flat" } else { "` tree" },
            KeyCode::Char('`'),
        ),
    ]);
    if view.tab == RepoTab::Files {
        hints.push(("c commit", KeyCode::Char('c')));
    }
    // Esc goes back to the board from the tab line; here only while it
    // cancels something first.
    if view.amend_picking {
        hints.push(("Esc cancel", KeyCode::Esc));
    }
    hints.extend([
        (if focused { "Tab list" } else { "Tab pane" }, KeyCode::Tab),
        ("y copy", KeyCode::Char('y')),
    ]);
    // The rewrites, while the branch can be rewritten, as in the window; last,
    // so a narrow line cuts them before the keys that leave the view.
    if view.tab == RepoTab::Files {
        hints.push(("a amend into", KeyCode::Char('a')));
    }
    if view.tab == RepoTab::Commits && app.can_reset() {
        hints.extend([
            ("W reword", KeyCode::Char('W')),
            ("D drop", KeyCode::Char('D')),
            ("F fixup", KeyCode::Char('F')),
        ]);
    }
    if focused && take_out_commit(app).is_some() {
        hints.push(("x remove from commit", KeyCode::Char('x')));
    }
    // The keys come before the path: it is left out when both do not fit.
    let keys: usize = hints
        .iter()
        .map(|(label, _)| cols(label).saturating_add(2))
        .sum();
    if width_of(&head_spans)
        .saturating_add(path.width())
        .saturating_add(keys)
        <= usize::from(head.width)
    {
        head_spans.insert(1, path);
    }
    let mut head_parts = Vec::new();
    for (label, code) in hints {
        head_spans.push(Span::raw("  "));
        head_parts.push(Part::key(
            0,
            width_of(&head_spans),
            cols(label),
            plain(code),
        ));
        head_spans.push(Span::styled(label, dim()));
    }
    frame.render_widget(Paragraph::new(Line::from(head_spans)), head);
    let mut tab_spans = Vec::new();
    let mut tab_parts = Vec::new();
    let nav = |enabled: bool, text: &str| {
        Span::styled(text.to_owned(), if enabled { Style::new() } else { dim() })
    };
    // Back to the board, then back and forward through the trail
    // ([mgit-1090](https://github.com/paxel/multigit/issues/175)).
    tab_parts.push(Part::act(
        0,
        0,
        cols("[back(esc)]"),
        MouseButton::Left,
        Action::LeaveView,
    ));
    tab_spans.push(Span::raw("[back(esc)]"));
    tab_spans.push(Span::raw(" "));
    tab_parts.push(Part::key(
        0,
        width_of(&tab_spans),
        cols("[<]"),
        plain(KeyCode::Char('<')),
    ));
    tab_spans.push(nav(view.trail.can_back(), "[<]"));
    tab_spans.push(Span::raw(" "));
    tab_parts.push(Part::key(
        0,
        width_of(&tab_spans),
        cols("[>]"),
        plain(KeyCode::Char('>')),
    ));
    tab_spans.push(nav(view.trail.can_forward(), "[>]"));
    tab_spans.push(Span::raw("   "));
    for (key, tab) in (1u32..).zip(RepoTab::ALL) {
        let style = if tab == view.tab {
            Style::new().add_modifier(Modifier::REVERSED)
        } else {
            Style::new()
        };
        let label = format!(" {key} {} ", tab.label());
        if let Some(digit) = char::from_digit(key, 10) {
            tab_parts.push(Part::key(
                0,
                width_of(&tab_spans),
                cols(&label),
                plain(KeyCode::Char(digit)),
            ));
        }
        tab_spans.push(Span::styled(label, style));
        tab_spans.push(Span::raw(" "));
    }
    frame.render_widget(Paragraph::new(Line::from(tab_spans)), tabs);
    if live {
        record(&mut app.gui, head, head_parts);
        record(&mut app.gui, tabs, tab_parts);
    }
    if view.tab == RepoTab::Branches {
        super::branches::draw(frame, app, body, live);
        draw_toast(frame, app, status);
        return;
    }
    // The graph needs room for lanes, names and titles.
    let (share, rest) = if view.tab == RepoTab::Graph {
        (60, 40)
    } else {
        (40, 60)
    };
    let [list_area, pane_area] =
        Layout::horizontal([Constraint::Percentage(share), Constraint::Percentage(rest)])
            .areas(body);
    let all = rows(app);
    // A commit gone to gets the cursor once the list holds it
    // ([mgit-1095](https://github.com/paxel/multigit/issues/180)).
    let hashes: Vec<Option<&str>> = all
        .iter()
        .map(|row| match &row.pick {
            Pick::Select(DiffTarget::Commit(hash)) => Some(hash.as_str()),
            _ => None,
        })
        .collect();
    if let Some(index) = revealed_at(app, &hashes) {
        set_cursor(app, index);
    }
    let at = cursor(app, all.len());
    let height = usize::from(list_area.height.saturating_sub(1));
    let top = at.saturating_sub(height.saturating_sub(1));
    let picked = |row: &ViewRow| match (&row.pick, &view.selected) {
        (Pick::Select(target), Some(selected)) => target == selected,
        _ => false,
    };
    let lines: Vec<Line> = all
        .iter()
        .enumerate()
        .skip(top)
        .take(height)
        .map(|(i, row)| {
            let mut line = row.line.clone();
            if picked(row) {
                line = line.style(Style::new().add_modifier(Modifier::BOLD));
            }
            // A merge cannot be picked to amend into.
            if view.amend_picking
                && listed_commit(app, row).is_some_and(|hash| !app.can_pick_amend_into(&hash))
            {
                line = line.patch_style(dim());
            }
            if i == at {
                line = line.patch_style(Style::new().add_modifier(Modifier::REVERSED));
            }
            line
        })
        .collect();
    let heading = match (view.tab, &view.details) {
        (RepoTab::Files, Some(Ok(details))) => format!(" Changed files ({}) ", details.files.len()),
        (RepoTab::Commits, _) if view.amend_picking => {
            " Pick the commit to amend into: Enter picks, Esc cancels ".to_owned()
        }
        (tab, _) => format!(" {} ", tab.label()),
    };
    let heading_style = if view.amend_picking {
        Style::new().fg(Color::Yellow)
    } else {
        Style::new()
    };
    let block = Block::new()
        .borders(Borders::TOP | Borders::RIGHT)
        .border_style(dim())
        .title(Line::styled(heading, heading_style));
    let inner = block.inner(list_area);
    frame.render_widget(Paragraph::new(lines).block(block), list_area);
    app.gui.list_area = inner;
    app.gui.list_top = top;
    let border = if focused {
        Style::new().fg(Color::Cyan)
    } else {
        dim()
    };
    let block = Block::new().borders(Borders::TOP).border_style(border);
    draw_pane(frame, app, &view, pane_area, block, live);
    draw_toast(frame, app, status);
}

/// The place of the commit gone to among the commits of a list's rows,
/// when they hold it; it is taken then, so the cursor goes there once.
pub fn revealed_at(app: &mut App, hashes: &[Option<&str>]) -> Option<usize> {
    let view = app.repo_view.as_mut()?;
    let hash = view.reveal.as_deref()?;
    let index = hashes.iter().position(|row| *row == Some(hash))?;
    view.reveal = None;
    Some(index)
}

/// Draw the right pane of the picked file or commit into `area` under
/// `block`: with the keys it follows its cursor; with `live` what a click
/// in it does is recorded.
pub fn draw_pane(
    frame: &mut Frame,
    app: &mut App,
    view: &RepoView,
    area: Rect,
    block: Block,
    live: bool,
) {
    let focused = app.gui.pane_focus;
    let pane = pane_rows(view);
    let inner = block.inner(area);
    let room = usize::from(inner.height);
    let cursor_at = app.gui.pane_cursor.min(pane.len().saturating_sub(1));
    // With the keys the pane follows its cursor.
    if focused {
        if cursor_at < app.gui.pane_scroll {
            app.gui.pane_scroll = cursor_at;
        } else if cursor_at >= app.gui.pane_scroll.saturating_add(room) {
            app.gui.pane_scroll = cursor_at.saturating_add(1).saturating_sub(room.max(1));
        }
    }
    let scroll = app.gui.pane_scroll.min(pane.len().saturating_sub(room));
    app.gui.pane_scroll = scroll;
    // What a click in the pane does: a file's or folder's row folds, a
    // value copies, a parent is gone to.
    let mut pane_parts = Vec::new();
    for (line, (i, row)) in (0u16..).zip(pane.iter().enumerate().skip(scroll).take(room)) {
        // A line of the Files tab's pane gets the cursor and the keys.
        if row.file.is_some() || row.folder.is_some() || row.section_at.is_some() {
            pane_parts.push(Part::act(
                line,
                0,
                usize::from(inner.width),
                MouseButton::Left,
                Action::PaneRow(i),
            ));
        }
        for (from, width, action) in &row.clicks {
            pane_parts.push(Part::act(
                line,
                *from,
                *width,
                MouseButton::Left,
                action.clone(),
            ));
        }
    }
    let shown: Vec<Line> = pane
        .iter()
        .enumerate()
        .skip(scroll)
        .take(room)
        .map(|(i, row)| {
            if focused && i == cursor_at {
                row.line
                    .clone()
                    .patch_style(Style::new().add_modifier(Modifier::REVERSED))
            } else {
                row.line.clone()
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(shown).block(block), area);
    super::selection::draw(app, frame.buffer_mut(), inner, scroll, &pane);
    app.gui.pane_area = inner;
    if live {
        record(&mut app.gui, inner, pane_parts);
    }
}

/// The newest toast on the last line.
fn draw_toast(frame: &mut Frame, app: &App, status: ratatui::layout::Rect) {
    let toast = app
        .toasts
        .last()
        .map(|t| t.text.clone())
        .unwrap_or_default();
    frame.render_widget(
        Paragraph::new(Line::styled(toast, Style::new().fg(Color::Yellow))),
        status,
    );
}

/// Whether column `x` of a folder's row is its fold arrow or the blank
/// after it.
fn on_fold_arrow(row: &ViewRow, x: usize) -> bool {
    let text = row.line.to_string();
    let arrow = text.len().saturating_sub(text.trim_start().len());
    (arrow..=arrow.saturating_add(1)).contains(&x)
}

/// Whether a click on the folder at `path` is the second of a double
/// click; the first is remembered.
fn folder_double_click(app: &mut App, path: &str) -> bool {
    let now = std::time::Instant::now();
    let double = app
        .gui
        .last_folder_click
        .as_ref()
        .is_some_and(|(last, at)| {
            last == path && now.duration_since(*at) < super::keys::DOUBLE_CLICK
        });
    app.gui.last_folder_click = if double {
        None
    } else {
        Some((path.to_owned(), now))
    };
    double
}

/// A click in the list picks its row and a right click opens its menu;
/// a folder of the Files tab is only selected, and folds with a click on
/// its arrow or a double click. The wheel scrolls the list or the pane,
/// whichever lies under the pointer.
pub fn mouse(app: &mut App, column: u16, row: u16, kind: MouseAt) {
    if branches_tab(app) && super::branches::mouse(app, column, row, kind) {
        return;
    }
    let area = app.gui.list_area;
    let in_list = area.contains((column, row).into());
    let in_pane = app.gui.pane_area.contains((column, row).into());
    let all = rows(app);
    let at = cursor(app, all.len());
    let last = all.len().saturating_sub(1);
    let index = app
        .gui
        .list_top
        .saturating_add(usize::from(row.saturating_sub(area.y)));
    match kind {
        // Picking the commit to amend into: a click on a commit picks it.
        MouseAt::Click | MouseAt::RightClick if in_list && app.amend_picking() => {
            if kind == MouseAt::Click
                && let Some(hash) = all.get(index).and_then(|entry| listed_commit(app, entry))
            {
                app.gui.pane_focus = false;
                set_cursor(app, index);
                app.pick_amend_into(&hash);
            }
        }
        MouseAt::Click if in_list => {
            if let Some(entry) = all.get(index) {
                app.gui.pane_focus = false;
                set_cursor(app, index);
                if let Pick::Fold(path) = &entry.pick {
                    let x = usize::from(column.saturating_sub(area.x));
                    if !on_fold_arrow(entry, x) && !folder_double_click(app, path) {
                        return;
                    }
                }
                pick(app, entry);
            }
        }
        MouseAt::RightClick if in_list => {
            let Some(entry) = all.get(index) else {
                return;
            };
            app.gui.pane_focus = false;
            if let Some(name) = stash_name(app, entry) {
                set_cursor(app, index);
                app.gui.mode = Mode::Menu(stash_menu(&name));
                return;
            }
            if let Some(hash) = graph_commit(app, entry) {
                set_cursor(app, index);
                let mut items = checkout_menu(app, &hash).items;
                items.push(apply_item(&hash));
                if reset_commit(app, entry).is_some() {
                    items.push(reset_item());
                }
                items.push(tags_item());
                app.gui.mode = Mode::Menu(Menu::new("check out", items));
                return;
            }
            if let Some(hash) = listed_commit(app, entry) {
                set_cursor(app, index);
                // Copy and the parents are those of the picked commit.
                let picked = app.repo_view.as_ref().and_then(|v| v.selected.as_ref())
                    == Some(&DiffTarget::Commit(hash.clone()));
                if !picked {
                    pick(app, entry);
                }
                app.gui.mode = Mode::Menu(full_commit_menu(app, entry, &hash));
                return;
            }
            if files_tab(app)
                && let Some(path) = row_path(entry)
            {
                set_cursor(app, index);
                let editable = app.can_edit(&path);
                let sides = sides_of(app, &path);
                app.gui.mode = Mode::Menu(file_menu(&path, false, editable, sides));
            }
        }
        MouseAt::Down if in_list => {
            set_cursor(app, at.saturating_add(3).min(last));
            read_on(app, last);
        }
        MouseAt::Up if in_list => set_cursor(app, at.saturating_sub(3)),
        MouseAt::Down | MouseAt::Up if in_pane => pane_wheel(app, kind == MouseAt::Down),
        // The lines' menu: the right-clicked row gets the pane's cursor
        // ([mgit-1091](https://github.com/paxel/multigit/issues/176)).
        MouseAt::RightClick if in_pane && files_tab(app) => {
            let rows = app.repo_view.as_ref().map(pane_rows).unwrap_or_default();
            let index = app
                .gui
                .pane_scroll
                .saturating_add(usize::from(row.saturating_sub(app.gui.pane_area.y)));
            if index < rows.len() {
                app.gui.pane_focus = true;
                app.gui.pane_cursor = index;
            }
            app.gui.mode = Mode::Menu(lines_menu(app, &rows, index));
        }
        // Copy ([mgit-1097](https://github.com/paxel/multigit/issues/182)).
        MouseAt::RightClick if in_pane && super::selection::offered(app) => {
            app.gui.mode = Mode::Menu(super::selection::menu(app));
        }
        _ => {}
    }
}

/// The wheel over the right pane: with the keys the pane follows its
/// cursor, so that moves; else the pane scrolls.
pub fn pane_wheel(app: &mut App, down: bool) {
    let (place, end) = if app.gui.pane_focus {
        let rows = app.repo_view.as_ref().map_or(0, |v| pane_rows(v).len());
        (&mut app.gui.pane_cursor, rows.saturating_sub(1))
    } else {
        (&mut app.gui.pane_scroll, usize::MAX)
    };
    *place = if down {
        place.saturating_add(3).min(end)
    } else {
        place.saturating_sub(3)
    };
}

/// What the mouse did in the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseAt {
    Click,
    RightClick,
    Down,
    Up,
}
