//! The Branches tab in the terminal
//! ([mgit-1069](https://github.com/paxel/multigit/issues/153)): three
//! columns, the local branches, the commits of the picked branch, and the
//! remote branches of one remote over the picked commit
//! ([mgit-1094](https://github.com/paxel/multigit/issues/179)). Tab moves
//! between the columns and then to the commit's pane.

use super::App;
use super::actions::{Action, copy};
use super::graph::{gutter, lane_color};
use super::repo::{MouseAt, Pick, ViewRow, draw_pane, full_commit_menu, pane_wheel, revealed_at};
use super::state::Mode;
use super::widgets::{Item, Menu};
use crate::app::{BranchColumn, BranchPick};
use crate::domain::branches::{BranchAct, BranchEntry, BranchKey, Tint, sign};
use crate::domain::details::{DiffTarget, RepoTab};
use crate::domain::graph::{GraphRow, LabelKind, RowKind, labels, unfolded_rows};
use crate::domain::tags::{RemoteTag, TagEntry};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

/// The columns: local branches, commits, remote branches.
pub const LOCAL: usize = 0;
pub const COMMITS: usize = 1;
pub const REMOTE: usize = 2;

/// What a row of a column stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Nothing,
    Local(String),
    Commit(String),
    Remote(String),
    LocalTag(String),
    RemoteTag(RemoteTag),
}

/// One row of a column.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub line: Line<'static>,
    pub target: Target,
}

fn dim() -> Style {
    Style::new().fg(Color::DarkGray)
}

fn note(text: impl Into<String>) -> Row {
    Row {
        line: Line::styled(text.into(), dim()),
        target: Target::Nothing,
    }
}

fn tint_color(tint: Tint) -> Color {
    match tint {
        Tint::Green => Color::Green,
        Tint::Blue => Color::Blue,
        Tint::Red => Color::Red,
    }
}

fn name_spans(sign: Option<&str>, name: &str, tint: Tint, current: bool) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    if let Some(sign) = sign {
        spans.push(Span::styled(
            format!("{sign} "),
            Style::new().fg(Color::Yellow),
        ));
    }
    let mut style = Style::new().fg(tint_color(tint));
    if current {
        style = style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
    }
    spans.push(Span::styled(name.to_owned(), style));
    spans
}

