//! Drawing the board: a table with one row per repository, the full card of
//! the selected row under it, and a status line.

use super::App;
use super::cli;
use super::output;
use super::state::{Mode, selected_index};
use super::widgets::{Input, Menu, Target, button, plain};
use crate::app::{Card, MarkBy};
use crate::domain::command::{Job, display};
use crate::domain::naming::title;
use crate::domain::remote::short_url;
use crate::domain::repo::Snapshot;
use crate::domain::status::{Head, RepoState, Upstream};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState};

/// Columns of the Kawaii theme's critters in front of the rows.
pub const KAWAII_WIDTH: u16 = 16;

/// Lines of the detail strip, its frame included.
const DETAIL_HEIGHT: u16 = 8;

/// The keys, as the help shows them.
pub const HELP: &[(&str, &str)] = &[
    ("j / k, arrows", "select a row (the wheel too)"),
    ("g / G, Home / End", "first / last row"),
    ("space, click", "mark or unmark the row"),
    ("Enter, double click", "open the repository view"),
    ("  1 .. 5", "tabs Files, Commits, Graph, Stash, Reflog"),
    ("  j / k, Enter", "move / pick or fold (a click too)"),
    ("  J / K, PgDn / PgUp", "scroll the right pane"),
    ("  [ / ]", "back / forward"),
    ("  r / y / Esc", "refresh / copy the pane / close"),
    ("  Tab", "keys to the right pane and back"),
    ("  c / p", "a commit's values to copy / its parents"),
    ("  `", "file lists: a tree of folders or flat"),
    ("  space / d", "Files: stage or unstage / discard"),
    ("  e", "edit the file in $EDITOR (in the pane too)"),
    ("  c", "Files: commit what is staged (Ctrl+S sends)"),
    (
        "  space / P / d",
        "Stash: apply / pop / drop (right click: menu)",
    ),
    (
        "  o",
        "Graph: check out the branch or commit (right click: menu)",
    ),
    ("  a", "apply the picked commit to other repositories"),
    ("  right click", "Files: stage, unstage, discard"),
    ("a d b p", "mark all / dirty / behind / ahead"),
    (
        "Alt+a d b p",
        "mark the opposite: none / not dirty / not behind / not ahead",
    ),
    ("A D B P", "show all / only dirty / behind / ahead"),
    ("/", "filter by name (Enter, Esc: done)"),
    ("s", "sort"),
    ("x, right click", "the row's menu: copy, and more"),
    ("f", "favorites: show, edit, add marked, delete"),
    ("+", "add a repository or scan a folder"),
    ("S", "Settings and About"),
    ("1 .. 9", "run that card button on the row"),
    ("m", "run a card button on all marked rows"),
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
    ("?", "show or hide this help (the wheel too)"),
    ("q", "quit"),
];

