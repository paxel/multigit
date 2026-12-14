//! Drawing the board: a table with one row per repository, the full card of
//! the selected row under it, and a status line.

use super::App;
use super::actions::Action;
use super::cli;
use super::output;
use super::state::{Mode, Tui, selected_index};
use super::widgets::{Input, Menu, Spot, Target, button, plain};
use crate::app::{Card, MarkBy};
use crate::domain::back::{can_go_back, merged_text};
use crate::domain::board::SortKey;
use crate::domain::command::{Job, display};
use crate::domain::details::RepoTab;
use crate::domain::naming::title;
use crate::domain::remote::short_url;
use crate::domain::repo::Snapshot;
use crate::domain::services::MergedPr;
use crate::domain::status::{Head, RepoState, Upstream};
use crate::domain::sync::can_publish;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton};
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState};
use std::path::PathBuf;

/// Columns of the Kawaii theme's critters in front of the rows.
pub const KAWAII_WIDTH: u16 = 16;

/// Lines of the detail strip, its frame included.
const DETAIL_HEIGHT: u16 = 8;

/// A table of the help: each key with what it does.
pub type HelpTable = &'static [(&'static str, &'static str)];

/// The board's keys, as the help shows them.
pub const BOARD_HELP: HelpTable = &[
    ("j / k, arrows", "select a row (the wheel too)"),
    ("g / G, Home / End", "first / last row"),
    ("space, click", "mark or unmark the row"),
    ("Enter, double click", "open the repository view"),
    ("a d b p", "mark all / dirty / behind / ahead"),
    ("n u", "mark new (no upstream) / gone (upstream gone)"),
    (
        "Alt+a d b p n u",
        "mark the opposite: none / not dirty / not behind / \u{2026}",
    ),
    ("A D B P", "show all / only dirty / behind / ahead"),
    ("N U", "show only new / gone"),
    ("/", "filter by name (Enter, Esc: done)"),
    ("s", "sort"),
    ("x, right click", "the row's menu: copy, and more"),
    ("click no upstream", "publish the branch (in x: Publish)"),
    ("click upstream gone", "back to main (in x: Back to main)"),
    ("f", "favorites: show, edit, add marked, delete"),
    ("+", "add a repository or scan a folder"),
    ("S", "Settings and About"),
    ("1 .. 9", "run that card button on the row"),
    ("m", "card buttons, Publish, Back to main on marked rows"),
    ("t", "a shell in the row's folder (exit: back)"),
    ("o", "hide or show the output panel"),
    ("Tab", "to the output panel and back"),
    ("  j / k, Enter", "move / fold a section (a click too)"),
    ("  e / E", "open the command / the section in $PAGER"),
    ("  C", "clear the output"),
    (":", "command line: git arguments, ! for a shell line"),
    ("  Tab", "complete; in the list: next"),
    ("  Up / Down", "history entries with the typed text"),
    ("  Ctrl+R", "search the history"),
    ("  Right", "take the grey suggestion"),
    (
        "  Enter / Esc",
        "run in the marked rows / back to the board",
    ),
    ("a box's keys", "a click on their labels too"),
    ("what names a key", "a click on it does what the key does"),
    ("a column's heading", "a click sorts by that column"),
    ("?", "show or hide this help (the wheel too)"),
    ("q", "quit"),
];

/// The keys of the repository view that every tab shares.
pub const VIEW_HELP: HelpTable = &[
    (
        "1 .. 6",
        "tabs Files, Branches, Commits, Graph, Stash, Reflog",
    ),
    ("j / k, Enter", "move / pick or fold (a click too)"),
    ("J / K, PgDn / PgUp", "scroll the right pane"),
    ("< / >", "back / forward through what was looked at"),
    ("Esc, q", "back to the board (Esc: a selection first)"),
    ("r / y", "refresh / copy the pane's selection or all"),
    ("f / u / U", "fetch / pull / push (or force push)"),
    ("m", "the card buttons; a digit there runs one"),
    ("Tab", "keys to the right pane and back"),
    ("`", "file lists: a tree of folders or flat"),
    (
        "C / S / X",
        "a stopped rebase or the like: continue / skip / abort",
    ),
    ("right click", "the row's menu, in every tab"),
    ("wheel", "scroll the list or the right pane under it"),
    (
        "click in the pane",
        "file: unfold / parent: go there / value: copy",
    ),
    ("?", "show or hide this help (the wheel too)"),
];

/// The keys of the Files tab.
pub const FILES_HELP: HelpTable = &[
    ("space / d", "stage or unstage / discard"),
    ("e", "edit the file in $EDITOR (in the pane too)"),
    ("c", "commit what is staged (Ctrl+S sends)"),
    ("a", "amend what is staged into a commit you pick"),
    (
        "click on a folder",
        "select it; on its arrow or double: fold",
    ),
    ("drag in the pane", "select text; the release copies it"),
    (
        "right click in the pane",
        "stage, unstage, discard lines or hunk, Copy, Edit",
    ),
];

/// The keys of the Branches tab.
pub const BRANCHES_HELP: HelpTable = &[
    ("Tab / space / o", "next column / check out / the remotes"),
    ("Tab after remotes", "the commit's pane, under them"),
    ("x, right click", "the row's menu"),
    ("f", "fast-forward the local branch"),
    ("R", "rename the local branch"),
    ("d", "delete the branch or tag, here or on its remote"),
    ("t", "tags instead of branches in the column, and back"),
    (
        "c p A V W D F M R T",
        "on a commit in the middle: as in Commits",
    ),
    ("click on (dirty)", "the Files tab"),
    ("drag in the pane", "select text; the release copies it"),
    ("right click in the pane", "Copy"),
];

/// The keys of the Commits tab.
pub const COMMITS_HELP: HelpTable = &[
    ("c / p", "a commit's values to copy / go to its parent"),
    ("a", "apply the picked commit to other repositories"),
    ("A", "amend the newest commit"),
    ("V", "revert the commit"),
    ("W / D", "reword / drop the commit"),
    ("F", "meld the commit into its parent"),
    ("M", "amend the commit with what is staged"),
    ("R", "reset the branch to the commit"),
    ("T", "set, push and delete the commit's tags"),
    ("drag in the pane", "select text; the release copies it"),
    ("right click in the pane", "Copy"),
];

/// The keys of the Graph tab.
pub const GRAPH_HELP: HelpTable = &[
    ("c / p", "a commit's values to copy / go to its parent"),
    ("o", "check out the branch or commit (right click: menu)"),
    ("a", "apply the picked commit to other repositories"),
    ("R", "reset the branch to the commit"),
    ("T", "set, push and delete the commit's tags"),
];