/// The rows of a column.
pub fn rows(app: &App, column: usize) -> Vec<Row> {
    let Some(view) = &app.repo_view else {
        return Vec::new();
    };
    let data = match &view.branches.data {
        None => return vec![note("loading")],
        Some(Err(error)) => {
            return vec![Row {
                line: Line::styled(error.clone(), Style::new().fg(Color::Red)),
                target: Target::Nothing,
            }];
        }
        Some(Ok(data)) => data,
    };
    match column {
        LOCAL if view.branches.local_tags => {
            let tags = app.local_tags();
            if tags.is_empty() {
                return vec![note("no tags")];
            }
            tags.into_iter()
                .map(|tag| Row {
                    line: Line::styled(tag.clone(), Style::new().fg(Color::Yellow)),
                    target: Target::LocalTag(tag),
                })
                .collect()
        }
        REMOTE if view.branches.remote_tags => match &view.branches.remote_tag_list {
            None => vec![note("asking the remote")],
            Some(Err(error)) => vec![Row {
                line: Line::styled(error.clone(), Style::new().fg(Color::Red)),
                target: Target::Nothing,
            }],
            Some(Ok(tags)) if tags.is_empty() => vec![note("no tags")],
            Some(Ok(tags)) => tags
                .iter()
                .map(|tag| Row {
                    line: Line::styled(tag.name.clone(), Style::new().fg(Color::Yellow)),
                    target: Target::RemoteTag(tag.clone()),
                })
                .collect(),
        },
        LOCAL => {
            let mut out = Vec::new();
            if let Some(detached) = app.view_detached() {
                out.push(Row {
                    line: Line::styled(
                        detached.replace("detached at", "detached @"),
                        Style::new().fg(Color::Yellow),
                    ),
                    target: Target::Nothing,
                });
            }
            if data.locals.is_empty() {
                out.push(note("no branches yet"));
            }
            for branch in &data.locals {
                let mut spans = name_spans(
                    sign(branch.main, branch.merged),
                    &branch.name,
                    branch.tint(),
                    branch.current,
                );
                let mut after = branch.arrows();
                if branch.current && app.view_dirty() {
                    after = format!("{after} (dirty)").trim().to_owned();
                }
                if !after.is_empty() {
                    spans.push(Span::styled(format!(" {after}"), dim()));
                }
                out.push(Row {
                    line: Line::from(spans),
                    target: Target::Local(branch.name.clone()),
                });
            }
            out
        }
        COMMITS => {
            let log = match &view.branches.log {
                None => return vec![note("loading")],
                Some(Err(error)) => {
                    return vec![Row {
                        line: Line::styled(error.clone(), Style::new().fg(Color::Red)),
                        target: Target::Nothing,
                    }];
                }
                Some(Ok(log)) => log,
            };
            let head = data.current().map(|b| b.name.as_str());
            let names = labels(&data.refs, head);
            let rows = unfolded_rows(log, &names);
            if rows.is_empty() {
                return vec![note("no commits yet")];
            }
            let lanes = rows.iter().map(GraphRow::width).max().unwrap_or(1);
            rows.iter()
                .filter_map(|entry| {
                    let RowKind::Commit {
                        hash,
                        subject,
                        labels,
                        ..
                    } = &entry.kind
                    else {
                        return None;
                    };
                    let mut spans = vec![Span::styled(
                        gutter(entry, lanes),
                        Style::new().fg(lane_color(entry.lane)),
                    )];
                    for label in labels {
                        let color = match label.kind {
                            LabelKind::Local | LabelKind::Both => lane_color(entry.lane),
                            LabelKind::Remote => Color::DarkGray,
                            LabelKind::Tag => Color::Yellow,
                        };
                        spans.push(Span::styled(
                            format!("({}) ", label.text),
                            Style::new().fg(color),
                        ));
                    }
                    spans.push(Span::raw(subject.clone()));
                    Some(Row {
                        line: Line::from(spans),
                        target: Target::Commit(hash.clone()),
                    })
                })
                .collect()
        }
        _ => {
            let Some(remote) = view.branches.remote.as_deref() else {
                return vec![note("This repository has no remote.")];
            };
            let out: Vec<Row> = data
                .of_remote(remote)
                .map(|branch| Row {
                    line: Line::from(name_spans(
                        sign(branch.main, branch.merged),
                        &branch.branch,
                        branch.tint(),
                        false,
                    )),
                    target: Target::Remote(branch.name.clone()),
                })
                .collect();
            if out.is_empty() {
                return vec![note("no branches: fetch the remote")];
            }
            out
        }
    }
}

fn cursor(app: &App, column: usize, count: usize) -> usize {
    app.gui
        .branch_cursor
        .get(column)
        .copied()
        .unwrap_or(0)
        .min(count.saturating_sub(1))
}

fn set_cursor(app: &mut App, column: usize, at: usize) {
    if let Some(place) = app.gui.branch_cursor.get_mut(column) {
        *place = at;
    }
}

/// Pick what the row stands for.
fn pick(app: &mut App, target: &Target) {
    match target {
        Target::Nothing => {}
        Target::Local(name) => app.pick_branch(BranchPick::Local(name.clone())),
        Target::Remote(name) => app.pick_branch(BranchPick::Remote(name.clone())),
        Target::LocalTag(_) | Target::RemoteTag(_) => {
            if let Some(pick) = branch_of(target) {
                app.pick_branch(pick);
            }
        }
        Target::Commit(hash) => {
            app.select_in_repo_view(DiffTarget::Commit(hash.clone()));
            app.gui.pane_scroll = 0;
        }
    }
}

/// A menu of branch entries.
fn entries_menu(title: String, entries: Vec<BranchEntry>) -> Menu {
    let items = entries
        .into_iter()
        .map(|e| Item::new(e.label, Action::Branch(e.act)))
        .collect();
    Menu::new(title, items)
}

