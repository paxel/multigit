//! The Commits tab in the terminal: the rows of the history, and the pane
//! of a picked commit with its files.

use super::App;
use super::actions::Action;
use super::repo::{Pick, ViewRow, change_color, line_style};
use super::widgets::{Item, Menu};
use crate::app::{CommitRow, RepoView, commit_rows};
use crate::domain::details::{
    CommitDetail, Details, DiffTarget, LogEntry, initials, parse_commit, short_age,
};
use crate::domain::staging::Section;
use ratatui::crossterm::event::KeyCode;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

fn dim() -> Style {
    Style::new().fg(Color::DarkGray)
}

/// Seconds since 1970, now.
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The color of an author: the same for the same name everywhere.
pub fn author_color(author: &str) -> Color {
    const COLORS: [Color; 6] = [
        Color::Red,
        Color::Green,
        Color::Yellow,
        Color::Blue,
        Color::Magenta,
        Color::Cyan,
    ];
    let hue = crate::domain::details::author_hue(author);
    // The hue is in 0..1; six terminal colors stand for the circle.
    let at = (hue.clamp(0.0, 0.999) * 6.0) as usize;
    COLORS.get(at).copied().unwrap_or(Color::White)
}

/// A commit as a row: author's initials, short hash, its tags, title, age.
pub fn commit_line(commit: &LogEntry, now: i64) -> Line<'static> {
    let mut spans = vec![
        Span::styled(
            format!("{:<2} ", initials(&commit.author)),
            Style::new().fg(author_color(&commit.author)),
        ),
        Span::styled(format!("{} ", commit.short), dim()),
    ];
    for tag in &commit.tags {
        spans.push(Span::styled(
            format!("[{tag}] "),
            Style::new().fg(Color::Yellow),
        ));
    }
    spans.push(Span::raw(commit.subject.clone()));
    spans.push(Span::styled(
        format!("  {}", short_age(now, commit.time)),
        dim(),
    ));
    Line::from(spans)
}

/// The rows of the Commits tab.
pub fn rows(details: &Details, view: &RepoView) -> Vec<ViewRow> {
    if details.commits.is_empty() {
        return vec![ViewRow {
            line: Line::styled("no commits yet", dim()),
            pick: Pick::Nothing,
        }];
    }
    let now = now();
    let mut rows: Vec<ViewRow> = details
        .commits
        .iter()
        .map(|commit| ViewRow {
            line: commit_line(commit, now),
            pick: Pick::Select(DiffTarget::Commit(commit.hash.clone())),
        })
        .collect();
    if view.more_commits {
        rows.push(ViewRow {
            line: Line::styled("more commits are read\u{2026}", dim()),
            pick: Pick::Nothing,
        });
    }
    rows
}

/// One line of the commit pane; `file` is the path a pick folds or unfolds.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneRow {
    pub line: Line<'static>,
    /// The commit's file on this row, whose diff Enter unfolds.
    pub file: Option<String>,
    /// The folder of the commit's file tree on this row, which Enter folds.
    pub folder: Option<String>,
    /// A line the commit added or took away: the file's path and the
    /// line's place in its diff, by which it is picked.
    pub line_at: Option<(String, usize)>,
    /// A row of a section of the Files tab's pane: the section and the
    /// line's place in its diff, `None` on its heading
    /// ([mgit-1091](https://github.com/paxel/multigit/issues/176)).
    pub section_at: Option<(Section, Option<usize>)>,
    /// The parts of the row that take a click: the column each starts at,
    /// its width, and what the click does.
    pub clicks: Vec<(usize, usize, Action)>,
}

impl PaneRow {
    pub fn text(line: Line<'static>) -> Self {
        Self {
            line,
            file: None,
            folder: None,
            line_at: None,
            section_at: None,
            clicks: Vec::new(),
        }
    }

    fn clicks(mut self, clicks: Vec<(usize, usize, Action)>) -> Self {
        self.clicks = clicks;
        self
    }
}