/// The keys of the Stash tab.
pub const STASH_HELP: HelpTable = &[
    ("space / P / d", "apply / pop / drop (right click: menu)"),
    ("c / p", "a commit's values to copy / go to its parent"),
];

/// The keys of the Reflog tab.
pub const REFLOG_HELP: HelpTable = &[
    ("c / p", "a commit's values to copy / go to its parent"),
    ("a", "apply the picked commit to other repositories"),
    ("R", "reset the branch to the commit"),
];

/// The keys of the right pane while it has them.
pub const PANE_HELP: HelpTable = &[
    ("Tab", "pane: keys back to the list"),
    ("j / k, Enter", "pane: move / unfold the file (a click too)"),
    ("e", "pane: edit the file in $EDITOR"),
    (
        "Shift+arrows",
        "Commits, Branches, Files pane: select lines (y copies)",
    ),
    (
        "space / d",
        "Files pane: stage or unstage / discard the lines or the hunk",
    ),
    (
        "x, Shift+arrows",
        "Commits pane: remove the file, folder or lines from the commit",
    ),
];

/// The help's lines for what is open: the board's keys on the board (and
/// in Settings); in the repository view the keys every tab shares and
/// those of the open tab, and the right pane's keys, first while it has
/// them ([mgit-1085](https://github.com/paxel/multigit/issues/170)).
pub fn help_lines(app: &App) -> Vec<(&'static str, &'static str)> {
    let view = app.repo_view.as_ref().filter(|_| !app.settings_open);
    let Some(view) = view else {
        return BOARD_HELP.to_vec();
    };
    let tab = match view.tab {
        RepoTab::Files => FILES_HELP,
        RepoTab::Branches => BRANCHES_HELP,
        RepoTab::Commits => COMMITS_HELP,
        RepoTab::Graph => GRAPH_HELP,
        RepoTab::Stash => STASH_HELP,
        RepoTab::Reflog => REFLOG_HELP,
    };
    let pane = PANE_HELP;
    let order = if app.gui.pane_focus {
        [pane, VIEW_HELP, tab]
    } else {
        [VIEW_HELP, tab, pane]
    };
    order.concat()
}

/// Draw everything.
pub fn draw(frame: &mut Frame, app: &mut App) {
    app.gui.targets.clear();
    app.gui.right_targets.clear();
    app.gui.spots.clear();
    if app.settings_open {
        super::settings::draw(frame, app);
    } else if app.repo_view.is_some() {
        super::repo::draw(frame, app);
    } else {
        draw_board(frame, app);
    }
    if let Mode::Menu(menu) = &app.gui.mode {
        let menu = menu.clone();
        app.gui.menu_rows = draw_menu(frame, &menu);
    }
    if let Mode::Prompt(prompt) = &app.gui.mode {
        draw_prompt(frame, &mut app.gui.targets, &prompt.title, &prompt.input);
    }
    if let Mode::Favorite(form) = &app.gui.mode {
        let form = form.clone();
        draw_favorite_form(frame, app, &form);
    }
    if app.commit_dialog.is_some() {
        super::commit::draw(frame, app);
    }
    if let Some(ask) = &app.meld {
        app.gui.menu_rows = draw_menu(frame, &super::repo::meld_menu(ask));
    }
    if let Some(ask) = &app.run_ask {
        app.gui.menu_rows = draw_menu(frame, &super::repo::run_ask_menu(ask));
    }
    if app.confirm.is_some() {
        draw_confirm(frame, app);
    }
    if app.teach.is_some() {
        draw_teach(frame, app);
    }
    if app.gui.help {
        let lines = help_lines(app);
        draw_help(frame, &lines, &mut app.gui);
    }
    if app.is_kawaii() {
        super::kawaii::tint(frame.buffer_mut());
    }
}

/// A part of a drawn line that takes a click: its line, the column it
/// starts at and its width, the button, and what the click does.
pub struct Part {
    line: u16,
    from: usize,
    width: usize,
    button: MouseButton,
    does: Does,
}

/// What a click does: the keys it stands for, or what no key does.
pub enum Does {
    Keys(Vec<KeyEvent>),
    Act(Action),
}

impl Part {
    /// A left click that is this key.
    pub(super) fn key(line: u16, from: usize, width: usize, key: KeyEvent) -> Self {
        Self {
            line,
            from,
            width,
            button: MouseButton::Left,
            does: Does::Keys(vec![key]),
        }
    }

    pub(super) fn act(
        line: u16,
        from: usize,
        width: usize,
        button: MouseButton,
        action: Action,
    ) -> Self {
        Self {
            line,
            from,
            width,
            button,
            does: Does::Act(action),
        }
    }
}

/// The columns these spans take.
pub(super) fn width_of(spans: &[Span]) -> usize {
    spans.iter().map(Span::width).sum()
}

/// The columns this text takes.
pub(super) fn cols(text: &str) -> usize {
    Span::raw(text).width()
}

/// Record the parts of the lines drawn in `area` as things to click, as
/// far as they lie in it.
pub(super) fn record(gui: &mut Tui, area: Rect, parts: Vec<Part>) {
    let cell = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    for part in parts {
        let at = Rect {
            x: area.x.saturating_add(cell(part.from)),
            y: area.y.saturating_add(part.line),
            width: cell(part.width),
            height: 1,
        }
        .intersection(area);
        if at.is_empty() {
            continue;
        }
        match (part.does, part.button) {
            (Does::Keys(keys), MouseButton::Right) => {
                gui.right_targets.push(Target { area: at, keys });
            }
            (Does::Keys(keys), _) => gui.targets.push(Target { area: at, keys }),
            (Does::Act(action), button) => gui.spots.push(Spot {
                area: at,
                button,
                action,
            }),
        }
    }
}