/// A menu of tag entries.
fn tag_menu(title: String, entries: Vec<TagEntry>) -> Menu {
    let items = entries
        .into_iter()
        .map(|e| Item::new(e.label, Action::Tag(e.act)))
        .collect();
    Menu::new(title, items)
}

/// The menu of a row, if it has one.
fn menu_of(app: &App, target: &Target) -> Option<Menu> {
    match target {
        Target::LocalTag(tag) => Some(tag_menu(tag.clone(), app.local_tag_menu(tag))),
        Target::RemoteTag(tag) => Some(tag_menu(tag.name.clone(), app.remote_tag_menu(tag))),
        Target::Local(name) => {
            let mut menu = entries_menu(name.clone(), app.local_branch_entries(name));
            if let Some(branch) = app.branches_data().and_then(|d| d.local(name)) {
                menu.items
                    .extend(super::actions::tag_items(app, &branch.hash));
            }
            Some(menu)
        }
        Target::Remote(name) => {
            let mut menu = entries_menu(name.clone(), app.remote_branch_entries(name));
            if let Some(branch) = app.branches_data().and_then(|d| d.remote_branch(name)) {
                menu.items
                    .extend(super::actions::tag_items(app, &branch.hash));
            }
            Some(menu)
        }
        // The full menu of a commit of the Commits tab
        // ([mgit-1093](https://github.com/paxel/multigit/issues/178)).
        Target::Commit(hash) => Some(full_commit_menu(app, &commit_view_row(hash), hash)),
        Target::Nothing => None,
    }
}

/// Open the menu of a row. A commit is picked first, as a right click in
/// the Commits tab does: what Copy and Go to parent offer is the picked
/// commit's.
fn open_menu(app: &mut App, target: &Target) {
    if let Target::Commit(hash) = target {
        let picked = app.repo_view.as_ref().and_then(|v| v.selected.as_ref())
            == Some(&DiffTarget::Commit(hash.clone()));
        if !picked {
            pick(app, target);
        }
    }
    if let Some(menu) = menu_of(app, target) {
        app.gui.mode = Mode::Menu(menu);
    }
}

/// A commit as a row of the view's lists, for what asks about one.
fn commit_view_row(hash: &str) -> ViewRow {
    ViewRow {
        line: Line::default(),
        pick: Pick::Select(DiffTarget::Commit(hash.to_owned())),
    }
}

/// The commit under the middle column's cursor while that column has the
/// keys: the one the keys of a commit act on, as on the row under the
/// cursor in the Commits tab.
pub fn commit_row(app: &App) -> Option<ViewRow> {
    if app.gui.branch_column != COMMITS {
        return None;
    }
    let all = rows(app, COMMITS);
    let at = cursor(app, COMMITS, all.len());
    match &all.get(at)?.target {
        Target::Commit(hash) => Some(commit_view_row(hash)),
        _ => None,
    }
}

/// The remotes to pick from, and adding and removing one.
pub fn remote_menu(app: &App) -> Menu {
    let shown = app
        .repo_view
        .as_ref()
        .and_then(|v| v.branches.remote.clone());
    let mut items: Vec<Item> = app
        .branches_data()
        .map(|d| d.remotes.clone())
        .unwrap_or_default()
        .into_iter()
        .map(|remote| {
            let label = if Some(&remote) == shown.as_ref() {
                format!("{remote} (shown)")
            } else {
                remote.clone()
            };
            Item::new(label, Action::PickRemote(remote))
        })
        .collect();
    items.push(Item::new("Add remote\u{2026}", Action::StartAddRemote));
    if let Some(remote) = shown {
        items.push(Item::new(
            format!("Remove {remote}\u{2026}"),
            Action::RemoveRemote(remote),
        ));
    }
    Menu::new("remotes", items)
}

/// The remote branches the local branch `local` can track.
pub fn upstream_menu(app: &App, local: &str) -> Menu {
    let items = app
        .upstream_choices()
        .into_iter()
        .map(|upstream| {
            Item::new(
                upstream.clone(),
                Action::Branch(BranchAct::SetUpstream(local.to_owned(), upstream)),
            )
        })
        .collect();
    Menu::new(format!("upstream of {local}"), items).filtered("no remote branch")
}

