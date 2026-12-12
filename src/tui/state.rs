//! What only the terminal front end keeps beside the board.

use super::App;
use super::actions::Prompt;
use super::cli::Cli;
use super::favorites::Form;
use super::widgets::{Menu, Spot, Target};
use crate::domain::details::RepoTab;
use ratatui::layout::Rect;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

/// The terminal's own state: selection, what has the keys, what was drawn
/// where (for the mouse).
#[derive(Debug, Clone, PartialEq)]
pub struct Tui {
    /// The user asked to quit.
    pub quit: bool,
    /// The terminal has focus; it says so only when it reports focus.
    pub focused: bool,
    /// The selected row, by repository; `None` picks the first shown.
    pub selected: Option<PathBuf>,
    /// The key help is shown over the board.
    pub help: bool,
    /// Where the board's rows were drawn last: their screen line and
    /// repository, for clicks.
    pub rows_at: Vec<(u16, PathBuf)>,
    /// The table's first shown row, so the selection stays in view.
    pub offset: usize,
    /// The table's area as last drawn.
    pub table: Rect,
    /// What has the keys.
    pub mode: Mode,
    /// Where the open menu's items were drawn: screen line and position
    /// among the shown items.
    pub menu_rows: Vec<(u16, usize)>,
    /// What was drawn to be clicked, in drawing order; each frame starts
    /// with none, and so does each dialog over what lies under it.
    pub targets: Vec<Target>,
    /// What the board drew to take a right click, as `targets`.
    pub right_targets: Vec<Target>,
    /// What the board drew to be clicked that no key does.
    pub spots: Vec<Spot>,
    /// The command line.
    pub cli: Cli,
    /// The folded sections of the output panel: run and repository.
    pub folded: HashSet<(u64, PathBuf)>,
    /// The output panel's cursor line; `None` follows the newest line.
    pub output_cursor: Option<usize>,
    /// The output panel's lines as last drawn, its frame left out.
    pub output_area: Rect,
    /// The first output line drawn.
    pub output_top: usize,
    /// Texts for the clipboard, sent to the terminal with the next frame.
    pub copies: Vec<String>,
    /// Where the favorites line was drawn: its screen line, and each
    /// favorite's first and past-last column.
    pub favorites_at: (u16, Vec<(u16, u16, usize)>),
    /// Where the x that clears the filter was drawn: its column and screen
    /// line; `None` without filter text.
    pub filter_clear_at: Option<(u16, u16)>,
    /// The repository view's cursor row in each tab.
    pub view_cursor: HashMap<RepoTab, usize>,
    /// How far the repository view's right pane is scrolled.
    pub pane_scroll: usize,
    /// The repository view's list as last drawn, its frame left out.
    pub list_area: Rect,
    /// The list's first drawn row.
    pub list_top: usize,
    /// The repository view's right pane as last drawn, its frame left out.
    pub pane_area: Rect,
    /// The last click on a board row, for a double click.
    pub last_click: Option<(PathBuf, Instant)>,
    /// The last click on a folder of the Files tab, for a double click.
    pub last_folder_click: Option<(String, Instant)>,
    /// The repository view's right pane has the keys.
    pub pane_focus: bool,
    /// The right pane's cursor row while it has the keys.
    pub pane_cursor: usize,
    /// What is selected in the right pane to copy.
    pub pane_selection: Option<super::selection::Selection>,
    /// Where the left button went down in the right pane and is still
    /// down, on screen and in the pane: its release copies a drag or
    /// clicks there.
    pub pane_press: Option<((u16, u16), super::selection::Place)>,
    /// The column of the Branches tab that has the keys.
    pub branch_column: usize,
    /// The cursor row of each column of the Branches tab.
    pub branch_cursor: [usize; 3],
    /// Each column of the Branches tab as last drawn, its frame left out.
    pub branch_areas: [Rect; 3],
    /// The first drawn row of each column of the Branches tab.
    pub branch_tops: [usize; 3],
    /// The remote's name over the right column of the Branches tab.
    pub branch_heading: Rect,
    /// How far the key help is scrolled.
    pub help_scroll: usize,
    /// The text that filters the key help's lines.
    pub help_filter: String,
    /// The key help's filter has the keys.
    pub help_typing: bool,
    /// The Settings page's cursor row.
    pub settings_cursor: usize,
    /// The cursor in the commit dialog's text, a byte position; past the
    /// end puts it at the end.
    pub commit_cursor: usize,
}

/// What has the keys.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Mode {
    /// The board: plain keys are shortcuts.
    #[default]
    Board,
    /// The filter field, which `app.filter` holds.
    Filter,
    /// A list to pick from.
    Menu(Menu),
    /// The command line.
    Command,
    /// The output panel.
    Output,
    /// A question that wants a line of text.
    Prompt(Prompt),
    /// The form for a favorite's name, color and emoji.
    Favorite(Form),
}

impl Default for Tui {
    fn default() -> Self {
        Self {
            quit: false,
            focused: true,
            selected: None,
            help: false,
            rows_at: Vec::new(),
            offset: 0,
            table: Rect::default(),
            mode: Mode::Board,
            menu_rows: Vec::new(),
            targets: Vec::new(),
            right_targets: Vec::new(),
            spots: Vec::new(),
            cli: Cli::default(),
            folded: HashSet::new(),
            output_cursor: None,
            output_area: Rect::default(),
            output_top: 0,
            copies: Vec::new(),
            favorites_at: (0, Vec::new()),
            filter_clear_at: None,
            view_cursor: HashMap::new(),
            pane_scroll: 0,
            list_area: Rect::default(),
            list_top: 0,
            pane_area: Rect::default(),
            last_click: None,
            last_folder_click: None,
            pane_focus: false,
            pane_cursor: 0,
            pane_selection: None,
            pane_press: None,
            branch_column: 0,
            branch_cursor: [0; 3],
            branch_areas: [Rect::default(); 3],
            branch_tops: [0; 3],
            branch_heading: Rect::default(),
            help_scroll: 0,
            help_filter: String::new(),
            help_typing: false,
            settings_cursor: 0,
            commit_cursor: 0,
        }
    }
}

/// The repositories of the shown rows, in board order.
pub fn shown(app: &App) -> Vec<PathBuf> {
    app.shown_cards()
        .into_iter()
        .map(|c| c.path.clone())
        .collect()
}

/// Position of the selected row among the shown ones: the remembered
/// repository while it is shown, the first row otherwise. `None` on an
/// empty board.
pub fn selected_index(app: &App) -> Option<usize> {
    let shown = shown(app);
    if shown.is_empty() {
        return None;
    }
    let at = app
        .gui
        .selected
        .as_ref()
        .and_then(|sel| shown.iter().position(|p| p == sel));
    Some(at.unwrap_or(0))
}

/// The selected repository, if any row is shown.
pub fn selected(app: &App) -> Option<PathBuf> {
    let index = selected_index(app)?;
    shown(app).into_iter().nth(index)
}

/// Move the selection by `delta` rows, stopping at the ends.
pub fn move_selection(app: &mut App, delta: isize) {
    let shown = shown(app);
    let Some(index) = selected_index(app) else {
        return;
    };
    let last = shown.len().saturating_sub(1);
    let next = index.saturating_add_signed(delta).min(last);
    app.gui.selected = shown.into_iter().nth(next);
}

/// Select the first (`false`) or the last (`true`) row.
pub fn select_end(app: &mut App, last: bool) {
    let shown = shown(app);
    app.gui.selected = if last {
        shown.last().cloned()
    } else {
        shown.first().cloned()
    };
}