/// The board: toolbar, favorites, table, detail strip, output, command
/// line and status line.
fn draw_board(frame: &mut Frame, app: &mut App) {
    // Nothing to show yet: the panel takes no room from the table.
    let panel = if app.config.output_hidden || app.log.is_empty() {
        0
    } else {
        (frame.area().height / 4).max(5)
    };
    let favorites = u16::from(!app.config.favorites.is_empty());
    let applying = u16::from(app.apply.is_some());
    let [
        top,
        apply_line,
        favorites_line,
        table,
        detail,
        out,
        command,
        status,
    ] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(applying),
        Constraint::Length(favorites),
        Constraint::Min(3),
        Constraint::Length(DETAIL_HEIGHT),
        Constraint::Length(panel),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let (lines, filter_start, filter_end, parts) = toolbar_lines(app);
    frame.render_widget(Paragraph::new(lines), top);
    record(&mut app.gui, top, parts);
    let filter_start = top
        .x
        .saturating_add(u16::try_from(filter_start).unwrap_or(u16::MAX));
    let filter_end = top
        .x
        .saturating_add(u16::try_from(filter_end).unwrap_or(u16::MAX));
    if app.gui.mode == Mode::Filter {
        // The cursor stands after the filter text.
        frame.set_cursor_position((filter_end, top.y));
    }
    // The x stands one column after the filter text.
    app.gui.filter_clear_at = if app.filter.is_empty() {
        None
    } else {
        Some((filter_end.saturating_add(1), top.y))
    };
    // The field's key to click, after the x; drawn once the rest is dimmed.
    let filter_keys = Rect {
        x: filter_end.saturating_add(4),
        y: top.y,
        width: top.right().saturating_sub(filter_end.saturating_add(4)),
        height: 1,
    }
    .intersection(top);
    if let Some(apply) = &app.apply {
        let mut bar = vec![
            Span::styled("Apply ", Style::new().add_modifier(Modifier::BOLD)),
            Span::styled(apply.title.clone(), Style::new().fg(Color::Yellow)),
            Span::raw(format!(" from {} to the marked rows", title(&apply.source))),
            Span::raw(" "),
        ];
        let mut parts = Vec::new();
        for (label, key) in [
            (
                "Ctrl+S applies",
                KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
            ),
            ("Esc cancels", plain(KeyCode::Esc)),
        ] {
            bar.push(Span::raw("  "));
            parts.push(Part::key(0, width_of(&bar), cols(label), key));
            bar.push(Span::styled(label, dim()));
        }
        frame.render_widget(Paragraph::new(Line::from(bar)), apply_line);
        record(&mut app.gui, apply_line, parts);
    }
    if favorites > 0 {
        let (line, at) = super::favorites::line(app);
        frame.render_widget(Paragraph::new(line), favorites_line);
        app.gui.favorites_at = (favorites_line.y, at);
    } else {
        app.gui.favorites_at = (u16::MAX, Vec::new());
    }
    draw_table(frame, app, table);
    draw_detail(frame, app, detail);
    frame.render_widget(Paragraph::new(status_line(app)), status);
    if panel > 0 {
        draw_output(frame, app, out);
    } else {
        app.gui.output_area = Rect::default();
    }
    // What has the keys stays bright, the rest steps back. Before the
    // command line is drawn: its popup lies over the dimmed table.
    let lit = match app.gui.mode {
        Mode::Command => Some(command),
        Mode::Output => Some(out),
        Mode::Filter => Some(
            Rect {
                x: filter_start,
                y: top.y,
                width: filter_end.saturating_sub(filter_start),
                height: 1,
            }
            .intersection(top),
        ),
        _ => None,
    };
    if let Some(lit) = lit {
        let all = frame.area();
        let buffer = frame.buffer_mut();
        buffer.set_style(all, Style::new().add_modifier(Modifier::DIM));
        buffer.set_style(lit, Style::new().remove_modifier(Modifier::DIM));
    }
    if !matches!(app.gui.mode, Mode::Board | Mode::Output) {
        // Without the keys the board takes no click; what has them records
        // its own things to click.
        app.gui.targets.clear();
        app.gui.right_targets.clear();
        app.gui.spots.clear();
    }
    if app.gui.mode == Mode::Filter {
        if let Some((x, y)) = app.gui.filter_clear_at {
            // While the field has the keys the x is its Ctrl+U.
            app.gui.targets.push(Target {
                area: Rect::new(x, y, 1, 1),
                keys: vec![KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)],
            });
        }
        button(
            frame,
            &mut app.gui.targets,
            filter_keys,
            "Enter, Esc: done",
            vec![plain(KeyCode::Enter)],
        );
    }
    draw_cli(frame, app, command);
}

/// The two toolbar lines, where in the first the filter field (its `/`
/// and text) starts and ends, and what of them takes a click.
fn toolbar_lines(app: &App) -> (Vec<Line<'static>>, usize, usize, Vec<Part>) {
    let key = |c: char| plain(KeyCode::Char(c));
    let mut parts = Vec::new();
    let shown = app.shown_cards().len();
    let all = app.cards.len();
    let count = if shown == all {
        repositories(all)
    } else {
        format!("{shown} of {}", repositories(all))
    };
    let mut first = vec![
        Span::styled("multigit", Style::new().add_modifier(Modifier::BOLD)),
        Span::raw(format!("  {count}")),
    ];
    let marked = app.marked_repos().len();
    if marked > 0 {
        first.push(Span::styled(
            format!(", {marked} marked"),
            Style::new().fg(Color::Cyan),
        ));
    }
    let sort = format!("sort: {}", app.sort.label());
    first.push(Span::raw("  "));
    parts.push(Part::key(0, width_of(&first), cols(&sort), key('s')));
    first.push(Span::styled(sort, dim()));
    let filtering = app.gui.mode == Mode::Filter;
    let mut filter_start = 0;
    if filtering || !app.filter.is_empty() {
        let style = if filtering {
            Style::new().add_modifier(Modifier::UNDERLINED)
        } else {
            Style::new()
        };
        first.push(Span::raw("  "));
        filter_start = Line::from(first.clone()).width();
        first.push(Span::raw("/"));
        first.push(Span::styled(app.filter.clone(), style));
        // A click on the field goes into it.
        let width = width_of(&first).saturating_sub(filter_start);
        parts.push(Part::key(0, filter_start, width, key('/')));
    }
    let filter_end = Line::from(first.clone()).width();
    if !app.filter.is_empty() {
        // A click on it clears the filter.
        first.push(Span::styled(" x", dim()));
    } else if !filtering {
        first.push(Span::raw(" "));
        for (hint, c) in [("/ filter", '/'), ("? keys", '?'), ("q quit", 'q')] {
            first.push(Span::raw("  "));
            parts.push(Part::key(0, width_of(&first), cols(hint), key(c)));
            first.push(Span::styled(hint, dim()));
        }
    }
    let mut second = vec![Span::styled("mark", dim())];
    for c in ['a', 'd', 'b', 'p', 'n', 'u'] {
        second.push(Span::raw(" "));
        let from = width_of(&second);
        parts.push(Part::key(1, from, 1, key(c)));
        // A right click marks the other rows, as Alt with the key.
        parts.push(Part {
            button: MouseButton::Right,
            ..Part::key(
                1,
                from,
                1,
                KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT),
            )
        });
        second.push(Span::styled(c.to_string(), dim()));
    }
    second.push(Span::styled("  filter ", dim()));
    for (c, by) in [
        ('A', MarkBy::All),
        ('D', MarkBy::Dirty),
        ('B', MarkBy::Behind),
        ('P', MarkBy::Ahead),
        ('N', MarkBy::New),
        ('U', MarkBy::Gone),
    ] {
        let button = filter_button(app, c, by);
        parts.push(Part::key(1, width_of(&second), button.width(), key(c)));
        second.push(button);
        second.push(Span::raw(" "));
    }
    (
        vec![Line::from(first), Line::from(second)],
        filter_start,
        filter_end,
        parts,
    )
}