/// A branch entry picked in a menu: the ones the terminal does itself, and
/// the rest by the app.
pub fn act(app: &mut App, act: BranchAct) {
    match act {
        BranchAct::PickUpstream(local) => app.gui.mode = Mode::Menu(upstream_menu(app, &local)),
        BranchAct::CopyName(name) => copy(app, name),
        BranchAct::Rename(old) => super::actions::start_rename(app, &old),
        other => app.branch_act(other),
    }
}

/// Space on a row ([mgit-1088](https://github.com/paxel/multigit/issues/173)):
/// switch to a local branch, check out a remote one as its menu's first
/// entry does. The checked-out branch and a commit take nothing.
fn check_out(app: &mut App, target: &Target) {
    match target {
        Target::Local(name) => {
            let current = app
                .branches_data()
                .and_then(|d| d.local(name))
                .is_some_and(|b| b.current);
            if !current {
                act(app, BranchAct::Checkout(name.clone()));
            }
        }
        Target::Remote(name) => act(app, BranchAct::CheckoutRemote(name.clone())),
        Target::LocalTag(_) | Target::RemoteTag(_) | Target::Commit(_) | Target::Nothing => {}
    }
}

/// The branch a row stands for.
fn branch_of(target: &Target) -> Option<BranchPick> {
    match target {
        Target::Local(name) => Some(BranchPick::Local(name.clone())),
        Target::Remote(name) => Some(BranchPick::Remote(name.clone())),
        Target::LocalTag(name) => Some(BranchPick::Tag(name.clone())),
        Target::RemoteTag(tag) => Some(BranchPick::RemoteTag {
            name: tag.name.clone(),
            hash: tag.hash.clone(),
        }),
        Target::Commit(_) | Target::Nothing => None,
    }
}

/// A key that does a menu entry to the branch of the row: nothing when its
/// menu lacks the entry.
fn key_on(app: &mut App, row: Option<&Row>, key: BranchKey) {
    if let Some(pick) = row.and_then(|row| branch_of(&row.target))
        && let Some(entry) = app.branch_key(&pick, key)
    {
        act(app, entry);
    }
}

/// Give the commit's pane the keys, its cursor on its first row.
fn to_pane(app: &mut App) {
    app.gui.pane_focus = true;
    app.gui.pane_cursor = 0;
}

/// A key in the Branches tab; `false` leaves it to the view.
pub fn key(app: &mut App, key: KeyEvent) -> bool {
    let column = app.gui.branch_column.min(REMOTE);
    let all = rows(app, column);
    let at = cursor(app, column, all.len());
    let last = all.len().saturating_sub(1);
    match key.code {
        // The commit's pane comes after the right column and before the
        // left one.
        KeyCode::Tab if column == REMOTE => to_pane(app),
        KeyCode::BackTab if column == LOCAL => to_pane(app),
        KeyCode::Tab => app.gui.branch_column = column.saturating_add(1),
        KeyCode::BackTab => app.gui.branch_column = column.saturating_sub(1),
        KeyCode::Char('j') | KeyCode::Down => {
            set_cursor(app, column, at.saturating_add(1).min(last))
        }
        KeyCode::Char('k') | KeyCode::Up => set_cursor(app, column, at.saturating_sub(1)),
        KeyCode::Char('g') | KeyCode::Home => set_cursor(app, column, 0),
        KeyCode::Char('G') | KeyCode::End => set_cursor(app, column, last),
        KeyCode::Enter => {
            if let Some(row) = all.get(at) {
                pick(app, &row.target.clone());
            }
        }
        KeyCode::Char(' ') => {
            if let Some(row) = all.get(at) {
                check_out(app, &row.target.clone());
            }
        }
        KeyCode::Char('x') => {
            if let Some(row) = all.get(at) {
                open_menu(app, &row.target.clone());
            }
        }
        KeyCode::Char('o') => app.gui.mode = Mode::Menu(remote_menu(app)),
        // In this tab `f` fast-forwards instead of fetching.
        KeyCode::Char('f') => key_on(app, all.get(at), BranchKey::FastForward),
        KeyCode::Char('d') => {
            let tag = all
                .get(at)
                .and_then(|row| branch_of(&row.target))
                .and_then(|pick| app.tag_delete(&pick));
            match tag {
                Some(tag) => app.tag_act(tag),
                None => key_on(app, all.get(at), BranchKey::Delete),
            }
        }
        // Tags instead of branches in the column, and back.
        KeyCode::Char('t') if column != COMMITS => {
            let side = if column == LOCAL {
                BranchColumn::Local
            } else {
                BranchColumn::Remote
            };
            let tags = !app.shows_tags(side);
            app.show_tags(side, tags);
            set_cursor(app, column, 0);
        }
        // On a commit `R` resets, as in the Commits tab.
        KeyCode::Char('R') if column != COMMITS => key_on(app, all.get(at), BranchKey::Rename),
        _ => return false,
    }
    true
}