/// The columns this text takes.
fn cols(text: &str) -> usize {
    Span::raw(text).width()
}

fn counts((added, removed): (u32, u32)) -> Vec<Span<'static>> {
    vec![
        Span::styled(format!(" +{added}"), Style::new().fg(Color::Green)),
        Span::styled(format!(" -{removed}"), Style::new().fg(Color::Red)),
    ]
}

/// The pane of a picked commit: hash and names, author, mail and date, the
/// committer, the parents, the whole message, then its files, each with
/// its diff when unfolded.
pub fn pane(view: &RepoView, raw: &str) -> Vec<PaneRow> {
    let Some(commit) = parse_commit(raw) else {
        return vec![PaneRow::text(Line::styled(
            "this commit cannot be read",
            dim(),
        ))];
    };
    let mut rows = Vec::new();
    let short: String = commit.hash.chars().take(10).collect();
    let mut head = vec![Span::styled(
        short.clone(),
        Style::new().add_modifier(Modifier::BOLD),
    )];
    // A click on a value copies it, as in the window.
    let mut clicks = vec![(0, cols(&short), Action::Copy(commit.hash.clone()))];
    let mut at = cols(&short);
    for name in &commit.refs {
        let shown = format!(" [{name}]");
        let width = cols(&shown);
        clicks.push((
            at.saturating_add(1),
            width.saturating_sub(1),
            Action::Copy(name.clone()),
        ));
        at = at.saturating_add(width);
        head.push(Span::styled(shown, Style::new().fg(Color::Yellow)));
    }
    rows.push(PaneRow::text(Line::from(head)).clicks(clicks));
    let badge = format!("{} ", initials(&commit.author));
    let author_at = cols(&badge);
    let mail_at = author_at
        .saturating_add(cols(&commit.author))
        .saturating_add(2);
    let date_at = mail_at
        .saturating_add(cols(&commit.email))
        .saturating_add(3);
    rows.push(
        PaneRow::text(Line::from(vec![
            Span::styled(badge, Style::new().fg(author_color(&commit.author))),
            Span::raw(format!("{} <{}>  ", commit.author, commit.email)),
            Span::styled(commit.date.clone(), dim()),
        ]))
        .clicks(vec![
            (
                author_at,
                cols(&commit.author),
                Action::Copy(commit.author.clone()),
            ),
            (
                mail_at,
                cols(&commit.email),
                Action::Copy(commit.email.clone()),
            ),
            (
                date_at,
                cols(&commit.date),
                Action::Copy(commit.date.clone()),
            ),
        ]),
    );
    if let Some((name, mail)) = &commit.committer {
        rows.push(PaneRow::text(Line::styled(
            format!("committed by {name} <{mail}>"),
            dim(),
        )));
    }
    if !commit.parents.is_empty() {
        let word = if commit.parents.len() == 1 {
            "parent"
        } else {
            "parents"
        };
        let parents: Vec<String> = commit
            .parents
            .iter()
            .map(|p| p.chars().take(10).collect())
            .collect();
        // A click on a parent goes to it.
        let mut at = cols(word).saturating_add(1);
        let mut clicks = Vec::new();
        for (short, parent) in parents.iter().zip(&commit.parents) {
            let width = cols(short);
            clicks.push((at, width, Action::GoToCommit(parent.clone())));
            at = at.saturating_add(width).saturating_add(1);
        }
        let hint = "(p goes there)";
        clicks.push((
            at.saturating_add(1),
            cols(hint),
            Action::Key(KeyCode::Char('p')),
        ));
        rows.push(
            PaneRow::text(Line::from(vec![
                Span::styled(format!("{word} "), dim()),
                Span::raw(parents.join(" ")),
                Span::styled(format!("  {hint}"), dim()),
            ]))
            .clicks(clicks),
        );
    }
    rows.push(PaneRow::text(Line::default()));
    for line in commit.message.lines() {
        rows.push(PaneRow::text(Line::raw(line.to_owned())));
    }
    rows.push(PaneRow::text(Line::default()));
    let count = commit.files.len();
    let mut files = vec![Span::styled(
        if count == 1 {
            "1 file changed".to_owned()
        } else {
            format!("{count} files changed")
        },
        Style::new().add_modifier(Modifier::BOLD),
    )];
    if count > 0 {
        files.extend(counts(commit.total_lines()));
    }
    rows.push(PaneRow::text(Line::from(files)));
    for row in commit_rows(&commit, view) {
        rows.push(match row {
            CommitRow::Folder(folder) => {
                let arrow = if folder.open { "\u{25be}" } else { "\u{25b8}" };
                let indent = "  ".repeat(folder.depth);
                PaneRow {
                    line: Line::raw(format!("{indent}{arrow} {}/", folder.name)),
                    file: None,
                    folder: Some(folder.path),
                    line_at: None,
                    section_at: None,
                    clicks: Vec::new(),
                }
            }
            CommitRow::File(row, open, lines) => {
                let file = row.file;
                let arrow = if open { "\u{25be}" } else { "\u{25b8}" };
                let indent = "  ".repeat(row.depth);
                let mut spans = vec![Span::styled(
                    format!("{indent}{arrow} {} {}", file.kind.letter(), row.name),
                    Style::new().fg(change_color(file.kind)),
                )];
                match lines {
                    Some(lines) => spans.extend(counts(lines)),
                    None => spans.push(Span::styled(" binary", dim())),
                }
                PaneRow {
                    line: Line::from(spans),
                    file: Some(file.path.clone()),
                    folder: None,
                    line_at: None,
                    section_at: None,
                    clicks: Vec::new(),
                }
            }
            CommitRow::Line(kind, line, place) => {
                let picked = place.is_some_and(|(path, at)| {
                    view.picked_lines
                        .as_ref()
                        .is_some_and(|p| p.path == path && p.lines.contains(&at))
                });
                let mut style = line_style(kind);
                if picked {
                    style = style.bg(Color::DarkGray);
                }
                PaneRow {
                    line_at: place.map(|(path, at)| (path.to_owned(), at)),
                    ..PaneRow::text(Line::styled(format!("  {line}"), style))
                }
            }
            CommitRow::Note(note) => PaneRow::text(Line::styled(format!("  {note}"), dim())),
        });
    }
    rows
}