/// A filter button: its key, name and the number of cards it shows,
/// reversed while it filters.
fn filter_button(app: &App, key: char, by: MarkBy) -> Span<'static> {
    let mut style = Style::new();
    if app.filtered_by() == by {
        style = style.add_modifier(Modifier::REVERSED);
    }
    let count = app.filter_count(by);
    Span::styled(format!("[{key}] {} ({count})", by.label()), style)
}

/// "1 repository", "3 repositories".
pub fn repositories(n: usize) -> String {
    if n == 1 {
        "1 repository".to_owned()
    } else {
        format!("{n} repositories")
    }
}

fn dim() -> Style {
    Style::new().fg(Color::DarkGray)
}

fn ok() -> Style {
    Style::new().fg(Color::Green)
}

fn warn() -> Style {
    Style::new().fg(Color::Yellow)
}

fn bad() -> Style {
    Style::new().fg(Color::Red)
}

/// The branch as a card shows it.
pub fn branch_text(snap: &Snapshot) -> String {
    match &snap.status.head {
        Head::Branch(b) => b.clone(),
        Head::Unborn(b) => format!("{b} (no commits)"),
        Head::Detached(sha) => format!("detached @ {sha}"),
    }
}

/// The nearest tag, and how many more are on its commit.
pub fn tag_text(snap: &Snapshot) -> String {
    match snap.tags.split_first() {
        None => "no tag".to_owned(),
        Some((first, [])) => first.clone(),
        Some((first, rest)) => format!("{first} +{}", rest.len()),
    }
}

/// The working tree: `clean` or the counts, and an operation in progress.
pub fn tree_text(snap: &Snapshot) -> String {
    let c = snap.status.counts;
    let mut text = if c.is_clean() {
        "clean".to_owned()
    } else {
        format!(
            "+{} ~{} ?{} !{}",
            c.staged, c.modified, c.untracked, c.conflicts
        )
    };
    match snap.state {
        RepoState::Rebasing => text.push_str(" rebasing"),
        RepoState::Merging => text.push_str(" merging"),
        RepoState::Reverting => text.push_str(" reverting"),
        RepoState::CherryPicking => text.push_str(" cherry-picking"),
        RepoState::Applying => text.push_str(" applying"),
        RepoState::Normal => {}
    }
    text
}

/// Unpushed and unpulled commits, or why there are none to count; a
/// merged pull request of the branch says so before anything else.
pub fn sync_text(snap: &Snapshot, merged: Option<&MergedPr>) -> String {
    if let Some(pr) = merged {
        return merged_text(pr);
    }
    match snap.status.upstream {
        Upstream::None => "no upstream".to_owned(),
        Upstream::Gone => "upstream gone".to_owned(),
        Upstream::Tracking { ahead, behind } => format!("\u{2191}{ahead} \u{2193}{behind}"),
    }
}

/// The last command's outcome, or that one is running.
pub fn last_text(card: &Card, busy: bool) -> (&'static str, Style) {
    if busy {
        return ("running", warn());
    }
    match card.last_command {
        Some(true) => ("ok", ok()),
        Some(false) => ("failed", bad()),
        None => ("", Style::new()),
    }
}

fn table_row(app: &App, card: &Card) -> Row<'static> {
    let busy = app.is_busy(&card.path);
    let (last, last_style) = last_text(card, busy);
    let mark = if app.marked.contains(&card.path) {
        "\u{25cf}"
    } else {
        " "
    };
    let fetch = if card.fetch_error.is_some() { "!" } else { " " };
    let name = Cell::from(Line::from(vec![
        Span::styled(mark, Style::new().fg(Color::Cyan)),
        Span::styled(fetch, bad()),
        Span::styled(title(&card.path), Style::new().add_modifier(Modifier::BOLD)),
    ]));
    let mut cells = Vec::new();
    if app.is_kawaii() {
        // The bunnies and cats sit in front of the row, the confetti flies
        // out of it.
        let mut friends: Vec<Span> = super::kawaii::critters_on(app, &card.path)
            .into_iter()
            .map(|(_, span)| span)
            .collect();
        friends.extend(super::kawaii::confetti_on(app, &card.path));
        cells.push(Cell::from(Line::from(friends)));
    }
    cells.extend(match &card.probe {
        None => vec![name, Cell::from(Span::styled("loading", dim()))],
        Some(Err(e)) => vec![name, Cell::from(Span::styled(e.to_string(), bad()))],
        Some(Ok(snap)) => {
            let tree_style = if snap.status.counts.is_clean() && snap.state == RepoState::Normal {
                ok()
            } else {
                warn()
            };
            vec![
                name,
                Cell::from(branch_text(snap)),
                Cell::from(Span::styled(tag_text(snap), dim())),
                Cell::from(Span::styled(tree_text(snap), tree_style)),
                Cell::from(sync_text(snap, card.shown_merged())),
                Cell::from(Span::styled(last, last_style)),
            ]
        }
    });
    let row = Row::new(cells);
    if card.snapshot().is_none() {
        row.style(dim())
    } else {
        row
    }
}