/// Whether column `x` of a local branch's row is on the `(dirty)` at its
/// end ([mgit-1092](https://github.com/paxel/multigit/issues/177)).
fn on_dirty(row: &Row, x: usize) -> bool {
    const DIRTY: &str = "(dirty)";
    let end = row.line.width();
    row.line.to_string().ends_with(DIRTY) && (end.saturating_sub(DIRTY.len())..end).contains(&x)
}

/// A click, right click or wheel in one of the columns or in the commit's
/// pane; `false` when the pointer is in none.
pub fn mouse(app: &mut App, x: u16, y: u16, kind: MouseAt) -> bool {
    // What a click in the pane does was drawn there to be clicked; the
    // wheel scrolls it, a right click offers Copy
    // ([mgit-1096](https://github.com/paxel/multigit/issues/181)).
    if app.gui.pane_area.contains((x, y).into()) {
        match kind {
            MouseAt::Down | MouseAt::Up => pane_wheel(app, kind == MouseAt::Down),
            MouseAt::RightClick => app.gui.mode = Mode::Menu(super::selection::menu(app)),
            MouseAt::Click => {}
        }
        return true;
    }
    let Some(column) = app
        .gui
        .branch_areas
        .iter()
        .position(|area| area.contains((x, y).into()))
    else {
        // The remote's name over the right column picks the remote.
        if kind == MouseAt::Click && app.gui.branch_heading.contains((x, y).into()) {
            app.gui.mode = Mode::Menu(remote_menu(app));
            return true;
        }
        return false;
    };
    let all = rows(app, column);
    let top = app.gui.branch_tops.get(column).copied().unwrap_or(0);
    let area = app
        .gui
        .branch_areas
        .get(column)
        .copied()
        .unwrap_or_default();
    let index = top.saturating_add(usize::from(y.saturating_sub(area.y)));
    let at = cursor(app, column, all.len());
    let last = all.len().saturating_sub(1);
    app.gui.branch_column = column;
    app.gui.pane_focus = false;
    match kind {
        MouseAt::Click => {
            if let Some(row) = all.get(index) {
                set_cursor(app, column, index);
                let x = usize::from(x.saturating_sub(area.x));
                if column == LOCAL && on_dirty(row, x) {
                    app.switch_repo_tab(RepoTab::Files);
                    return true;
                }
                pick(app, &row.target.clone());
            }
        }
        MouseAt::RightClick => {
            if let Some(row) = all.get(index) {
                set_cursor(app, column, index);
                open_menu(app, &row.target.clone());
            }
        }
        MouseAt::Down => set_cursor(app, column, at.saturating_add(3).min(last)),
        MouseAt::Up => set_cursor(app, column, at.saturating_sub(3)),
    }
    true
}

