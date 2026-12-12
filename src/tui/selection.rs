//! Selecting text in the right pane of the repository view to copy it
//! ([mgit-1097](https://github.com/paxel/multigit/issues/182)): a mouse
//! drag selects characters from cell to cell across rows, as in an editor,
//! and copies them on release; Shift and the arrows select whole lines;
//! `y` and the pane's right-click menu copy what is selected, or the whole
//! pane while nothing is.

use super::App;
use super::actions::{Action, copy};
use super::board::cols;
use super::commits::PaneRow;
use super::repo::pane_rows;
use super::widgets::{Item, Menu};
use crate::app::TextOf;
use crate::domain::details::{DiffTarget, RepoTab};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;

/// A place in the pane: its row among all of the pane's rows, and the
/// column of a cell in that row.
pub type Place = (usize, usize);

/// What the pane showed: the tab, what is picked in it and how many rows
/// it had (folding and the tree change them).
pub type Shown = (RepoTab, Option<DiffTarget>, usize);

/// A selection in the right pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// What the pane showed when it was made; anything else drops it.
    pub of: Shown,
    /// Where it started.
    pub anchor: Place,
    /// Where it ends now.
    pub head: Place,
    /// Whole rows (Shift and the arrows) rather than characters (a drag).
    pub lines: bool,
}

impl Selection {
    /// Its first and its last place.
    fn ends(&self) -> (Place, Place) {
        if self.head < self.anchor {
            (self.head, self.anchor)
        } else {
            (self.anchor, self.head)
        }
    }

    /// The cells of row `row` it covers, the last one included; `None`
    /// when it does not reach that row.
    pub fn cells(&self, row: usize) -> Option<(usize, usize)> {
        let ((first, from), (last, to)) = self.ends();
        if row < first || row > last {
            return None;
        }
        if self.lines {
            return Some((0, usize::MAX));
        }
        let from = if row == first { from } else { 0 };
        let to = if row == last { to } else { usize::MAX };
        Some((from, to))
    }

    /// The selected text of `rows`, one line for each row it reaches.
    pub fn text(&self, rows: &[PaneRow]) -> String {
        rows.iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let (from, to) = self.cells(i)?;
                Some(cut(&row.line, from, to))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The characters of `line` that start in the cells `from` to `to`.
fn cut(line: &Line, from: usize, to: usize) -> String {
    let mut at = 0usize;
    let mut out = String::new();
    for grapheme in line.styled_graphemes(Style::new()) {
        if (from..=to).contains(&at) {
            out.push_str(grapheme.symbol);
        }
        at = at.saturating_add(cols(grapheme.symbol));
    }
    out
}

/// Whether the right pane of the shown tab selects text: the Commits
/// tab's, the commit pane of Branches
/// ([mgit-1096](https://github.com/paxel/multigit/issues/181)) and the
/// Files tab's ([mgit-1091](https://github.com/paxel/multigit/issues/176)).
pub fn offered(app: &App) -> bool {
    app.repo_view
        .as_ref()
        .is_some_and(|v| matches!(v.tab, RepoTab::Commits | RepoTab::Branches | RepoTab::Files))
}

/// What the pane shows now.
fn shown(app: &App) -> Option<Shown> {
    let view = app.repo_view.as_ref()?;
    Some((view.tab, view.selected.clone(), pane_rows(view).len()))
}

/// The selection, while the pane shows what it was made on.
pub fn current(app: &App) -> Option<&Selection> {
    let selection = app.gui.pane_selection.as_ref()?;
    (Some(&selection.of) == shown(app).as_ref()).then_some(selection)
}

/// Drop the selection.
pub fn clear(app: &mut App) {
    app.gui.pane_selection = None;
}

/// The selected text; a selection of blank cells has none.
pub fn text(app: &App) -> Option<String> {
    let selection = current(app)?;
    let view = app.repo_view.as_ref()?;
    Some(selection.text(&pane_rows(view))).filter(|text| !text.is_empty())
}

/// What `y` and Copy copy: the selection, else the whole pane.
pub fn copy_text(app: &App) -> Option<String> {
    text(app).or_else(|| app.text_of(&TextOf::Pane))
}

/// The pane's right-click menu: Copy, as `y`.
pub fn menu(app: &App) -> Menu {
    let item = match copy_text(app) {
        Some(text) => Item::new("Copy", Action::Copy(text)),
        None => Item::disabled("Copy (nothing to copy)"),
    };
    Menu::new("pane", vec![item])
}

/// Shift and an arrow move the pane's cursor from row `from` to row `to`:
/// the selected lines reach to `to`, from where the first of them started.
pub fn extend_lines(app: &mut App, from: usize, to: usize) {
    if !offered(app) {
        return;
    }
    let Some(of) = shown(app) else {
        return;
    };
    let anchor = match current(app) {
        Some(selection) if selection.lines => selection.anchor,
        _ => (from, 0),
    };
    app.gui.pane_selection = Some(Selection {
        of,
        anchor,
        head: (to, 0),
        lines: true,
    });
}

/// The place in the pane of the screen cell `(x, y)`; a cell above or
/// below the pane counts as its first or last line.
fn place(app: &App, (x, y): (u16, u16)) -> Place {
    let area = app.gui.pane_area;
    let last = area.bottom().saturating_sub(1).max(area.y);
    let row = y.clamp(area.y, last).saturating_sub(area.y);
    let column = x.saturating_sub(area.x);
    (
        app.gui.pane_scroll.saturating_add(usize::from(row)),
        usize::from(column),
    )
}

/// The mouse in the view, before the rest of the view takes it. A left
/// press in a pane that selects waits for its release and a drag from it
/// selects; the release copies what was dragged over, or else is the
/// click on where it was pressed. Returns what is left for the view.
pub fn mouse(app: &mut App, mouse: MouseEvent) -> Option<MouseEvent> {
    let at = (mouse.column, mouse.row);
    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left)
            if offered(app) && app.gui.pane_area.contains(at.into()) =>
        {
            app.gui.pane_press = Some((at, place(app, at)));
            clear(app);
            None
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            let (_, anchor) = app.gui.pane_press?;
            let head = place(app, at);
            app.gui.pane_selection = shown(app).filter(|_| anchor != head).map(|of| Selection {
                of,
                anchor,
                head,
                lines: false,
            });
            None
        }
        MouseEventKind::Up(MouseButton::Left) => {
            let ((column, row), _) = app.gui.pane_press.take()?;
            // A drag over blank cells copies nothing and clicks nowhere.
            if current(app).is_some() {
                match text(app) {
                    Some(text) => copy(app, text),
                    None => clear(app),
                }
                return None;
            }
            Some(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: mouse.modifiers,
            })
        }
        _ => Some(mouse),
    }
}