fn draw_table(frame: &mut Frame, app: &mut App, area: Rect) {
    let cards = app.shown_cards();
    let rows: Vec<Row> = cards.iter().map(|c| table_row(app, c)).collect();
    let paths: Vec<_> = cards.iter().map(|c| c.path.clone()).collect();
    // The rows whose `no upstream` publishes the branch, or whose
    // `upstream gone` takes the repository back to main: how wide the
    // text is, and what its click does.
    let sync_clicks: Vec<(PathBuf, u16, Action)> = cards
        .iter()
        .filter_map(|c| {
            let snap = c.snapshot()?;
            let width = u16::try_from(cols(&sync_text(snap, c.shown_merged()))).unwrap_or(u16::MAX);
            Some((c.path.clone(), width, sync_click(c, snap)?))
        })
        .collect();
    let kawaii = app.is_kawaii();
    let mut names = vec!["  repository", "branch", "tag", "tree", "sync", "last"];
    let mut widths = vec![
        Constraint::Fill(3),
        Constraint::Fill(3),
        Constraint::Fill(2),
        Constraint::Length(18),
        Constraint::Length(13),
        Constraint::Length(7),
    ];
    // What a click on a heading sorts by; nothing sorts by the last command.
    let mut sorts = vec![
        Some(SortKey::Name),
        Some(SortKey::Branch),
        Some(SortKey::Tag),
        Some(SortKey::DirtyFirst),
        Some(SortKey::BehindFirst),
        None,
    ];
    if kawaii {
        names.insert(0, "");
        widths.insert(0, Constraint::Length(KAWAII_WIDTH));
        sorts.insert(0, None);
    }
    // The columns as the table lays them out.
    let heading = Rect { height: 1, ..area }.intersection(area);
    let columns = Layout::horizontal(widths.clone())
        .flex(Flex::Start)
        .spacing(1)
        .split(heading);
    let sync = names
        .iter()
        .position(|name| *name == "sync")
        .and_then(|index| columns.get(index).copied());
    let header = Row::new(names).style(dim());
    let table = Table::new(rows, widths)
        .header(header)
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = TableState::default()
        .with_offset(app.gui.offset)
        .with_selected(selected_index(app));
    if paths.is_empty() {
        let empty = Paragraph::new("No repositories yet: + adds one.").style(dim());
        frame.render_widget(empty, area);
    } else {
        frame.render_stateful_widget(table, area, &mut state);
        for (column, sort) in columns.iter().zip(sorts) {
            if let Some(sort) = sort
                && !column.is_empty()
            {
                app.gui.spots.push(Spot {
                    area: *column,
                    button: MouseButton::Left,
                    action: Action::Sort(sort),
                });
            }
        }
    }
    app.gui.offset = state.offset();
    app.gui.table = area;
    let first_row = area.y.saturating_add(1);
    let visible = usize::from(area.height.saturating_sub(1));
    app.gui.rows_at = paths
        .into_iter()
        .skip(state.offset())
        .take(visible)
        .zip(first_row..)
        .map(|(path, y)| (y, path))
        .collect();
    // A click on a row's `no upstream` publishes, one on its `upstream
    // gone` goes back to main, instead of marking.
    if let Some(sync) = sync {
        for (y, path) in &app.gui.rows_at {
            let Some((_, text, action)) = sync_clicks.iter().find(|(row, ..)| row == path) else {
                continue;
            };
            let cell = Rect {
                x: sync.x,
                y: *y,
                width: (*text).min(sync.width),
                height: 1,
            }
            .intersection(area);
            if !cell.is_empty() {
                app.gui.spots.push(Spot {
                    area: cell,
                    button: MouseButton::Left,
                    action: action.clone(),
                });
            }
        }
    }
}

/// What a click on the sync text of the row of `card` does: `no upstream`
/// publishes the branch, `upstream gone` or `merged #12` takes the
/// repository back to main. `None` where the text is only text.
fn sync_click(card: &Card, snap: &Snapshot) -> Option<Action> {
    if card.shown_merged().is_none() && can_publish(snap) {
        Some(Action::Publish(card.path.clone()))
    } else if can_go_back(snap, card.merged.as_ref()) {
        Some(Action::BackToMain(card.path.clone()))
    } else {
        None
    }
}

/// The full card of a repository, as lines, and what of them takes a
/// click.
pub fn detail_lines(app: &App, card: &Card) -> (Vec<Line<'static>>, Vec<Part>) {
    let mut parts = Vec::new();
    let mut first = vec![
        Span::styled(title(&card.path), Style::new().add_modifier(Modifier::BOLD)),
        Span::styled(format!("  {}", card.path.display()), dim()),
    ];
    for index in crate::domain::favorites::favorites_of(&app.config.favorites, &card.path) {
        if let Some(favorite) = app.config.favorites.get(index) {
            first.push(Span::raw(" "));
            let chip = super::favorites::chip(favorite, app.active_favorite == Some(index));
            // As a click on it in the line of favorites.
            parts.push(Part::act(
                0,
                width_of(&first),
                chip.width(),
                MouseButton::Left,
                Action::ToggleFavorite(index),
            ));
            first.push(chip);
        }
    }
    // The card buttons with their keys.
    for (key, button) in ('1'..='9').zip(&app.config.buttons) {
        first.push(Span::raw("  "));
        let label = format!(" {}", button.label);
        parts.push(Part::key(
            0,
            width_of(&first),
            cols(&label).saturating_add(1),
            plain(KeyCode::Char(key)),
        ));
        first.push(Span::styled(key.to_string(), Style::new().fg(Color::Cyan)));
        first.push(Span::raw(label));
    }
    let mut lines = vec![Line::from(first)];
    let snap = match &card.probe {
        None => {
            lines.push(Line::styled("loading", dim()));
            return (lines, parts);
        }
        Some(Err(e)) => {
            lines.push(Line::styled(e.to_string(), bad()));
            return (lines, parts);
        }
        Some(Ok(snap)) => snap,
    };
    let label = |text: &str| Span::styled(format!("{text:<8}"), dim());
    lines.push(Line::from(vec![
        label("branch"),
        Span::raw(branch_text(snap)),
    ]));
    let tags = if snap.tags.is_empty() {
        "no tag".to_owned()
    } else {
        snap.tags.join(" ")
    };
    lines.push(Line::from(vec![label("tag"), Span::raw(tags)]));
    if let Some(commit) = &snap.commit {
        lines.push(Line::from(vec![
            label("commit"),
            Span::raw(format!("{} {}", commit.short, commit.subject)),
        ]));
    }
    let mut status = vec![
        label("status"),
        Span::raw(tree_text(snap)),
        Span::raw("   "),
    ];
    if let Some(action) = sync_click(card, snap) {
        // As on the row: a click on `no upstream` publishes the branch,
        // one on `upstream gone` goes back to main.
        parts.push(Part::act(
            u16::try_from(lines.len()).unwrap_or(u16::MAX),
            width_of(&status),
            cols(&sync_text(snap, card.shown_merged())),
            MouseButton::Left,
            action,
        ));
    }
    status.push(Span::raw(sync_text(snap, card.shown_merged())));
    let (last, style) = last_text(card, app.is_busy(&card.path));
    if !last.is_empty() {
        status.push(Span::styled(format!("   last command: {last}"), style));
    }
    lines.push(Line::from(status));
    // What the row's menu does with the remote and the chips: a click
    // copies the URL or the link, a right click lists the remotes to track.
    let line = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let mut remote = vec![label("remote")];
    let from = width_of(&remote);
    match snap.remote() {
        Some(r) => {
            let url = short_url(&r.url);
            parts.push(Part::act(
                line,
                from,
                cols(&url),
                MouseButton::Left,
                Action::Copy(r.url.clone()),
            ));
            remote.push(Span::raw(url));
        }
        None if snap.remotes.is_empty() => remote.push(Span::styled("no remote", dim())),
        None => remote.push(Span::styled("no remote for this branch", dim())),
    }
    if let Some(push) = snap.push_remote() {
        remote.push(Span::styled(format!("  push: {}", push.name), warn()));
    }
    parts.push(Part::act(
        line,
        from,
        width_of(&remote).saturating_sub(from),
        MouseButton::Right,
        Action::Remotes(card.path.clone()),
    ));
    for chip in &card.chips {
        remote.push(Span::raw("  "));
        if let Some(url) = &chip.url {
            parts.push(Part::act(
                line,
                width_of(&remote),
                cols(&chip.text),
                MouseButton::Left,
                Action::Copy(url.clone()),
            ));
        }
        remote.push(Span::styled(chip.text.clone(), light_style(chip.light)));
    }
    lines.push(Line::from(remote));
    if let Some(error) = &card.fetch_error {
        lines.push(Line::styled(error.card_text(), bad()));
    }
    (lines, parts)
}

