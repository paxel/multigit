//! The terminal's small building blocks: a line of text being edited and a
//! list to pick from.

use super::actions::Action;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;

/// Something drawn that takes a click: where it is, and the keys the click
/// stands for, so the mouse does what the keys do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub area: Rect,
    pub keys: Vec<KeyEvent>,
}

/// Something drawn whose click is no key: the button it takes, and what the
/// click does.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub area: Rect,
    pub button: MouseButton,
    pub action: Action,
}

/// The key without modifiers.
pub fn plain(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

/// Draw `label` at the start of the line `room` as something to click, and
/// record the keys a click on it stands for. Returns the room after it,
/// two columns on.
pub fn button(
    frame: &mut Frame,
    targets: &mut Vec<Target>,
    room: Rect,
    label: &str,
    keys: Vec<KeyEvent>,
) -> Rect {
    let span = Span::styled(label.to_owned(), Style::new().add_modifier(Modifier::BOLD));
    let width = u16::try_from(span.width()).unwrap_or(u16::MAX);
    let area = Rect {
        width: width.min(room.width),
        height: room.height.min(1),
        ..room
    }
    .intersection(frame.area());
    frame.render_widget(span, area);
    if !area.is_empty() {
        targets.push(Target { area, keys });
    }
    let used = width.saturating_add(2).min(room.width);
    Rect {
        x: room.x.saturating_add(used),
        width: room.width.saturating_sub(used),
        ..room
    }
}

/// The keys of the target at this screen cell; of the one drawn last where
/// several lie there.
pub fn target_at(targets: &[Target], column: u16, row: u16) -> Option<Vec<KeyEvent>> {
    targets
        .iter()
        .rev()
        .find(|target| target.area.contains((column, row).into()))
        .map(|target| target.keys.clone())
}

/// A line of text being edited, with a cursor (a byte position on a char
/// boundary).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Input {
    pub text: String,
    pub cursor: usize,
}

impl Input {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            cursor: text.len(),
            text,
        }
    }

    /// Replace the text; the cursor goes to `cursor`, or the end.
    pub fn set(&mut self, text: impl Into<String>, cursor: Option<usize>) {
        self.text = text.into();
        let at = cursor.unwrap_or(self.text.len()).min(self.text.len());
        self.cursor = if self.text.is_char_boundary(at) {
            at
        } else {
            self.text.len()
        };
    }

    fn prev_boundary(&self) -> usize {
        self.text
            .get(..self.cursor)
            .and_then(|s| s.char_indices().next_back())
            .map_or(0, |(i, _)| i)
    }

    fn next_boundary(&self) -> usize {
        self.text
            .get(self.cursor..)
            .and_then(|s| s.chars().next())
            .map_or(self.cursor, |c| self.cursor.saturating_add(c.len_utf8()))
    }

    /// Apply an editing key; `false` when the key is no editing key.
    pub fn edit(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('u') if ctrl => {
                self.text.replace_range(..self.cursor, "");
                self.cursor = 0;
            }
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = self.text.len(),
            KeyCode::Char(c) if !ctrl => {
                self.text.insert(self.cursor, c);
                self.cursor = self.cursor.saturating_add(c.len_utf8());
            }
            KeyCode::Backspace => {
                let start = self.prev_boundary();
                self.text.replace_range(start..self.cursor, "");
                self.cursor = start;
            }
            KeyCode::Delete => {
                let end = self.next_boundary();
                self.text.replace_range(self.cursor..end, "");
            }
            KeyCode::Left => self.cursor = self.prev_boundary(),
            KeyCode::Right => self.cursor = self.next_boundary(),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            _ => return false,
        }
        true
    }

    /// Columns from the start of the text to the cursor.
    pub fn cursor_column(&self) -> u16 {
        let chars = self
            .text
            .get(..self.cursor)
            .map_or(0, |s| s.chars().count());
        u16::try_from(chars).unwrap_or(u16::MAX)
    }
}

/// One entry of a [`Menu`].
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub label: String,
    pub action: Action,
    /// Greyed out and not picked.
    pub enabled: bool,
}