/// Draw the three columns into `body`, the right one split: the remote
/// branches on its top third, the picked commit below them
/// ([mgit-1094](https://github.com/paxel/multigit/issues/179)). With `live`
/// what a click in the commit's pane does is recorded.
pub fn draw(frame: &mut Frame, app: &mut App, body: Rect, live: bool) {
    let Some(view) = app.repo_view.clone() else {
        return;
    };
    let [left, middle, right] = Layout::horizontal([
        Constraint::Percentage(25),
        Constraint::Percentage(40),
        Constraint::Percentage(35),
    ])
    .areas(body);
    let [remote_area, pane_area] =
        Layout::vertical([Constraint::Ratio(1, 3), Constraint::Ratio(2, 3)]).areas(right);
    // A parent gone to gets the middle column's cursor, and that column
    // the keys ([mgit-1095](https://github.com/paxel/multigit/issues/180)).
    let commits = rows(app, COMMITS);
    let hashes: Vec<Option<&str>> = commits
        .iter()
        .map(|row| match &row.target {
            Target::Commit(hash) => Some(hash.as_str()),
            _ => None,
        })
        .collect();
    if let Some(index) = revealed_at(app, &hashes) {
        set_cursor(app, COMMITS, index);
        app.gui.branch_column = COMMITS;
        app.gui.pane_focus = false;
    }
    let pane_focus = app.gui.pane_focus;
    let focus = (!pane_focus).then(|| app.gui.branch_column.min(REMOTE));
    let remote = view
        .branches
        .remote
        .clone()
        .unwrap_or_else(|| "no remote".to_owned());
    let pick_name = view
        .branches
        .pick
        .as_ref()
        .map(|p| p.name().to_owned())
        .unwrap_or_default();
    let (local_what, remote_what) = (
        if view.branches.local_tags {
            "tags"
        } else {
            "branches"
        },
        if view.branches.remote_tags {
            "tags"
        } else {
            "branches"
        },
    );
    let headings = [
        format!(" Local {local_what} (t) "),
        format!(" Commits of {pick_name} "),
        format!(" {remote} \u{25be} (o) {remote_what} (t) "),
    ];
    for (column, area) in [left, middle, remote_area].into_iter().enumerate() {
        let border = if Some(column) == focus {
            Style::new().fg(Color::Cyan)
        } else {
            dim()
        };
        let mut borders = Borders::TOP;
        if column < REMOTE {
            borders |= Borders::RIGHT;
        }
        let heading = headings.get(column).cloned().unwrap_or_default();
        let block = Block::new()
            .borders(borders)
            .border_style(border)
            .title(Line::styled(heading.clone(), border));
        let inner = block.inner(area);
        if column == REMOTE {
            let width = u16::try_from(heading.chars().count()).unwrap_or(u16::MAX);
            app.gui.branch_heading = Rect::new(area.x, area.y, width.min(area.width), 1);
        }
        let all = rows(app, column);
        let at = cursor(app, column, all.len());
        let height = usize::from(inner.height.max(1));
        let top = at.saturating_sub(height.saturating_sub(1));
        let picked = |target: &Target| match target {
            Target::Local(_) | Target::Remote(_) | Target::LocalTag(_) | Target::RemoteTag(_) => {
                view.branches.pick == branch_of(target)
            }
            Target::Commit(hash) => view.selected == Some(DiffTarget::Commit(hash.clone())),
            Target::Nothing => false,
        };
        let lines: Vec<Line> = all
            .iter()
            .enumerate()
            .skip(top)
            .take(height)
            .map(|(i, row)| {
                let mut line = row.line.clone();
                if picked(&row.target) {
                    line = line.patch_style(Style::new().add_modifier(Modifier::BOLD));
                }
                if i == at && Some(column) == focus {
                    line = line.patch_style(Style::new().add_modifier(Modifier::REVERSED));
                }
                line
            })
            .collect();
        frame.render_widget(Paragraph::new(lines).block(block), area);
        if let Some(place) = app.gui.branch_tops.get_mut(column) {
            *place = top;
        }
        if let Some(place) = app.gui.branch_areas.get_mut(column) {
            *place = inner;
        }
    }
    let border = if pane_focus {
        Style::new().fg(Color::Cyan)
    } else {
        dim()
    };
    let block = Block::new()
        .borders(Borders::TOP)
        .border_style(border)
        .title(Line::styled(" Commit ", border));
    draw_pane(frame, app, &view, pane_area, block, live);
}