/// The color of a PR or CI chip's light.
fn light_style(light: crate::domain::services::Light) -> Style {
    use crate::domain::services::Light;
    match light {
        Light::Green => Style::new().fg(Color::Green),
        Light::Orange => warn(),
        Light::Red => bad(),
        Light::Grey => dim(),
    }
}

fn draw_detail(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::new().borders(Borders::TOP).border_style(dim());
    let selected = selected_index(app).and_then(|i| app.shown_cards().into_iter().nth(i));
    let (lines, parts) = match selected {
        Some(card) => detail_lines(app, card),
        None => (Vec::new(), Vec::new()),
    };
    let inner = block.inner(area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
    record(&mut app.gui, inner, parts);
}

fn status_line(app: &App) -> Line<'static> {
    match app.toasts.last() {
        Some(toast) => Line::styled(toast.text.clone(), warn()),
        None => Line::default(),
    }
}

/// The help's lines that match the filter: those whose key or text holds
/// it, case ignored ([mgit-1086](https://github.com/paxel/multigit/issues/171)).
pub fn filter_help<'a>(help: &[(&'a str, &'a str)], filter: &str) -> Vec<(&'a str, &'a str)> {
    let filter = filter.to_lowercase();
    help.iter()
        .filter(|(key, what)| {
            key.to_lowercase().contains(&filter) || what.to_lowercase().contains(&filter)
        })
        .copied()
        .collect()
}

fn draw_help(frame: &mut Frame, help: &[(&str, &str)], gui: &mut Tui) {
    // The filter's line shows while it has the keys or text; the box keeps
    // its size while the filter takes lines away.
    let filtering = gui.help_typing || !gui.help_filter.is_empty();
    let filter_lines = usize::from(filtering);
    let width = 64.min(frame.area().width);
    let height = u16::try_from(help.len().saturating_add(filter_lines))
        .unwrap_or(u16::MAX)
        .saturating_add(2)
        .min(frame.area().height);
    let area = Rect {
        x: frame.area().width.saturating_sub(width) / 2,
        y: frame.area().height.saturating_sub(height) / 2,
        width,
        height,
    };
    let lines: Vec<Line> = filter_help(help, &gui.help_filter)
        .into_iter()
        .map(|(key, what)| {
            Line::from(vec![
                Span::styled(format!("{key:<20}"), Style::new().fg(Color::Cyan)),
                Span::raw(what),
            ])
        })
        .collect();
    // A screen too low for all keys scrolls them.
    let room = usize::from(height.saturating_sub(2)).saturating_sub(filter_lines);
    let scroll = &mut gui.help_scroll;
    *scroll = (*scroll).min(lines.len().saturating_sub(room));
    let title = if lines.len() > room {
        " keys  j/k scroll "
    } else {
        " keys "
    };
    let mut shown: Vec<Line> = lines.into_iter().skip(*scroll).collect();
    if filtering {
        let cursor = if gui.help_typing { "_" } else { "" };
        let line = Line::styled(
            format!("/ {}{cursor}", gui.help_filter),
            Style::new().fg(Color::Yellow),
        );
        shown.insert(0, line);
    }
    let bottom = if gui.help_typing {
        " Enter, Esc: done "
    } else {
        " / filters, a click or any other key closes "
    };
    let block = Block::bordered().title(title).title_bottom(bottom);
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(shown).block(block), area);
    // All of it takes the click, as Esc: it ends the filter, else closes.
    gui.targets.clear();
    gui.targets.push(Target {
        area,
        keys: vec![plain(KeyCode::Esc)],
    });
}