/// The picked commit, read.
pub fn picked(app: &App) -> Option<CommitDetail> {
    let view = app.repo_view.as_ref()?;
    let Some(DiffTarget::Commit(_)) = &view.selected else {
        return None;
    };
    let Some(Ok(raw)) = &view.diff else {
        return None;
    };
    parse_commit(raw)
}

/// The picked commit's values to copy, as a click on them copies them in
/// the window.
pub fn copy_menu(commit: &CommitDetail) -> Menu {
    let mut items = vec![
        Item::new(
            format!("Copy hash {}", commit.hash),
            Action::Copy(commit.hash.clone()),
        ),
        Item::new(
            format!("Copy author {}", commit.author),
            Action::Copy(commit.author.clone()),
        ),
        Item::new(
            format!("Copy mail {}", commit.email),
            Action::Copy(commit.email.clone()),
        ),
        Item::new(
            format!("Copy date {}", commit.date),
            Action::Copy(commit.date.clone()),
        ),
        Item::new("Copy the message", Action::Copy(commit.message.clone())),
    ];
    for name in &commit.refs {
        items.push(Item::new(
            format!("Copy {name}"),
            Action::Copy(name.clone()),
        ));
    }
    Menu::new("copy", items)
}

/// The picked commit's parents to go to.
pub fn parents_menu(commit: &CommitDetail) -> Menu {
    let items: Vec<Item> = commit
        .parents
        .iter()
        .map(|p| Item::new(p.clone(), Action::GoToCommit(p.clone())))
        .collect();
    if items.is_empty() {
        return Menu::new("parents", vec![Item::disabled("the first commit has none")]);
    }
    Menu::new("go to parent", items)
}