impl Item {
    pub fn new(label: impl Into<String>, action: Action) -> Self {
        Self {
            label: label.into(),
            action,
            enabled: true,
        }
    }

    pub fn disabled(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action: Action::Nothing,
            enabled: false,
        }
    }
}

/// A list to pick one entry from, over the board.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub title: String,
    pub items: Vec<Item>,
    /// Position among the shown items.
    pub selected: usize,
    /// The filter field, for long lists; `None` without one.
    pub filter: Option<Input>,
    /// Shown when no item fits the filter.
    pub none: String,
}

impl Menu {
    pub fn new(title: impl Into<String>, items: Vec<Item>) -> Self {
        let mut menu = Self {
            title: title.into(),
            items,
            selected: 0,
            filter: None,
            none: "nothing".to_owned(),
        };
        menu.selected = menu.first_enabled();
        menu
    }

    /// The same with a filter field.
    pub fn filtered(mut self, none: impl Into<String>) -> Self {
        self.filter = Some(Input::default());
        self.none = none.into();
        self
    }

    fn first_enabled(&self) -> usize {
        self.shown()
            .iter()
            .position(|item| item.enabled)
            .unwrap_or(0)
    }

    /// The items that fit the filter (case ignored).
    pub fn shown(&self) -> Vec<&Item> {
        let needle = self
            .filter
            .as_ref()
            .map(|f| f.text.to_lowercase())
            .unwrap_or_default();
        self.items
            .iter()
            .filter(|item| needle.is_empty() || item.label.to_lowercase().contains(&needle))
            .collect()
    }

    /// Move the selection to the next enabled item in direction `down`.
    pub fn step(&mut self, down: bool) {
        let enabled: Vec<bool> = self.shown().iter().map(|item| item.enabled).collect();
        let mut at = self.selected;
        for _ in 0..enabled.len() {
            at = if down {
                at.saturating_add(1).checked_rem(enabled.len()).unwrap_or(0)
            } else {
                at.checked_sub(1).unwrap_or(enabled.len().saturating_sub(1))
            };
            if enabled.get(at).copied().unwrap_or(false) {
                self.selected = at;
                return;
            }
        }
    }

    /// The selected item's action, if it can be picked.
    pub fn picked(&self) -> Option<Action> {
        self.shown()
            .get(self.selected)
            .filter(|item| item.enabled)
            .map(|item| item.action.clone())
    }

    /// A key on the open menu.
    pub fn key(&mut self, key: KeyEvent) -> MenuKey {
        match key.code {
            KeyCode::Esc => return MenuKey::Close,
            KeyCode::Enter => return self.picked().map_or(MenuKey::Stay, MenuKey::Pick),
            KeyCode::Down | KeyCode::Tab => self.step(true),
            KeyCode::Up | KeyCode::BackTab => self.step(false),
            // A digit is the card button of that number, where one is listed.
            KeyCode::Char(c @ '1'..='9') if self.filter.is_none() => {
                let index = c.to_digit(10).and_then(|d| usize::try_from(d).ok());
                let action = index.map(|n| Action::Button(n.saturating_sub(1)));
                let listed = self
                    .items
                    .iter()
                    .any(|item| item.enabled && Some(&item.action) == action.as_ref());
                if let Some(action) = action.filter(|_| listed) {
                    return MenuKey::Pick(action);
                }
            }
            KeyCode::Char('j') if self.filter.is_none() => self.step(true),
            KeyCode::Char('k') if self.filter.is_none() => self.step(false),
            _ => {
                if let Some(filter) = &mut self.filter
                    && filter.edit(key)
                {
                    self.selected = self.first_enabled();
                }
            }
        }
        MenuKey::Stay
    }
}

/// What a key did to a [`Menu`].
#[derive(Debug, Clone, PartialEq)]
pub enum MenuKey {
    /// It stays open.
    Stay,
    /// It closes without a pick.
    Close,
    /// This was picked; it closes.
    Pick(Action),
}