/// Draw an open menu in the middle of the screen; returns the screen line
/// of each shown item.
pub fn draw_menu(frame: &mut Frame, menu: &Menu) -> Vec<(u16, usize)> {
    let shown = menu.shown();
    let widest = shown
        .iter()
        .map(|item| item.label.chars().count())
        .chain([menu.title.chars().count().saturating_add(2), 24])
        .max()
        .unwrap_or(24);
    let screen = frame.area();
    let width = u16::try_from(widest.saturating_add(4))
        .unwrap_or(u16::MAX)
        .min(screen.width);
    let filter_lines: u16 = if menu.filter.is_some() { 1 } else { 0 };
    let room = screen
        .height
        .saturating_sub(filter_lines.saturating_add(2))
        .max(1);
    let listed = u16::try_from(shown.len().max(1))
        .unwrap_or(u16::MAX)
        .min(room);
    let height = listed
        .saturating_add(2)
        .saturating_add(filter_lines)
        .min(screen.height);
    let area = Rect {
        x: screen.width.saturating_sub(width) / 2,
        y: screen.height.saturating_sub(height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, area);
    let block = Block::bordered().title(format!(" {} ", menu.title));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = Vec::new();
    if let Some(filter) = &menu.filter {
        lines.push(Line::from(vec![
            Span::styled("filter: ", dim()),
            Span::raw(filter.text.clone()),
        ]));
        let x = inner
            .x
            .saturating_add(8)
            .saturating_add(filter.cursor_column());
        frame.set_cursor_position((x, inner.y));
    }
    // Keep the selected item in view.
    let skip = menu
        .selected
        .saturating_sub(usize::from(listed).saturating_sub(1));
    let mut rows = Vec::new();
    if shown.is_empty() {
        lines.push(Line::styled(menu.none.clone(), dim()));
    }
    for (index, item) in shown
        .iter()
        .enumerate()
        .skip(skip)
        .take(usize::from(listed))
    {
        let mut style = if item.enabled { Style::new() } else { dim() };
        if index == menu.selected && item.enabled {
            style = style.add_modifier(Modifier::REVERSED);
        }
        let y = inner
            .y
            .saturating_add(u16::try_from(lines.len()).unwrap_or(u16::MAX));
        rows.push((y, index));
        lines.push(Line::styled(item.label.clone(), style));
    }
    frame.render_widget(Paragraph::new(lines), inner);
    rows
}

fn draw_cli(frame: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.gui.mode == Mode::Command;
    let text = app.gui.cli.input.text.clone();
    let mut label = cli::label(&text);
    let mut spans = Vec::new();
    if app.config.output_hidden
        && let Some(outcome) = app.unseen_outcome()
    {
        // The hidden panel has news: running, then green or red.
        let color = match outcome {
            None => Color::Yellow,
            Some(true) => Color::Green,
            Some(false) => Color::Red,
        };
        spans.push(Span::styled("\u{2022} ", Style::new().fg(color)));
        label.insert_str(0, "  ");
    }
    spans.push(Span::styled(
        cli::label(&text),
        Style::new().add_modifier(Modifier::BOLD),
    ));
    spans.push(Span::raw(" "));
    if text.is_empty() && !focused {
        let hint = if app.marked_repos().is_empty() {
            "mark repositories to run commands"
        } else {
            ": to type git arguments, ! for a shell line"
        };
        spans.push(Span::styled(hint, dim()));
    } else {
        spans.push(Span::raw(text));
        if focused && let Some(rest) = cli::suggestion(app) {
            spans.push(Span::styled(rest, dim()));
        }
    }
    let line = Line::from(spans);
    let used = u16::try_from(line.width()).unwrap_or(u16::MAX);
    frame.render_widget(Paragraph::new(line), area);
    if !focused {
        return;
    }
    // The keys to click, at the right end while the line leaves room.
    let (enter, esc) = if app.gui.cli.popup.is_some() {
        ("Enter: take", "Esc: close")
    } else {
        ("Enter: run", "Esc: board")
    };
    let wide =
        u16::try_from(enter.len().saturating_add(esc.len()).saturating_add(2)).unwrap_or(u16::MAX);
    if used.saturating_add(2).saturating_add(wide) <= area.width {
        let room = Rect {
            x: area.right().saturating_sub(wide),
            width: wide,
            ..area
        };
        let targets = &mut app.gui.targets;
        let room = button(frame, targets, room, enter, vec![plain(KeyCode::Enter)]);
        button(frame, targets, room, esc, vec![plain(KeyCode::Esc)]);
    }
    let start = u16::try_from(label.chars().count().saturating_add(1)).unwrap_or(u16::MAX);
    let x = area
        .x
        .saturating_add(start)
        .saturating_add(app.gui.cli.input.cursor_column());
    frame.set_cursor_position((x, area.y));
    let Some(popup) = app.gui.cli.popup else {
        return;
    };
    let rows = cli::rows(app);
    let height = u16::try_from(rows.len().clamp(1, 10))
        .unwrap_or(10)
        .saturating_add(2)
        .min(area.y);
    let popup_area = Rect {
        x: area.x,
        y: area.y.saturating_sub(height),
        width: area.width.min(80),
        height,
    };
    let listed = usize::from(height.saturating_sub(2));
    let selected = popup.selected.checked_rem(rows.len()).unwrap_or(0);
    let skip = selected.saturating_sub(listed.saturating_sub(1));
    let mut lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(skip)
        .take(listed)
        .map(|(i, row)| {
            let style = if i == selected {
                Style::new().add_modifier(Modifier::REVERSED)
            } else {
                Style::new()
            };
            let mut spans = vec![Span::styled(row.text.clone(), style)];
            if let Some(tag) = &row.tag {
                spans.push(Span::styled(format!("  {tag}"), warn()));
            }
            if let Some(description) = &row.description {
                spans.push(Span::styled(format!("  {description}"), dim()));
            }
            Line::from(spans)
        })
        .collect();
    if lines.is_empty() {
        lines.push(Line::styled("no matches", dim()));
    }
    let title = match popup.kind {
        cli::PopupKind::Completion => " complete ",
        cli::PopupKind::History => " history ",
    };
    frame.render_widget(Clear, popup_area);
    frame.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(title)),
        popup_area,
    );
    // A click on a row is the keys that go to it, and Enter.
    let shown = rows.len().saturating_sub(skip).min(listed);
    for (at, y) in (skip..skip.saturating_add(shown)).zip(popup_area.y.saturating_add(1)..) {
        let (step, steps) = if at < selected {
            (KeyCode::Up, selected.saturating_sub(at))
        } else {
            (KeyCode::Down, at.saturating_sub(selected))
        };
        let mut keys = vec![plain(step); steps];
        keys.push(plain(KeyCode::Enter));
        app.gui.targets.push(Target {
            area: Rect {
                x: popup_area.x.saturating_add(1),
                y,
                width: popup_area.width.saturating_sub(2),
                height: 1,
            },
            keys,
        });
    }
}

/// The question before a shell line, or a destructive command in more than
/// one repository, runs.
fn draw_confirm(frame: &mut Frame, app: &mut App) {
    let Some(pending) = &app.confirm else {
        return;
    };
    let names: Vec<String> = pending.repos.iter().map(|p| title(p)).collect();
    let (heading, question) = match (&pending.ask, &pending.job) {
        (Some((heading, question)), _) => (format!(" {heading} "), question.clone()),
        (None, Job::Shell(line)) => (
            " Shell command ".to_owned(),
            format!(
                "Run `{line}` with {} in {}?",
                cli::login_shell_name(),
                repositories(names.len())
            ),
        ),
        (
            None,
            Job::Git(_) | Job::Steps(_) | Job::Apply { .. } | Job::Meld { .. } | Job::BackToMain(_),
        ) => (
            " Destructive command ".to_owned(),
            format!(
                "Run `{}` in {}? This can discard work.",
                display(&pending.command),
                repositories(names.len())
            ),
        ),
    };
    let screen = frame.area();
    let width = 70.min(screen.width);
    let area = Rect {
        x: screen.width.saturating_sub(width) / 2,
        y: screen.height.saturating_sub(8) / 2,
        width,
        height: 8.min(screen.height),
    };
    let lines = vec![Line::raw(question), Line::styled(names.join(", "), dim())];
    let block = Block::bordered().title(heading);
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    // The keys to click stay on the last line, however the text wraps.
    let [text, keys] = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(inner);
    frame.render_widget(
        Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: true }),
        text,
    );
    app.gui.targets.clear();
    let targets = &mut app.gui.targets;
    let keys = button(
        frame,
        targets,
        keys,
        "Enter runs",
        vec![plain(KeyCode::Enter)],
    );
    button(
        frame,
        targets,
        keys,
        "Esc cancels",
        vec![plain(KeyCode::Esc)],
    );
}