/// Draw everything.
pub fn draw(frame: &mut Frame, app: &mut App) {
    app.gui.targets.clear();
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
    if app.confirm.is_some() {
        draw_confirm(frame, app);
    }
    if app.gui.help {
        draw_help(frame, &mut app.gui.help_scroll, &mut app.gui.targets);
    }
    if app.is_kawaii() {
        super::kawaii::tint(frame.buffer_mut());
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
    let (lines, filter_start, filter_end) = toolbar_lines(app);
    frame.render_widget(Paragraph::new(lines), top);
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
    if let (Mode::Filter, Some((x, y))) = (&app.gui.mode, app.gui.filter_clear_at) {
        // While the field has the keys the x is its Ctrl+U.
        app.gui.targets.push(Target {
            area: Rect::new(x, y, 1, 1),
            keys: vec![KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)],
        });
    }
    // The field's key to click, after the x; drawn once the rest is dimmed.
    let filter_keys = Rect {
        x: filter_end.saturating_add(4),
        y: top.y,
        width: top.right().saturating_sub(filter_end.saturating_add(4)),
        height: 1,
    }
    .intersection(top);
    if let Some(apply) = &app.apply {
        let bar = Line::from(vec![
            Span::styled("Apply ", Style::new().add_modifier(Modifier::BOLD)),
            Span::styled(apply.title.clone(), Style::new().fg(Color::Yellow)),
            Span::raw(format!(" from {} to the marked rows", title(&apply.source))),
            Span::styled("   Ctrl+S applies  Esc cancels", dim()),
        ]);
        frame.render_widget(Paragraph::new(bar), apply_line);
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
    if app.gui.mode == Mode::Filter {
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

/// The two toolbar lines, and where in the first the filter field (its `/`
/// and text) starts and ends.
fn toolbar_lines(app: &App) -> (Vec<Line<'static>>, usize, usize) {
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
    first.push(Span::styled(format!("  sort: {}", app.sort.label()), dim()));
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
    }
    let filter_end = Line::from(first.clone()).width();
    if !app.filter.is_empty() {
        // A click on it clears the filter.
        first.push(Span::styled(" x", dim()));
    } else if !filtering {
        first.push(Span::styled("   ? keys  q quit", dim()));
    }
    let mut second = vec![Span::styled("mark a d b p  filter ", dim())];
    for (key, by) in [
        ('A', MarkBy::All),
        ('D', MarkBy::Dirty),
        ('B', MarkBy::Behind),
        ('P', MarkBy::Ahead),
    ] {
        second.push(filter_button(app, key, by));
        second.push(Span::raw(" "));
    }
    (
        vec![Line::from(first), Line::from(second)],
        filter_start,
        filter_end,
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
        RepoState::Normal => {}
    }
    text
}

/// Unpushed and unpulled commits, or why there are none to count.
pub fn sync_text(snap: &Snapshot) -> String {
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
                Cell::from(sync_text(snap)),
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
    if kawaii {
        names.insert(0, "");
        widths.insert(0, Constraint::Length(KAWAII_WIDTH));
    }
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
}

/// The full card of a repository, as lines.
pub fn detail_lines(app: &App, card: &Card) -> Vec<Line<'static>> {
    let mut first = vec![
        Span::styled(title(&card.path), Style::new().add_modifier(Modifier::BOLD)),
        Span::styled(format!("  {}", card.path.display()), dim()),
    ];
    for index in crate::domain::favorites::favorites_of(&app.config.favorites, &card.path) {
        if let Some(favorite) = app.config.favorites.get(index) {
            first.push(Span::raw(" "));
            first.push(super::favorites::chip(
                favorite,
                app.active_favorite == Some(index),
            ));
        }
    }
    // The card buttons with their keys.
    for (key, button) in (1..=9).zip(&app.config.buttons) {
        first.push(Span::styled(
            format!("  {key}"),
            Style::new().fg(Color::Cyan),
        ));
        first.push(Span::raw(format!(" {}", button.label)));
    }
    let mut lines = vec![Line::from(first)];
    let snap = match &card.probe {
        None => {
            lines.push(Line::styled("loading", dim()));
            return lines;
        }
        Some(Err(e)) => {
            lines.push(Line::styled(e.to_string(), bad()));
            return lines;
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
        Span::raw(format!("   {}", sync_text(snap))),
    ];
    let (last, style) = last_text(card, app.is_busy(&card.path));
    if !last.is_empty() {
        status.push(Span::styled(format!("   last command: {last}"), style));
    }
    lines.push(Line::from(status));
    let mut remote = vec![label("remote")];
    match snap.remote() {
        Some(r) => remote.push(Span::raw(short_url(&r.url))),
        None if snap.remotes.is_empty() => remote.push(Span::styled("no remote", dim())),
        None => remote.push(Span::styled("no remote for this branch", dim())),
    }
    if let Some(push) = snap.push_remote() {
        remote.push(Span::styled(format!("  push: {}", push.name), warn()));
    }
    for chip in &card.chips {
        remote.push(Span::raw("  "));
        remote.push(Span::styled(chip.text.clone(), light_style(chip.light)));
    }
    lines.push(Line::from(remote));
    if let Some(error) = &card.fetch_error {
        lines.push(Line::styled(error.card_text(), bad()));
    }
    lines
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

fn draw_detail(frame: &mut Frame, app: &App, area: Rect) {
    let block = Block::new().borders(Borders::TOP).border_style(dim());
    let selected = selected_index(app).and_then(|i| app.shown_cards().into_iter().nth(i));
    let lines = match selected {
        Some(card) => detail_lines(app, card),
        None => Vec::new(),
    };
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn status_line(app: &App) -> Line<'static> {
    match app.toasts.last() {
        Some(toast) => Line::styled(toast.text.clone(), warn()),
        None => Line::default(),
    }
}

fn draw_help(frame: &mut Frame, scroll: &mut usize, targets: &mut Vec<Target>) {
    let width = 64.min(frame.area().width);
    let height = u16::try_from(HELP.len())
        .unwrap_or(u16::MAX)
        .saturating_add(2)
        .min(frame.area().height);
    let area = Rect {
        x: frame.area().width.saturating_sub(width) / 2,
        y: frame.area().height.saturating_sub(height) / 2,
        width,
        height,
    };
    let lines: Vec<Line> = HELP
        .iter()
        .map(|(key, what)| {
            Line::from(vec![
                Span::styled(format!("{key:<20}"), Style::new().fg(Color::Cyan)),
                Span::raw(*what),
            ])
        })
        .collect();
    // A screen too low for all keys scrolls them.
    let room = usize::from(height.saturating_sub(2));
    *scroll = (*scroll).min(lines.len().saturating_sub(room));
    let title = if lines.len() > room {
        " keys  j/k scroll "
    } else {
        " keys "
    };
    let shown: Vec<Line> = lines.into_iter().skip(*scroll).collect();
    let block = Block::bordered()
        .title(title)
        .title_bottom(" a click or any other key closes ");
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(shown).block(block), area);
    // All of it takes the click, as any key closes it.
    targets.clear();
    targets.push(Target {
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
        .chain([menu.title.chars().count() + 2, 24])
        .max()
        .unwrap_or(24);
    let screen = frame.area();
    let width = u16::try_from(widest + 4)
        .unwrap_or(u16::MAX)
        .min(screen.width);
    let filter_lines: u16 = if menu.filter.is_some() { 1 } else { 0 };
    let room = screen.height.saturating_sub(2 + filter_lines).max(1);
    let listed = u16::try_from(shown.len().max(1))
        .unwrap_or(u16::MAX)
        .min(room);
    let height = (listed + 2 + filter_lines).min(screen.height);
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
    let wide = u16::try_from(enter.len() + esc.len() + 2).unwrap_or(u16::MAX);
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
    let start = u16::try_from(label.chars().count() + 1).unwrap_or(u16::MAX);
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
    let selected = popup.selected % rows.len().max(1);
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
            (KeyCode::Up, selected - at)
        } else {
            (KeyCode::Down, at - selected)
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
        (None, Job::Git(_) | Job::Steps(_) | Job::Apply { .. }) => (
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

fn draw_output(frame: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.gui.mode == Mode::Output;
    let hint = if focused {
        " output  Tab: board  e/E: pager  C: clear "
    } else {
        " output  Tab: focus  o: hide "
    };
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
    } else if at >= top + height {
        top = at + 1 - height;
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