/// Show the selection reversed in the pane's `rows` drawn into `area` from
/// row `scroll` on: characters as far as the text goes, whole lines over
/// the pane's width.
pub fn draw(app: &App, buffer: &mut Buffer, area: Rect, scroll: usize, rows: &[PaneRow]) {
    let Some(selection) = current(app) else {
        return;
    };
    let shown = rows.iter().enumerate().skip(scroll);
    for (y, (i, row)) in (area.y..area.bottom()).zip(shown) {
        let Some((from, to)) = selection.cells(i) else {
            continue;
        };
        let end = if selection.lines {
            usize::from(area.width)
        } else {
            row.line.width()
        };
        let to = to.saturating_add(1).min(end);
        for column in from..to {
            let x = area
                .x
                .saturating_add(u16::try_from(column).unwrap_or(u16::MAX));
            if x >= area.right() {
                break;
            }
            // Characters stand out on the pane cursor's reversed row too;
            // lines, whose last one is that row, are all reversed.
            if let Some(cell) = buffer.cell_mut((x, y)) {
                if selection.lines {
                    cell.modifier.insert(Modifier::REVERSED);
                } else {
                    cell.modifier.toggle(Modifier::REVERSED);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::text::Span;

    fn rows(texts: &[&str]) -> Vec<PaneRow> {
        texts
            .iter()
            .map(|t| PaneRow::text(Line::from(vec![Span::raw((*t).to_owned())])))
            .collect()
    }

    fn selection(anchor: Place, head: Place, lines: bool) -> Selection {
        Selection {
            of: (RepoTab::Commits, None, 0),
            anchor,
            head,
            lines,
        }
    }

    #[test]
    fn characters_go_from_cell_to_cell_across_rows_either_way() {
        let rows = rows(&["hello world", "second", "third line"]);
        let forward = selection((0, 6), (2, 4), false);
        assert_eq!(forward.text(&rows), "world\nsecond\nthird");
        let back = selection((2, 4), (0, 6), false);
        assert_eq!(back.text(&rows), forward.text(&rows));
        assert_eq!(selection((1, 1), (1, 3), false).text(&rows), "eco");
    }

    #[test]
    fn lines_are_whole_rows() {
        let rows = rows(&["one", "two", "three"]);
        assert_eq!(selection((2, 0), (1, 0), true).text(&rows), "two\nthree");
    }

    #[test]
    fn wide_characters_take_their_cells() {
        // The arrow is one cell, the ideograph two.
        let rows = rows(&["\u{25be} \u{6f22}x"]);
        assert_eq!(selection((0, 2), (0, 4), false).text(&rows), "\u{6f22}x");
        assert_eq!(selection((0, 3), (0, 4), false).text(&rows), "x");
    }
}