/// The teach box: the git commands a built-in action runs, each with what
/// it does, before it runs.
fn draw_teach(frame: &mut Frame, app: &mut App) {
    let Some(ask) = &app.teach else {
        return;
    };
    let names: Vec<String> = ask.repos.iter().map(|p| title(p)).collect();
    let mut lines = vec![Line::styled(
        "Teach mode: the git commands this runs, once for each action.",
        dim(),
    )];
    for (command, what) in &ask.commands {
        lines.push(Line::styled(
            command.clone(),
            Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD),
        ));
        lines.push(Line::raw(what.clone()));
    }
    lines.push(Line::styled(names.join(", "), dim()));
    let screen = frame.area();
    let width = 90.min(screen.width);
    let inner_width = usize::from(width.saturating_sub(2)).max(1);
    // Each line takes as many rows as it wraps into.
    let rows: usize = lines
        .iter()
        .map(|line| line.width().div_ceil(inner_width).max(1))
        .sum();
    let wanted = u16::try_from(rows.saturating_add(3)).unwrap_or(u16::MAX);
    let height = wanted.min(screen.height);
    let area = Rect {
        x: screen.width.saturating_sub(width) / 2,
        y: screen.height.saturating_sub(height) / 2,
        width,
        height,
    };
    let block = Block::bordered().title(format!(" {} ", ask.lesson.title()));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let [text, keys] = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(inner);
    frame.render_widget(
        Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: false }),
        text,
    );
    app.gui.targets.clear();
    let targets = &mut app.gui.targets;
    let keys = button(
        frame,
        targets,
        keys,
        "Enter runs",
        vec![plain(KeyCode::Enter)],
    );
    button(
        frame,
        targets,
        keys,
        "Esc cancels",
        vec![plain(KeyCode::Esc)],
    );
}

fn draw_output(frame: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.gui.mode == Mode::Output;
    // The title names the panel's keys; a click on one is that key.
    let keys: &[(&str, KeyCode)] = if focused {
        &[
            ("Tab: board", KeyCode::Tab),
            ("e/E: pager", KeyCode::Char('e')),
            ("C: clear", KeyCode::Char('C')),
        ]
    } else {
        &[
            ("Tab: focus", KeyCode::Tab),
            ("o: hide", KeyCode::Char('o')),
        ]
    };
    let mut hint = " output".to_owned();
    let mut parts = Vec::new();
    for &(label, key) in keys {
        hint.push_str("  ");
        parts.push(Part::key(0, cols(&hint), cols(label), plain(key)));
        hint.push_str(label);
    }
    hint.push(' ');
    record(&mut app.gui, area, parts);
    let border = if focused {
        Style::new().fg(Color::Cyan)
    } else {
        dim()
    };
    let block = Block::new()
        .borders(Borders::TOP)
        .border_style(border)
        .title(hint);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let all = output::lines(app);
    let height = usize::from(inner.height);
    let at = output::cursor(app, all.len());
    // The cursor line stays in view; without a cursor the newest lines show.
    let mut top = app.gui.output_top.min(all.len().saturating_sub(height));
    if app.gui.output_cursor.is_none() {
        top = all.len().saturating_sub(height);
    } else if at < top {
        top = at;
    } else if at >= top.saturating_add(height) {
        top = at.saturating_add(1).saturating_sub(height);
    }
    let lines: Vec<Line> = all
        .iter()
        .enumerate()
        .skip(top)
        .take(height)
        .map(|(i, line)| line.to_line(focused && i == at))
        .collect();
    let empty = lines.is_empty();
    frame.render_widget(Paragraph::new(lines), inner);
    if empty {
        frame.render_widget(Paragraph::new("No commands yet.").style(dim()), inner);
    }
    app.gui.output_top = top;
    app.gui.output_area = inner;
    app.output_shown();
}

/// A question that wants a line of text, in the middle of the screen.
pub fn draw_prompt(frame: &mut Frame, targets: &mut Vec<Target>, title: &str, input: &Input) {
    let screen = frame.area();
    let width = 60.min(screen.width);
    let area = Rect {
        x: screen.width.saturating_sub(width) / 2,
        y: screen.height.saturating_sub(4) / 2,
        width,
        height: 4.min(screen.height),
    };
    frame.render_widget(Clear, area);
    let block = Block::bordered().title(format!(" {title} "));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [text, keys] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(inner);
    frame.render_widget(Paragraph::new(input.text.clone()), text);
    targets.clear();
    let keys = button(
        frame,
        targets,
        keys,
        "Enter: done",
        vec![plain(KeyCode::Enter)],
    );
    button(
        frame,
        targets,
        keys,
        "Esc: cancel",
        vec![plain(KeyCode::Esc)],
    );
    frame.set_cursor_position((inner.x.saturating_add(input.cursor_column()), inner.y));
}

fn draw_favorite_form(frame: &mut Frame, app: &mut App, form: &super::favorites::Form) {
    let screen = frame.area();
    let width = 66.min(screen.width);
    let area = Rect {
        x: screen.width.saturating_sub(width) / 2,
        y: screen.height.saturating_sub(7) / 2,
        width,
        height: 7.min(screen.height),
    };
    let title = match app.favorite_dialog.as_ref().and_then(|d| d.editing) {
        Some(_) => " edit favorite ",
        None => " new favorite ",
    };
    frame.render_widget(Clear, area);
    let block = Block::bordered().title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(super::favorites::form_lines(app, form)),
        inner,
    );
    let arrows = super::favorites::arrow_targets(app, form, inner);
    app.gui.targets.clear();
    app.gui.targets.extend(arrows);
    // The keys to click, under the fields and the preview.
    let keys = Rect {
        y: inner.y.saturating_add(4),
        height: 1,
        ..inner
    }
    .intersection(inner);
    let targets = &mut app.gui.targets;
    let keys = button(
        frame,
        targets,
        keys,
        "Tab: next field",
        vec![plain(KeyCode::Tab)],
    );
    let keys = button(
        frame,
        targets,
        keys,
        "Enter: save",
        vec![plain(KeyCode::Enter)],
    );
    let keys = button(
        frame,
        targets,
        keys,
        "Esc: cancel",
        vec![plain(KeyCode::Esc)],
    );
    frame.render_widget(Span::styled("\u{2190}/\u{2192}: change", dim()), keys);
    if form.field == super::favorites::Field::Name {
        let x = inner
            .x
            .saturating_add(7)
            .saturating_add(form.name.cursor_column());
        frame.set_cursor_position((x, inner.y));
    }
}
