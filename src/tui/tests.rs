//! The terminal front end, drawn into a test buffer.

use super::{App, Tui, board, keys, on_event};
use crate::app::Card;
use crate::app::tests::{FakeBackend, FakeDesktop, app_on_front, snapshot};
use crate::domain::status::{Counts, Upstream};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use std::path::PathBuf;
use std::sync::Arc;

pub fn app() -> App {
    app_on_front::<Tui>(
        Arc::new(FakeBackend::default()),
        Arc::new(FakeDesktop::default()),
        None,
    )
}

pub fn card(name: &str, counts: Counts, upstream: Upstream) -> Card {
    Card {
        path: PathBuf::from(format!("/repos/{name}")),
        probe: Some(Ok(snapshot(counts, upstream, &["main"]))),
        fetch_error: None,
        last_command: None,
        chips: Vec::new(),
        merged: None,
        chips_for: None,
    }
}

/// An app with three clean cards: alpha, beta, gamma.
pub fn board_app() -> App {
    let mut app = app();
    for name in ["alpha", "beta", "gamma"] {
        app.cards
            .push(card(name, Counts::default(), Upstream::None));
    }
    app
}

/// What the screen shows, line by line.
pub fn screen(app: &mut App, width: u16, height: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| board::draw(frame, app)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol().to_owned())
                .collect::<String>()
        })
        .collect()
}

pub fn press(app: &mut App, code: KeyCode) {
    on_event(app, Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

pub fn shown(lines: &[String], text: &str) -> bool {
    lines.iter().any(|line| line.contains(text))
}

#[test]
fn the_board_is_a_table_with_one_row_per_repository() {
    let mut app = board_app();
    app.cards[1].probe = Some(Ok(snapshot(
        Counts {
            modified: 2,
            ..Counts::default()
        },
        Upstream::Tracking {
            ahead: 1,
            behind: 3,
        },
        &["main"],
    )));
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "3 repositories"));
    for name in ["alpha", "beta", "gamma"] {
        assert!(shown(&lines, name), "{name}");
    }
    assert!(shown(&lines, "+0 ~2 ?0 !0"));
    assert!(shown(&lines, "\u{2191}1 \u{2193}3"));
    assert!(shown(&lines, "no upstream"));
}

#[test]
fn the_detail_strip_shows_the_selected_card() {
    let mut app = board_app();
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "/repos/alpha"), "the first row is selected");
    press(&mut app, KeyCode::Char('j'));
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "/repos/beta"));
    assert!(!shown(&lines, "/repos/alpha"));
    press(&mut app, KeyCode::Char('G'));
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "/repos/gamma"));
    press(&mut app, KeyCode::Down);
    assert_eq!(
        super::state::selected(&app),
        Some(PathBuf::from("/repos/gamma")),
        "the selection stops at the end"
    );
    press(&mut app, KeyCode::Home);
    assert_eq!(
        super::state::selected(&app),
        Some(PathBuf::from("/repos/alpha"))
    );
}

#[test]
fn a_card_still_loading_or_broken_says_so() {
    let mut app = app();
    let mut loading = card("loading-one", Counts::default(), Upstream::None);
    loading.probe = None;
    app.cards.push(loading);
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "loading"));
}

#[test]
fn a_click_selects_a_row_and_the_wheel_moves_the_selection() {
    let mut app = board_app();
    screen(&mut app, 100, 24);
    let (y, path) = app.gui.rows_at[2].clone();
    assert_eq!(path, PathBuf::from("/repos/gamma"));
    let click = |kind, row| MouseEvent {
        kind,
        column: 5,
        row,
        modifiers: KeyModifiers::NONE,
    };
    keys::on_mouse(&mut app, click(MouseEventKind::Down(MouseButton::Left), y));
    assert_eq!(super::state::selected(&app), Some(path));
    keys::on_mouse(&mut app, click(MouseEventKind::ScrollUp, 0));
    assert_eq!(
        super::state::selected(&app),
        Some(PathBuf::from("/repos/beta"))
    );
}

#[test]
fn help_shows_the_keys_and_q_quits() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('?'));
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " keys  j/k scroll "));
    press(&mut app, KeyCode::Char('G'));
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "quit"), "scrolled to the end");
    press(&mut app, KeyCode::Esc);
    assert!(!app.gui.help, "any key closes the help");
    assert!(!app.gui.quit);
    press(&mut app, KeyCode::Char('q'));
    assert!(app.gui.quit);
}

#[test]
fn the_help_on_the_board_shows_only_the_board_keys() {
    let app = board_app();
    let help = board::help_lines(&app);
    assert_eq!(help, board::BOARD_HELP.to_vec());
    assert!(help.contains(&("s", "sort")));
    assert!(!help.contains(&("< / >", "back / forward through what was looked at")));
}

#[test]
fn the_help_in_the_view_shows_the_shared_keys_and_those_of_the_open_tab() {
    let (mut app, _) = repo_app();
    app.cards[0].probe = Some(Ok(snapshot(
        Counts {
            modified: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    open_view(&mut app);
    press(&mut app, KeyCode::Char('3'));
    let help = board::help_lines(&app);
    assert_eq!(help.first(), board::VIEW_HELP.first());
    assert!(help.contains(&("A", "amend the newest commit")));
    assert!(help.contains(&("< / >", "back / forward through what was looked at")));
    assert!(!help.contains(&("space / d", "stage or unstage / discard")));
    assert!(!help.contains(&("s", "sort")));
    assert_eq!(help.last(), board::PANE_HELP.last(), "the pane's keys last");
    press(&mut app, KeyCode::Char('1'));
    let help = board::help_lines(&app);
    assert!(help.contains(&("space / d", "stage or unstage / discard")));
    assert!(!help.contains(&("A", "amend the newest commit")));
    // With the keys in the right pane its keys come first.
    press(&mut app, KeyCode::Tab);
    assert!(app.gui.pane_focus);
    let help = board::help_lines(&app);
    assert_eq!(help.first(), board::PANE_HELP.first());
    press(&mut app, KeyCode::Char('?'));
    let lines = screen(&mut app, 100, 40);
    assert!(shown(&lines, "keys back to the list"));
    assert!(!shown(&lines, "sort"));
}

#[test]
fn slash_filters_the_help_by_key_and_text() {
    let help = board::filter_help(board::BOARD_HELP, "ALT+");
    assert_eq!(help.len(), 1, "the key matches, case ignored");
    let sort = board::filter_help(board::BOARD_HELP, "SoRt");
    assert!(
        sort.contains(&("s", "sort")),
        "the text matches, case ignored"
    );
    assert!(sort.iter().all(|(_, what)| what.contains("sort")));
    let mut app = board_app();
    press(&mut app, KeyCode::Char('?'));
    press(&mut app, KeyCode::Char('/'));
    assert!(app.gui.help_typing);
    for c in "sorq".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Char('t'));
    assert!(!app.gui.quit, "q is text while typing");
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "/ sort_"));
    assert!(shown(&lines, " Enter, Esc: done "));
    let quit = format!("{:<20}quit", "q");
    assert!(shown(&lines, "sorts by that column"));
    assert!(!shown(&lines, &quit));
    // Esc leaves the filter and keeps its text, as on the board.
    press(&mut app, KeyCode::Esc);
    assert!(app.gui.help);
    assert!(!app.gui.help_typing);
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "/ sort "));
    assert!(!shown(&lines, &quit));
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.gui.help_filter, "sort");
    // Any other key closes the help and lets the filter go.
    press(&mut app, KeyCode::Char('x'));
    assert!(!app.gui.help);
    assert!(app.gui.help_filter.is_empty());
}

#[test]
fn the_terminal_never_plays_sounds_or_music() {
    let desktop = Arc::new(FakeDesktop::default());
    let mut app = app_on_front::<Tui>(Arc::default(), desktop.clone(), None);
    app.silent = true;
    app.config.sounds = true;
    app.sound_news(
        &[crate::domain::audio::Sound::Beep],
        std::time::Instant::now(),
    );
    app.config.theme = crate::domain::config::Theme::Kawaii;
    app.config.music = true;
    app.sync_music();
    assert!(!app.music_plays());
    assert!(desktop.played.lock().unwrap().is_empty());
}

#[test]
fn space_and_clicks_mark_rows_and_the_mark_keys_act_like_the_buttons() {
    let mut app = board_app();
    app.cards[1].probe = Some(Ok(snapshot(
        Counts {
            untracked: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    press(&mut app, KeyCode::Char(' '));
    assert!(app.marked.contains(&PathBuf::from("/repos/alpha")));
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "1 marked"));
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.marked_repos(), vec![PathBuf::from("/repos/beta")]);
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.marked_repos().len(), 1, "a second press does the same");
    alt(&mut app, 'd');
    assert_eq!(app.marked_repos().len(), 2, "Alt marks the others");
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(app.marked_repos().len(), 3);
    alt(&mut app, 'a');
    assert!(app.marked_repos().is_empty(), "Alt+a marks none");
}

fn alt(app: &mut App, c: char) {
    on_event(
        app,
        Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)),
    );
}

#[test]
fn the_status_filter_shows_only_the_fitting_rows() {
    let mut app = board_app();
    app.cards[2].probe = Some(Ok(snapshot(
        Counts {
            staged: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    let lines = screen(&mut app, 100, 24);
    assert!(shown(
        &lines,
        "filter [A] all (3) [D] dirty (1) [B] behind (0)"
    ));
    press(&mut app, KeyCode::Char('D'));
    let lines = screen(&mut app, 100, 24);
    assert!(!shown(&lines, "showing"));
    assert!(!shown(&lines, "alpha"));
    press(&mut app, KeyCode::Char('D'));
    assert_eq!(
        app.status_filter,
        Some(crate::app::MarkBy::Dirty),
        "it stays"
    );
    press(&mut app, KeyCode::Char('A'));
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "alpha"));
}

#[test]
fn slash_types_into_the_filter_field() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('/'));
    for c in "et".chars() {
        press(&mut app, KeyCode::Char(c));
    }
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "/et"));
    assert!(shown(&lines, "beta"));
    assert!(!shown(&lines, "alpha"));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    press(&mut app, KeyCode::Char('q'));
    assert!(app.gui.quit, "keys act on the board again");
}

#[test]
fn s_picks_a_sort_key_from_a_list() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('s'));
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, " sort by "));
    assert!(shown(&lines, "dirty first"));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.sort, crate::domain::board::SortKey::Path);
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "sort: path"));
}

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn ctrl(app: &mut App, c: char) {
    on_event(
        app,
        Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)),
    );
}

#[test]
fn colon_runs_git_in_the_marked_rows() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));
    app.cards
        .push(card("beta", Counts::default(), Upstream::None));
    app.marked.insert(PathBuf::from("/repos/beta"));
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "git : to type git arguments"));
    press(&mut app, KeyCode::Char(':'));
    type_line(&mut app, "git status -s");
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "git git status -s"));
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
    let runs = backend.runs.lock().unwrap().clone();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].0, PathBuf::from("/repos/beta"));
    assert_eq!(runs[0].1, vec!["status".to_owned(), "-s".to_owned()]);
    assert_eq!(
        app.history.entries().last().map(String::as_str),
        Some("status -s")
    );
    assert!(app.gui.cli.input.text.is_empty());
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.gui.mode, super::state::Mode::Board);
}

#[test]
fn a_shell_line_asks_first_and_esc_cancels() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));
    app.marked.insert(PathBuf::from("/repos/alpha"));
    press(&mut app, KeyCode::Char(':'));
    type_line(&mut app, "!ls");
    press(&mut app, KeyCode::Enter);
    assert!(app.confirm.is_some());
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "Shell command"));
    assert!(shown(&lines, "Enter runs  Esc cancels"));
    press(&mut app, KeyCode::Esc);
    assert!(app.confirm.is_none());
    assert!(backend.shell_runs.lock().unwrap().is_empty());
    type_line(&mut app, "!ls");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |_| !backend.shell_runs.lock().unwrap().is_empty());
}

#[test]
fn history_up_suggestion_and_search() {
    let mut app = board_app();
    app.history = crate::domain::history::History::from_lines(
        ["fetch --all", "status", "log --oneline"].map(str::to_owned),
    );
    press(&mut app, KeyCode::Char(':'));
    press(&mut app, KeyCode::Up);
    assert_eq!(app.gui.cli.input.text, "log --oneline");
    ctrl(&mut app, 'u');
    type_line(&mut app, "fe");
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "git fetch --all"), "the grey suggestion");
    press(&mut app, KeyCode::Right);
    assert_eq!(app.gui.cli.input.text, "fetch --all");
    ctrl(&mut app, 'u');
    type_line(&mut app, "stt");
    ctrl(&mut app, 'r');
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, " history "));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.gui.cli.input.text, "status");
    assert!(app.gui.cli.popup.is_none());
}

#[test]
fn tab_completes_a_branch_of_the_marked_rows() {
    let mut app = board_app();
    app.cards[0].probe = Some(Ok(snapshot(
        Counts::default(),
        Upstream::None,
        &["main", "feature-a", "feature-b"],
    )));
    app.marked.insert(PathBuf::from("/repos/alpha"));
    app.vocab.subcommands = vec!["switch".to_owned()];
    press(&mut app, KeyCode::Char(':'));
    type_line(&mut app, "switch fea");
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        app.gui.cli.input.text, "switch feature-",
        "the common prefix"
    );
    assert!(app.gui.cli.popup.is_some());
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.gui.cli.input.text, "switch feature-b ");
}

/// An app whose one marked row ran `status`, settled.
fn ran_status() -> (App, Arc<FakeDesktop>) {
    let backend = Arc::new(FakeBackend::default());
    let desktop = Arc::new(FakeDesktop::default());
    let mut app = app_on_front::<Tui>(backend, desktop.clone(), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));
    app.marked.insert(PathBuf::from("/repos/alpha"));
    app.run_cli_line("status");
    crate::app::tests::settle(&mut app, |app| {
        app.log.last().is_some_and(|run| run.outcome().is_some())
    });
    (app, desktop)
}

#[test]
fn the_output_panel_shows_each_run_and_section() {
    let (mut app, _) = ran_status();
    let lines = screen(&mut app, 100, 40);
    assert!(shown(&lines, " output "));
    assert!(shown(&lines, "$ git status"));
    assert!(shown(&lines, "\u{25be} alpha  exit 0"));
    press(&mut app, KeyCode::Char('o'));
    assert!(app.config.output_hidden);
    let lines = screen(&mut app, 100, 40);
    assert!(!shown(&lines, "$ git status"));
    press(&mut app, KeyCode::Char('o'));
    assert!(!app.config.output_hidden);
}

#[test]
fn tab_focuses_the_output_where_enter_folds_and_e_opens_the_pager() {
    let (mut app, desktop) = ran_status();
    screen(&mut app, 100, 40);
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.gui.mode, super::state::Mode::Output);
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    let lines = screen(&mut app, 100, 40);
    assert!(shown(&lines, "\u{25b8} alpha  exit 0"), "folded");
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(
        desktop.files.lock().unwrap().len(),
        1,
        "the run went to the pager"
    );
    press(&mut app, KeyCode::Char('C'));
    assert!(app.log.is_empty());
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.gui.mode, super::state::Mode::Board);
}

#[test]
fn the_hidden_panel_marks_news_on_the_command_line() {
    let (mut app, _) = ran_status();
    app.config.output_hidden = true;
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "\u{2022} git"));
    app.config.output_hidden = false;
    screen(&mut app, 100, 24);
    app.config.output_hidden = true;
    let lines = screen(&mut app, 100, 24);
    assert!(!shown(&lines, "\u{2022} git"), "the panel showed it");
}

#[test]
fn digits_run_card_buttons_and_m_runs_one_on_the_marked_rows() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    for name in ["alpha", "beta", "gamma"] {
        app.cards
            .push(card(name, Counts::default(), Upstream::None));
    }
    let first = app.config.buttons[0].clone();
    let lines = screen(&mut app, 120, 24);
    assert!(shown(&lines, &format!("1 {}", first.label)));
    press(&mut app, KeyCode::Char('1'));
    crate::app::tests::settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
    assert_eq!(
        backend.runs.lock().unwrap()[0].0,
        PathBuf::from("/repos/alpha")
    );
    app.marked.insert(PathBuf::from("/repos/beta"));
    app.marked.insert(PathBuf::from("/repos/gamma"));
    press(&mut app, KeyCode::Char('m'));
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " run in 2 repositories "));
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |_| backend.runs.lock().unwrap().len() == 3);
}

#[test]
fn t_opens_a_shell_in_the_row_and_ignores_the_terminal_setting() {
    let desktop = Arc::new(FakeDesktop::default());
    let mut app = app_on_front::<Tui>(Arc::default(), desktop.clone(), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));
    press(&mut app, KeyCode::Char('t'));
    let asked = desktop.terminals.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, PathBuf::from("/repos/alpha"));
}

fn pick(app: &mut App, label: &str) {
    let super::state::Mode::Menu(menu) = &mut app.gui.mode else {
        panic!("no menu is open");
    };
    let at = menu
        .shown()
        .iter()
        .position(|item| item.label == label)
        .unwrap_or_else(|| panic!("no {label}"));
    menu.selected = at;
    press(app, KeyCode::Enter);
}

#[test]
fn x_opens_the_card_menu_whose_copy_entries_go_to_the_clipboard() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('x'));
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " alpha "));
    assert!(shown(&lines, "Copy branch"));
    pick(&mut app, "Copy branch");
    assert_eq!(app.gui.copies, vec!["main".to_owned()]);
    assert!(app.toasts.iter().any(|t| t.text == "Copied main"));
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Copy path");
    assert_eq!(app.gui.copies[1], "/repos/alpha");
}

#[test]
fn copying_the_fetch_error_takes_it_off_the_row() {
    let mut app = board_app();
    app.cards[0].fetch_error = Some(crate::domain::repo::FetchError {
        summary: "auth failed".to_owned(),
        output: "fatal: could not read Username".to_owned(),
    });
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "!alpha"));
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Copy the fetch error and take it off");
    assert_eq!(
        app.gui.copies,
        vec!["fatal: could not read Username".to_owned()]
    );
    assert!(app.cards[0].fetch_error.is_none());
}

#[test]
fn a_right_click_opens_the_menu_of_that_row() {
    let mut app = board_app();
    screen(&mut app, 100, 24);
    let (y, _) = app.gui.rows_at[1].clone();
    keys::on_mouse(
        &mut app,
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: 5,
            row: y,
            modifiers: KeyModifiers::NONE,
        },
    );
    let super::state::Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu");
    };
    assert_eq!(menu.title, "beta");
    assert!(app.marked.is_empty(), "a right click does not mark");
}

/// An app with one row `alpha` on `main` that has two more branches.
fn branchy() -> (App, Arc<FakeBackend>) {
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    let mut alpha = card("alpha", Counts::default(), Upstream::None);
    alpha.probe = Some(Ok(snapshot(
        Counts::default(),
        Upstream::None,
        &["main", "feature-a", "feature-b"],
    )));
    app.cards.push(alpha);
    (app, backend)
}

#[test]
fn the_card_menu_switches_to_a_branch_from_a_filtered_list() {
    let (mut app, backend) = branchy();
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Switch to\u{2026}");
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " switch to "));
    assert!(shown(&lines, "feature-b"));
    type_line(&mut app, "-a");
    let lines = screen(&mut app, 100, 30);
    assert!(!shown(&lines, "feature-b"), "the filter");
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
    assert_eq!(
        backend.runs.lock().unwrap()[0].1,
        vec!["switch".to_owned(), "feature-a".to_owned()]
    );
}

#[test]
fn create_new_branch_asks_for_its_name() {
    let (mut app, backend) = branchy();
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Create new branch\u{2026}");
    type_line(&mut app, "topic");
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " new branch from the checked-out commit "));
    assert!(shown(&lines, "topic"));
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
    assert_eq!(
        backend.runs.lock().unwrap()[0].1,
        vec!["switch".to_owned(), "-c".to_owned(), "topic".to_owned()]
    );
}

#[test]
fn the_tag_and_remote_lists_say_when_there_is_nothing() {
    let (mut app, _) = branchy();
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Switch to tag\u{2026}");
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "no tags"));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Track remote\u{2026}");
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "no remote"));
}

#[test]
fn a_new_favorite_from_the_card_menu_with_name_color_and_emoji() {
    let mut app = board_app();
    app.marked.insert(PathBuf::from("/repos/alpha"));
    app.marked.insert(PathBuf::from("/repos/beta"));
    press(&mut app, KeyCode::Char('x'));
    let lines = screen(&mut app, 100, 30);
    assert!(
        shown(&lines, " 2 repositories "),
        "a marked row's menu is for all marked"
    );
    pick(&mut app, "New favorite\u{2026}");
    type_line(&mut app, "etl");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Right);
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " new favorite "));
    assert!(shown(&lines, "orange"));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.config.favorites.len(), 1);
    let favorite = &app.config.favorites[0];
    assert_eq!(favorite.name, "etl");
    assert_eq!(favorite.color, "orange");
    assert_eq!(favorite.emoji.as_deref(), Some("\u{2b50}"));
    assert_eq!(favorite.repos.len(), 2);
    let lines = screen(&mut app, 100, 30);
    // A wide emoji leaves a filler cell behind it in the buffer.
    assert!(
        lines
            .iter()
            .any(|l| l.contains('\u{2b50}') && l.contains(" etl ")),
        "the favorites line"
    );
}

#[test]
fn a_favorite_without_a_name_stays_open_and_esc_cancels() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "New favorite\u{2026}");
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.gui.mode, super::state::Mode::Favorite(_)));
    press(&mut app, KeyCode::Esc);
    assert!(app.favorite_dialog.is_none());
    assert!(app.config.favorites.is_empty());
}

#[test]
fn f_lists_the_favorites_to_show_edit_and_delete() {
    let mut app = board_app();
    app.config
        .favorites
        .push(crate::domain::favorites::Favorite {
            name: "web".to_owned(),
            color: "blue".to_owned(),
            emoji: None,
            repos: vec![PathBuf::from("/repos/gamma")],
        });
    press(&mut app, KeyCode::Char('f'));
    pick(&mut app, "web");
    pick(&mut app, "Show only these");
    assert_eq!(app.active_favorite, Some(0));
    let lines = screen(&mut app, 100, 24);
    assert!(!shown(&lines, "alpha"));
    assert!(shown(&lines, "gamma"));
    press(&mut app, KeyCode::Char('f'));
    pick(&mut app, "web (shown)");
    pick(&mut app, "Edit\u{2026}");
    ctrl(&mut app, 'u');
    type_line(&mut app, "front");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.config.favorites[0].name, "front");
    press(&mut app, KeyCode::Char('f'));
    pick(&mut app, "front (shown)");
    pick(&mut app, "Delete");
    assert!(app.config.favorites.is_empty());
    assert_eq!(app.active_favorite, None);
}

#[test]
fn plus_adds_the_repositories_below_a_typed_folder() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["one", "two"] {
        let repo = dir.path().join("work").join(name);
        std::fs::create_dir_all(repo.join(".git/objects")).unwrap();
        std::fs::create_dir_all(repo.join(".git/refs")).unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    }
    let mut app = app();
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "+ adds one"));
    press(&mut app, KeyCode::Char('+'));
    type_line(&mut app, &format!("{}/wo", dir.path().display()));
    press(&mut app, KeyCode::Tab);
    assert!(
        matches!(&app.gui.mode, super::state::Mode::Prompt(p) if p.input.text.ends_with("/work/"))
    );
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.cards.len(), 2, "{:?}", app.toasts);
}

#[test]
fn a_folder_that_is_not_there_says_so() {
    let mut app = app();
    press(&mut app, KeyCode::Char('+'));
    type_line(&mut app, "/no/such/folder/here");
    press(&mut app, KeyCode::Enter);
    assert!(app.toasts.iter().any(|t| t.text.starts_with("No folder")));
}

#[test]
fn the_card_menu_hides_or_removes_the_marked_rows() {
    let mut app = board_app();
    app.marked.insert(PathBuf::from("/repos/alpha"));
    app.marked.insert(PathBuf::from("/repos/beta"));
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Hide");
    assert_eq!(app.cards.len(), 1);
    assert_eq!(app.config.hidden.len(), 2);
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Remove from board");
    assert!(app.cards.is_empty());
}

/// An app with one row `alpha` whose repository view has changed files and
/// one commit.
fn repo_app() -> (App, Arc<FakeBackend>) {
    use crate::domain::details::{ChangeKind, Details, FileChange, parse_log};
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details {
        states: Default::default(),
        stashes: Vec::new(),
        reflog: Vec::new(),
        files: vec![
            FileChange {
                path: "src/main.rs".into(),
                kind: ChangeKind::Modified,
            },
            FileChange {
                path: "src/ui/deep/new.rs".into(),
                kind: ChangeKind::Added,
            },
            FileChange {
                path: "notes.txt".into(),
                kind: ChangeKind::Added,
            },
        ],
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\n",
        ),
        branches: Vec::new(),
    });
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));
    (app, backend)
}

fn open_view(app: &mut App) {
    press(app, KeyCode::Enter);
    crate::app::tests::settle(app, |app| {
        app.repo_view.as_ref().is_some_and(|v| v.details.is_some())
    });
}

/// Open the view of a clean repository, which opens on Branches, and go
/// to its Commits tab.
fn open_commits(app: &mut App) {
    open_view(app);
    press(app, KeyCode::Char('3'));
}

fn settle_diff(app: &mut App) {
    crate::app::tests::settle(app, |app| {
        app.repo_view.as_ref().is_some_and(|v| v.diff.is_some())
    });
}

#[test]
fn enter_opens_the_repository_view_on_its_files_as_a_tree() {
    let (mut app, _) = repo_app();
    app.cards[0].probe = Some(Ok(snapshot(
        Counts {
            modified: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    open_view(&mut app);
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " 1 Files "));
    assert!(shown(&lines, " Changed files (3) "));
    assert!(shown(&lines, "\u{25be} src/"));
    assert!(shown(&lines, "M main.rs"));
    assert!(shown(&lines, "Pick a file to see its changes."));
    press(&mut app, KeyCode::Enter);
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "\u{25b8} src/"), "Enter folds the folder");
    assert!(!shown(&lines, "M main.rs"));
    press(&mut app, KeyCode::Esc);
    assert!(app.repo_view.is_none());
}

#[test]
fn a_picked_file_shows_its_diff_and_y_copies_it() {
    let (mut app, _) = repo_app();
    app.cards[0].probe = Some(Ok(snapshot(
        Counts {
            modified: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    open_view(&mut app);
    let main = super::repo::rows(&app)
        .iter()
        .position(|r| r.line.to_string().contains("M main.rs"))
        .unwrap();
    app.gui
        .view_cursor
        .insert(crate::domain::details::RepoTab::Files, main);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "modified src/main.rs"));
    assert!(shown(&lines, "+new"));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.gui.copies.len(), 1);
    assert!(app.gui.copies[0].contains("+new"));
}

#[test]
fn number_keys_switch_tabs_and_angle_brackets_go_back_and_forward() {
    let (mut app, _) = repo_app();
    open_view(&mut app);
    let tab = |app: &App| app.repo_view.as_ref().unwrap().tab;
    assert_eq!(
        tab(&app),
        crate::domain::details::RepoTab::Branches,
        "a clean repository"
    );
    press(&mut app, KeyCode::Char('1'));
    assert_eq!(tab(&app), crate::domain::details::RepoTab::Files);
    // [ and ] no longer step.
    press(&mut app, KeyCode::Char('['));
    press(&mut app, KeyCode::Char(']'));
    assert_eq!(tab(&app), crate::domain::details::RepoTab::Files);
    press(&mut app, KeyCode::Char('<'));
    assert_eq!(tab(&app), crate::domain::details::RepoTab::Branches);
    press(&mut app, KeyCode::Char('>'));
    assert_eq!(tab(&app), crate::domain::details::RepoTab::Files);
    // The tab line starts with the three buttons.
    let lines = screen(&mut app, 120, 30);
    assert!(lines[1].starts_with("[back(esc)] [<] [>]"), "{}", lines[1]);
}

#[test]
fn a_double_click_on_a_row_opens_it_and_keeps_its_mark() {
    let (mut app, _) = repo_app();
    screen(&mut app, 100, 24);
    let (y, _) = app.gui.rows_at[0].clone();
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 5,
        row: y,
        modifiers: KeyModifiers::NONE,
    };
    keys::on_mouse(&mut app, click);
    keys::on_mouse(&mut app, click);
    assert!(app.repo_view.is_some());
    assert!(app.marked.is_empty());
}

#[test]
fn the_commits_tab_lists_the_history_and_shows_a_picked_commit() {
    let (mut app, _) = repo_app();
    // The files of a commit by their whole paths.
    app.config.file_tree = false;
    open_commits(&mut app);
    let lines = screen(&mut app, 120, 34);
    assert!(shown(&lines, "AL aaaabbb Fix the thing"));
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    let lines = screen(&mut app, 120, 34);
    assert!(shown(&lines, "aaaabbbb [main] [v9]"), "{lines:#?}");
    assert!(shown(&lines, "Ada Lovelace <ada@example.org>"));
    assert!(shown(&lines, "Because it was broken."));
    assert!(shown(&lines, "2 files changed +15 -1"));
    assert!(shown(&lines, "\u{25b8} M src/main.rs +3 -1"));
}

#[test]
fn tab_goes_to_the_commit_pane_where_enter_unfolds_a_file() {
    let (mut app, _) = repo_app();
    // The files of a commit by their whole paths.
    app.config.file_tree = false;
    open_commits(&mut app);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    screen(&mut app, 120, 34);
    press(&mut app, KeyCode::Tab);
    assert!(app.gui.pane_focus);
    press(&mut app, KeyCode::Char('G'));
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| v.unfolded.values().any(Option::is_some))
    });
    let lines = screen(&mut app, 120, 34);
    assert!(shown(&lines, "+after in src/main.rs"), "{lines:#?}");
    press(&mut app, KeyCode::Esc);
    assert!(app.repo_view.is_none(), "Esc goes back to the board");
}

#[test]
fn c_copies_a_commit_value_and_p_goes_to_a_parent() {
    let (mut app, _) = repo_app();
    open_commits(&mut app);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    press(&mut app, KeyCode::Char('c'));
    pick(&mut app, "Copy mail ada@example.org");
    assert_eq!(app.gui.copies, vec!["ada@example.org".to_owned()]);
    // The one parent is gone to without a menu.
    press(&mut app, KeyCode::Char('p'));
    assert!(!matches!(app.gui.mode, super::state::Mode::Menu(_)));
    assert_eq!(
        app.repo_view.as_ref().unwrap().selected,
        Some(crate::domain::details::DiffTarget::Commit(
            "bbbbcccc".to_owned()
        ))
    );
}

/// `repo_app` with a graph: main with two plain commits over the base, and
/// side-branch with one commit on the base.
fn graph_app() -> (App, Arc<FakeBackend>) {
    use crate::domain::graph::{GraphCommit, GraphData, GraphRef, RefKind};
    let (app, backend) = repo_app();
    let commit = |hash: &str, parent: &str, subject: &str| GraphCommit {
        hash: hash.into(),
        parents: vec![parent.into()],
        author: "Ada Lovelace".into(),
        subject: subject.into(),
    };
    let name = |name: &str, kind, hash: &str| GraphRef {
        name: name.into(),
        kind,
        hash: hash.into(),
        time: 0,
    };
    *backend.graph.lock().unwrap() = Some(GraphData {
        commits: vec![
            commit("aa01", "aa02", "Tip of main"),
            commit("aa02", "aa03", "Plain one"),
            commit("aa03", "ba5e", "Plain two"),
            commit("51de", "ba5e", "Work on the side"),
            commit("ba5e", "0000", "Where they part"),
        ],
        refs: vec![
            name("main", RefKind::Local, "aa01"),
            name("origin/main", RefKind::Remote, "aa01"),
            name("side-branch", RefKind::Local, "51de"),
            name("v1", RefKind::Tag, "ba5e"),
        ],
        hidden: 2,
        cut: false,
    });
    (app, backend)
}

#[test]
fn the_graph_tab_draws_the_branches_and_unfolds_a_run() {
    let (mut app, _) = graph_app();
    open_view(&mut app);
    press(&mut app, KeyCode::Char('4'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view.as_ref().is_some_and(|v| v.graph.is_some())
    });
    let lines = screen(&mut app, 140, 34);
    assert!(shown(&lines, "2 old remote branches hidden"), "{lines:#?}");
    assert!(shown(&lines, "[main = origin]"));
    assert!(shown(&lines, "Tip of main"));
    assert!(shown(&lines, "2 commits"));
    assert!(shown(&lines, "[v1]"));
    assert!(lines.iter().any(|l| l.contains('\u{25cf}')), "commit dots");
    let rows = super::repo::rows(&app);
    let fold = rows
        .iter()
        .position(|r| matches!(r.pick, super::repo::Pick::Unfold(_)))
        .unwrap();
    app.gui
        .view_cursor
        .insert(crate::domain::details::RepoTab::Graph, fold);
    press(&mut app, KeyCode::Enter);
    let lines = screen(&mut app, 140, 34);
    assert!(shown(&lines, "Plain one"), "the run unfolded");
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Enter);
    assert!(
        app.repo_view.as_ref().unwrap().with_old,
        "the old branches line"
    );
}

/// Put the Settings cursor on the first row that is `row`.
fn settings_to(app: &mut App, row: super::settings::Row) {
    let rows = super::settings::rows(app);
    let at = rows.iter().position(|r| *r == row).unwrap();
    app.gui.settings_cursor = at;
}

#[test]
fn settings_change_values_with_the_arrows_and_leave_out_sounds_and_the_terminal() {
    use super::settings::Row;
    let mut app = board_app();
    press(&mut app, KeyCode::Char('S'));
    let lines = screen(&mut app, 100, 40);
    assert!(shown(&lines, " Settings "));
    assert!(shown(&lines, "Parallel git processes"));
    assert!(!shown(&lines, "Sounds"));
    assert!(!shown(&lines, "music"));
    assert!(!shown(&lines, "Terminal command"));
    let before = app.config.concurrency;
    settings_to(&mut app, Row::Concurrency);
    press(&mut app, KeyCode::Right);
    assert_eq!(app.config.concurrency, before + 1);
    settings_to(&mut app, Row::Theme);
    press(&mut app, KeyCode::Right);
    assert_eq!(app.config.theme, crate::domain::config::Theme::Light);
    settings_to(&mut app, Row::SingleMatch);
    let single = app.config.auto_insert_single_match;
    press(&mut app, KeyCode::Enter);
    assert_ne!(app.config.auto_insert_single_match, single);
    press(&mut app, KeyCode::Esc);
    assert!(!app.settings_open);
}

#[test]
fn settings_edit_add_move_and_remove_card_buttons() {
    use super::settings::Row;
    let mut app = board_app();
    let count = app.config.buttons.len();
    press(&mut app, KeyCode::Char('S'));
    settings_to(&mut app, Row::AddButton);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.config.buttons.len(), count + 1);
    settings_to(&mut app, Row::Button(count));
    press(&mut app, KeyCode::Enter);
    ctrl(&mut app, 'u');
    type_line(&mut app, "log");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('a'));
    ctrl(&mut app, 'u');
    type_line(&mut app, "log --oneline -5");
    press(&mut app, KeyCode::Enter);
    let last = app.config.buttons.last().unwrap();
    assert_eq!(
        (last.label.as_str(), last.args.as_str()),
        ("log", "log --oneline -5")
    );
    press(&mut app, KeyCode::Left);
    assert_eq!(app.config.buttons[count - 1].label, "log", "moved up");
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.config.buttons.len(), count);
    assert!(app.config.buttons.iter().all(|b| b.label != "log"));
    settings_to(&mut app, Row::AddPreset);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.config.buttons.len(), count + 1, "a preset");
}

#[test]
fn hidden_repositories_are_unhidden_in_settings() {
    use super::settings::Row;
    let mut app = board_app();
    app.hide_cards(&[PathBuf::from("/repos/alpha"), PathBuf::from("/repos/beta")]);
    press(&mut app, KeyCode::Char('S'));
    let lines = screen(&mut app, 100, 40);
    assert!(shown(&lines, "Hidden repositories (2)"));
    settings_to(&mut app, Row::Hidden(PathBuf::from("/repos/alpha")));
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.config.hidden, vec![PathBuf::from("/repos/beta")]);
    settings_to(&mut app, Row::UnhideAll);
    press(&mut app, KeyCode::Enter);
    assert!(app.config.hidden.is_empty());
}

#[test]
fn about_copies_its_links_and_lists_the_licenses() {
    use super::settings::Row;
    let mut app = board_app();
    press(&mut app, KeyCode::Char('S'));
    settings_to(&mut app, Row::About);
    press(&mut app, KeyCode::Enter);
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " About multigit "));
    assert!(shown(&lines, crate::domain::about::VERSION));
    assert!(shown(&lines, "https://github.com/paxel/multigit"));
    settings_to(
        &mut app,
        Row::Link(
            "Write the developer",
            crate::domain::about::DEVELOPER_MAIL.to_owned(),
        ),
    );
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        app.gui.copies,
        vec![crate::domain::about::DEVELOPER_MAIL.to_owned()]
    );
    settings_to(&mut app, Row::Licenses);
    press(&mut app, KeyCode::Enter);
    let lines = screen(&mut app, 100, 30);
    let first = crate::domain::about::crate_licenses()[0].krate;
    assert!(shown(&lines, first), "the list starts with the first crate");
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.settings_page, crate::app::SettingsPage::Settings);
}

#[test]
fn kawaii_puts_critters_and_confetti_on_the_rows_in_pastels() {
    let mut app = board_app();
    app.config.theme = crate::domain::config::Theme::Kawaii;
    app.advance_kawaii(0.1, true);
    app.tend_critters();
    assert!(!app.critters.critters.is_empty());
    app.bursts
        .push((PathBuf::from("/repos/beta"), app.kawaii_clock));
    let mut terminal = Terminal::new(TestBackend::new(110, 24)).unwrap();
    terminal.draw(|frame| board::draw(frame, &mut app)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    let text: String = buffer.content.iter().map(|c| c.symbol()).collect();
    assert!(
        text.contains("'.'") || text.contains("-.-"),
        "a critter's face"
    );
    assert!(
        text.contains('\u{2665}') || text.contains('\u{2726}'),
        "confetti"
    );
    assert!(
        buffer.content.iter().all(|c| !matches!(
            c.fg,
            ratatui::style::Color::Green | ratatui::style::Color::Cyan
        )),
        "no plain terminal colors left"
    );
}

#[test]
fn a_click_on_a_critter_pets_it_and_marks_nothing() {
    let mut app = board_app();
    app.config.theme = crate::domain::config::Theme::Kawaii;
    app.advance_kawaii(0.1, true);
    app.tend_critters();
    screen(&mut app, 110, 24);
    let home = app.critters.critters[0].home.clone();
    let (y, _) = app
        .gui
        .rows_at
        .iter()
        .find(|(_, path)| *path == home)
        .cloned()
        .unwrap();
    keys::on_mouse(
        &mut app,
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 1,
            row: y,
            modifiers: KeyModifiers::NONE,
        },
    );
    assert!(app.marked.is_empty());
    assert_eq!(
        app.critters.critters[0].mood,
        crate::domain::critters::Mood::Pet
    );
}

fn key_event(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn mouse_event(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

#[test]
fn the_loop_draws_handles_events_sends_copies_and_runs_programs() {
    use super::desktop::{Foreground, TerminalDesktop};
    let mut app = board_app();
    let desktop = TerminalDesktop::default();
    use crate::application::desktop::Desktop;
    desktop
        .open_file(std::path::Path::new("/tmp/out.txt"))
        .unwrap();
    app.gui.copies.push("copied".to_owned());
    let mut events = vec![
        key_event(KeyCode::Char('q')),
        Event::Resize(80, 24),
        // Popped from the end: gained first, then lost.
        Event::FocusLost,
        Event::FocusGained,
        Event::Mouse(mouse_event(MouseEventKind::ScrollDown, 1, 1)),
        key_event(KeyCode::Char('j')),
    ];
    let mut next = |_wait: std::time::Duration| Ok(events.pop());
    let mut ran = Vec::new();
    let mut foreground = |_: &mut Terminal<TestBackend>, program: &Foreground| {
        ran.push(program.clone());
        Ok(Err(std::io::Error::other("not here")))
    };
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    let mut out = Vec::new();
    super::run_loop(
        &mut terminal,
        &mut app,
        &desktop,
        &mut out,
        &mut next,
        &mut foreground,
    )
    .unwrap();
    assert!(app.gui.quit);
    assert!(!app.gui.focused, "focus was lost");
    assert_eq!(ran, vec![Foreground::Pager(PathBuf::from("/tmp/out.txt"))]);
    assert!(
        app.toasts
            .iter()
            .any(|t| t.text == "Cannot start the pager: not here")
    );
    assert_eq!(
        String::from_utf8(out).unwrap(),
        super::clipboard::osc52("copied")
    );
}

#[cfg(unix)]
#[test]
fn a_foreground_program_runs_in_its_folder_and_a_missing_one_says_so() {
    let dir = tempfile::tempdir().unwrap();
    assert!(super::run_foreground(&["true".into()], Some(dir.path())).is_ok());
    assert!(super::run_foreground(&[], None).is_err());
    assert!(super::run_foreground(&["/no/such/program".into()], None).is_err());
}

#[test]
fn board_keys_move_mark_and_filter() {
    let mut app = board_app();
    for name in ["delta", "epsilon"] {
        app.cards
            .push(card(name, Counts::default(), Upstream::None));
    }
    app.cards[1].probe = Some(Ok(snapshot(
        Counts::default(),
        Upstream::Tracking {
            ahead: 2,
            behind: 1,
        },
        &["main"],
    )));
    screen(&mut app, 100, 24);
    press(&mut app, KeyCode::PageDown);
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::PageUp);
    assert_eq!(
        super::state::selected(&app),
        Some(PathBuf::from("/repos/alpha"))
    );
    press(&mut app, KeyCode::Char('b'));
    assert_eq!(app.marked_repos(), vec![PathBuf::from("/repos/beta")]);
    press(&mut app, KeyCode::Char('p'));
    assert_eq!(app.marked_repos(), vec![PathBuf::from("/repos/beta")]);
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, "mark a d b p"));
    press(&mut app, KeyCode::Char('B'));
    assert_eq!(app.status_filter, Some(crate::app::MarkBy::Behind));
    press(&mut app, KeyCode::Char('P'));
    assert_eq!(app.status_filter, Some(crate::app::MarkBy::Ahead));
    press(&mut app, KeyCode::Char('A'));
    press(&mut app, KeyCode::Char('/'));
    type_line(&mut app, "xyz");
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.filter, "xy");
    ctrl(&mut app, 'u');
    assert!(app.filter.is_empty());
    press(&mut app, KeyCode::F(5));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::F(5));
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    ctrl(&mut app, 'c');
    assert!(app.gui.quit);
}

#[test]
fn the_help_scrolls_and_q_in_it_quits() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('?'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Down);
    assert_eq!(app.gui.help_scroll, 2);
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(app.gui.help_scroll, 1);
    press(&mut app, KeyCode::PageDown);
    screen(&mut app, 100, 24);
    press(&mut app, KeyCode::Home);
    assert_eq!(app.gui.help_scroll, 0);
    let lines = screen(&mut app, 100, 80);
    assert!(shown(&lines, " keys "), "a tall screen shows all keys");
    press(&mut app, KeyCode::Char('q'));
    assert!(app.gui.quit);
}

#[test]
fn the_mouse_picks_menu_entries_and_a_click_beside_closes_it() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('s'));
    screen(&mut app, 100, 30);
    let (y, _) = app.gui.menu_rows[1];
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Left), 50, y),
    );
    assert_eq!(app.sort, crate::domain::board::SortKey::Path);
    press(&mut app, KeyCode::Char('s'));
    screen(&mut app, 100, 30);
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Left), 0, 0),
    );
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    press(&mut app, KeyCode::Char('m'));
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "mark repositories first"));
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Esc);
}

#[test]
fn the_mouse_scrolls_and_folds_the_output_panel() {
    let (mut app, _) = ran_status();
    screen(&mut app, 100, 40);
    let area = app.gui.output_area;
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::ScrollUp, area.x, area.y),
    );
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::ScrollDown, area.x, area.y),
    );
    screen(&mut app, 100, 40);
    let section = super::output::lines(&app)
        .iter()
        .position(|l| matches!(l, super::output::OutLine::Section { .. }))
        .unwrap();
    app.gui.output_top = 0;
    let row = area.y + u16::try_from(section).unwrap();
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Left), area.x, row),
    );
    assert_eq!(app.gui.folded.len(), 1);
}

#[test]
fn a_click_on_the_x_beside_the_filter_text_clears_it() {
    let mut app = board_app();
    screen(&mut app, 100, 24);
    assert_eq!(app.gui.filter_clear_at, None, "no x without filter text");
    press(&mut app, KeyCode::Char('/'));
    type_line(&mut app, "al");
    let lines = screen(&mut app, 100, 24);
    assert!(lines[0].contains("/al x"), "{}", lines[0]);
    let (x, y) = app.gui.filter_clear_at.unwrap();
    assert_eq!(y, 0);
    assert_eq!(lines[0].chars().nth(usize::from(x)), Some('x'));
    // Only the left button, and only on the x.
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Right), x, y),
    );
    assert_eq!(app.filter, "al");
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Left), x, y),
    );
    assert!(app.filter.is_empty());
    assert!(
        matches!(app.gui.mode, super::state::Mode::Filter),
        "still typing into the field"
    );
    let lines = screen(&mut app, 100, 24);
    assert!(!lines[0].contains(" x"), "{}", lines[0]);
    assert_eq!(app.gui.filter_clear_at, None);
    // Outside the field the x is there too.
    type_line(&mut app, "be");
    press(&mut app, KeyCode::Enter);
    screen(&mut app, 100, 24);
    let (x, y) = app.gui.filter_clear_at.unwrap();
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Left), x, y),
    );
    assert!(app.filter.is_empty());
}

#[test]
fn a_click_on_a_favorite_shows_its_rows_and_a_right_click_its_menu() {
    let mut app = board_app();
    app.config
        .favorites
        .push(crate::domain::favorites::Favorite {
            name: "web".to_owned(),
            color: "blue".to_owned(),
            emoji: None,
            repos: vec![PathBuf::from("/repos/gamma")],
        });
    screen(&mut app, 100, 24);
    let (y, chips) = app.gui.favorites_at.clone();
    let x = chips[0].0;
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Left), x, y),
    );
    assert_eq!(app.active_favorite, Some(0));
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Right), x, y),
    );
    assert!(matches!(&app.gui.mode, super::state::Mode::Menu(m) if m.title == "web"));
    pick(&mut app, "Add the marked rows (none marked)");
    assert!(
        matches!(app.gui.mode, super::state::Mode::Menu(_)),
        "a greyed entry is not picked"
    );
    press(&mut app, KeyCode::Esc);
    // A second click shows all rows again; a hidden mark counts for nothing.
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Left), x, y),
    );
    assert_eq!(app.active_favorite, None);
    app.marked.insert(PathBuf::from("/repos/alpha"));
    press(&mut app, KeyCode::Char('f'));
    pick(&mut app, "web");
    pick(&mut app, "Add the marked rows");
    assert_eq!(app.config.favorites[0].repos.len(), 2);
    press(&mut app, KeyCode::Char('f'));
    pick(&mut app, "web");
    pick(&mut app, "Remove the marked rows");
    assert_eq!(app.config.favorites[0].repos.len(), 1);
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Add to web");
    assert_eq!(app.config.favorites[0].repos.len(), 2);
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Remove from web");
    assert_eq!(app.config.favorites[0].repos.len(), 1);
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Open");
    assert!(app.repo_view.is_some());
}

#[test]
fn the_repository_view_takes_the_mouse_and_scrolls_its_pane() {
    let (mut app, _) = repo_app();
    app.cards[0].probe = Some(Ok(snapshot(
        Counts {
            modified: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    open_view(&mut app);
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    let click = |row| mouse_event(MouseEventKind::Down(MouseButton::Left), list.x + 1, row);
    keys::on_mouse(&mut app, click(list.y));
    let lines = screen(&mut app, 120, 30);
    assert!(
        shown(&lines, "\u{25b8} src/"),
        "a click on the arrow folded it"
    );
    // A click on a folder's name selects it; a second one right after
    // it is a double click and unfolds it.
    let name = mouse_event(MouseEventKind::Down(MouseButton::Left), list.x + 3, list.y);
    keys::on_mouse(&mut app, name);
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "\u{25b8} src/"), "a click only selects");
    keys::on_mouse(&mut app, name);
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "\u{25be} src/"), "a double click unfolded it");
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::ScrollDown, list.x + 1, list.y),
    );
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::ScrollUp, list.x + 1, list.y),
    );
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::ScrollDown, 100, list.y),
    );
    keys::on_mouse(&mut app, mouse_event(MouseEventKind::ScrollUp, 100, list.y));
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Left), 100, 5),
    );
    keys::on_mouse(&mut app, mouse_event(MouseEventKind::Moved, 100, 5));
    for code in [
        KeyCode::Char('J'),
        KeyCode::Char('K'),
        KeyCode::PageDown,
        KeyCode::PageUp,
        KeyCode::Char('k'),
        KeyCode::Char('r'),
        KeyCode::F(5),
    ] {
        press(&mut app, code);
    }
    press(&mut app, KeyCode::Char('?'));
    assert!(app.gui.help);
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('3'));
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " Commits "));
    press(&mut app, KeyCode::Char('G'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('q'));
    assert!(app.repo_view.is_none());
}

#[test]
fn the_pane_says_what_is_being_read_or_went_wrong() {
    use crate::domain::details::{ChangeKind, DiffTarget, FileChange};
    let (mut app, _) = repo_app();
    open_view(&mut app);
    let view = app.repo_view.as_mut().unwrap();
    let added = FileChange {
        path: "empty.txt".into(),
        kind: ChangeKind::Added,
    };
    view.selected = Some(DiffTarget::File(added));
    view.diff = None;
    let text = |app: &App| {
        super::repo::pane_rows(app.repo_view.as_ref().unwrap())
            .iter()
            .map(|r| r.line.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(text(&app), "loading");
    app.repo_view.as_mut().unwrap().diff = Some(Err("broken".into()));
    assert_eq!(text(&app), "broken");
    // Both sections empty.
    app.repo_view.as_mut().unwrap().diff = Some(Ok(String::new()));
    assert!(text(&app).contains("no difference"));
    let view = app.repo_view.as_mut().unwrap();
    view.selected = Some(DiffTarget::File(FileChange {
        path: "same.txt".into(),
        kind: ChangeKind::Modified,
    }));
    assert!(text(&app).contains("no difference"));
    let view = app.repo_view.as_mut().unwrap();
    view.selected = Some(DiffTarget::Commit("aaaabbbb".into()));
    view.diff = Some(Ok("garbage".into()));
    assert!(text(&app).contains("this commit cannot be read"));
    let view = app.repo_view.as_mut().unwrap();
    view.details = None;
    assert_eq!(super::repo::rows(&app)[0].line.to_string(), "loading");
    app.repo_view.as_mut().unwrap().details = Some(Err("no repository".into()));
    assert_eq!(super::repo::rows(&app)[0].line.to_string(), "no repository");
    app.repo_view.as_mut().unwrap().details = Some(Ok(Default::default()));
    app.switch_repo_tab(crate::domain::details::RepoTab::Files);
    assert!(
        super::repo::rows(&app)[0]
            .line
            .to_string()
            .contains("clean")
    );
}

#[test]
fn the_commit_pane_keys_move_and_the_list_reads_on() {
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Default::default());
    *backend.log_length.lock().unwrap() = 230;
    let mut app = app_on_front::<Tui>(backend, Arc::new(FakeDesktop::default()), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));
    open_commits(&mut app);
    let commits = |app: &App| {
        app.repo_view
            .as_ref()
            .unwrap()
            .details
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .commits
            .len()
    };
    let before = commits(&app);
    let rows = super::repo::rows(&app);
    assert_eq!(
        rows.last().unwrap().line.to_string(),
        "more commits are read\u{2026}"
    );
    press(&mut app, KeyCode::Char('G'));
    crate::app::tests::settle(&mut app, |app| commits(app) > before);
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    press(&mut app, KeyCode::Tab);
    for code in [
        KeyCode::Char('j'),
        KeyCode::Down,
        KeyCode::Char('g'),
        KeyCode::Up,
        KeyCode::Char('J'),
    ] {
        press(&mut app, code);
    }
    screen(&mut app, 120, 12);
    press(&mut app, KeyCode::Char('G'));
    screen(&mut app, 120, 12);
    press(&mut app, KeyCode::Tab);
    assert!(!app.gui.pane_focus);
}

#[test]
fn a_line_edits_by_characters_not_bytes() {
    use super::widgets::Input;
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    let mut input = Input::new("äöü");
    assert_eq!(input.cursor_column(), 3);
    input.edit(key(KeyCode::Left));
    input.edit(key(KeyCode::Backspace));
    assert_eq!(input.text, "äü");
    input.edit(key(KeyCode::Home));
    input.edit(key(KeyCode::Delete));
    assert_eq!(input.text, "ü");
    input.edit(key(KeyCode::Right));
    input.edit(key(KeyCode::Right));
    input.edit(key(KeyCode::Char('x')));
    assert_eq!(input.text, "üx");
    input.edit(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    assert_eq!(input.cursor, 0);
    input.edit(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL));
    assert_eq!(input.cursor, input.text.len());
    input.edit(key(KeyCode::End));
    assert!(!input.edit(key(KeyCode::F(1))));
    input.set("abc", Some(99));
    assert_eq!(input.cursor, 3);
    input.set("ä", Some(1));
    assert_eq!(input.cursor, 2, "never inside a character");
    let mut empty = Input::default();
    empty.edit(key(KeyCode::Backspace));
    empty.edit(key(KeyCode::Delete));
    assert!(empty.text.is_empty());
}

#[test]
fn settings_rows_step_within_their_ranges() {
    use super::settings::Row;
    let mut app = board_app();
    press(&mut app, KeyCode::Char('S'));
    settings_to(&mut app, Row::FetchInterval);
    let before = app.config.fetch_interval_secs;
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(app.config.fetch_interval_secs, before + 10);
    press(&mut app, KeyCode::Char('h'));
    assert_eq!(app.config.fetch_interval_secs, before);
    settings_to(&mut app, Row::Autofetch);
    assert!(shown(&screen(&mut app, 100, 40), "[x] Autofetch"));
    press(&mut app, KeyCode::Enter);
    assert!(!app.config.autofetch);
    assert!(shown(&screen(&mut app, 100, 40), "[ ] Autofetch"));
    settings_to(&mut app, Row::FetchCap);
    press(&mut app, KeyCode::Right);
    assert_eq!(app.config.fetch_cap_per_hour, 130);
    app.config.fetch_cap_per_hour = 10;
    press(&mut app, KeyCode::Left);
    assert_eq!(app.config.fetch_cap_per_hour, 10, "not below 10");
    settings_to(&mut app, Row::FetchPause);
    assert!(shown(&screen(&mut app, 100, 40), "15 min"));
    app.config.fetch_pause_mins = 1;
    press(&mut app, KeyCode::Left);
    assert_eq!(app.config.fetch_pause_mins, 1, "not below a minute");
    press(&mut app, KeyCode::Right);
    assert_eq!(app.config.fetch_pause_mins, 2);
    settings_to(&mut app, Row::ScanDepth);
    app.config.scan_depth = 1;
    press(&mut app, KeyCode::Left);
    assert_eq!(app.config.scan_depth, 1, "not below 1");
    press(&mut app, KeyCode::Right);
    assert_eq!(app.config.scan_depth, 2);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('k'));
    press(&mut app, KeyCode::Up);
    let rows = super::settings::rows(&app);
    assert_eq!(rows[super::settings::cursor(&app, &rows)], Row::ScanDepth);
    app.config.auto_insert_single_match = false;
    let lines = screen(&mut app, 100, 40);
    assert!(shown(&lines, "[ ] Tab inserts"));
    settings_to(&mut app, Row::Button(0));
    let first = app.config.buttons[0].label.clone();
    press(&mut app, KeyCode::Right);
    assert_eq!(app.config.buttons[1].label, first, "moved down");
    let lines = screen(&mut app, 100, 40);
    assert!(shown(&lines, "a: git arguments"));
    press(&mut app, KeyCode::Char('?'));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::F(5));
    settings_to(&mut app, Row::About);
    press(&mut app, KeyCode::Enter);
    settings_to(&mut app, Row::Back);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.settings_page, crate::app::SettingsPage::Settings);
    press(&mut app, KeyCode::Char('q'));
    assert!(!app.settings_open);
}

#[test]
fn the_completion_popup_moves_both_ways_and_esc_closes_it() {
    let mut app = board_app();
    app.cards[0].probe = Some(Ok(snapshot(
        Counts::default(),
        Upstream::None,
        &["main", "feature-a", "feature-b"],
    )));
    app.marked.insert(PathBuf::from("/repos/alpha"));
    app.vocab.subcommands = vec!["switch".to_owned(), "status".to_owned()];
    app.config.auto_insert_single_match = true;
    press(&mut app, KeyCode::Char(':'));
    type_line(&mut app, "swi");
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        app.gui.cli.input.text, "switch ",
        "a single match is typed in"
    );
    type_line(&mut app, "f");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    type_line(&mut app, "e");
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " complete "));
    press(&mut app, KeyCode::Esc);
    assert!(app.gui.cli.popup.is_none());
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    app.history = crate::domain::history::History::from_lines(["one", "two"].map(str::to_owned));
    ctrl(&mut app, 'u');
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Down);
    assert_eq!(app.gui.cli.input.text, "two");
    ctrl(&mut app, 'r');
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " history "));
    type_line(&mut app, "zzz");
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "no matches"));
}

#[test]
fn the_board_names_every_state_of_a_card() {
    use crate::domain::status::{Head, RepoState};
    let mut snap = snapshot(Counts::default(), Upstream::Gone, &["main"]);
    snap.status.head = Head::Detached("abc1234".into());
    snap.state = RepoState::Rebasing;
    snap.tags = vec!["v2".into(), "v1".into()];
    assert_eq!(board::branch_text(&snap), "detached @ abc1234");
    assert_eq!(board::tag_text(&snap), "v2 +1");
    assert_eq!(board::tree_text(&snap), "clean rebasing");
    assert_eq!(board::sync_text(&snap, None), "upstream gone");
    snap.status.head = Head::Unborn("main".into());
    snap.state = RepoState::Merging;
    snap.tags = vec!["v1".into()];
    assert_eq!(board::branch_text(&snap), "main (no commits)");
    assert_eq!(board::tag_text(&snap), "v1");
    assert_eq!(board::tree_text(&snap), "clean merging");
    let mut failed = card("alpha", Counts::default(), Upstream::None);
    failed.last_command = Some(false);
    assert_eq!(board::last_text(&failed, false).0, "failed");
    assert_eq!(board::last_text(&failed, true).0, "running");
    let mut app = board_app();
    let mut tagged = snapshot(Counts::default(), Upstream::None, &["main"]);
    tagged.tags = vec!["v1".into(), "v0".into()];
    tagged.commit = Some(crate::domain::repo::Commit {
        hash: "abcdef0123".into(),
        short: "abcdef0".into(),
        subject: "Start".into(),
    });
    app.cards[0].probe = Some(Ok(tagged));
    app.cards[0].last_command = Some(true);
    app.toast("hello");
    let lines = screen(&mut app, 120, 24);
    assert!(shown(&lines, "v1 v0"));
    assert!(shown(&lines, "abcdef0 Start"));
    assert!(shown(&lines, "last command: ok"));
    assert!(shown(&lines, "hello"));
}

#[test]
fn a_destructive_command_in_several_rows_asks_first() {
    let mut app = board_app();
    app.marked.insert(PathBuf::from("/repos/alpha"));
    app.marked.insert(PathBuf::from("/repos/beta"));
    app.run_cli_line("reset --hard");
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, " Destructive command "));
    press(&mut app, KeyCode::Char('x'));
    assert!(app.confirm.is_some(), "other keys do nothing");
    press(&mut app, KeyCode::Esc);
    assert!(app.confirm.is_none());
}

#[test]
fn backtick_flips_the_file_list_between_tree_and_flat() {
    let (mut app, _) = repo_app();
    app.cards[0].probe = Some(Ok(snapshot(
        Counts {
            modified: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    open_view(&mut app);
    press(&mut app, KeyCode::Char('`'));
    assert!(!app.config.file_tree);
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "M src/main.rs"));
    assert!(shown(&lines, "A src/ui/deep/new.rs"));
    assert!(!shown(&lines, "\u{25be} src/"));
    press(&mut app, KeyCode::Char('`'));
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "\u{25be} src/"));
}

#[test]
fn shift_up_and_down_step_through_earlier_commit_messages() {
    let (mut app, _backend) = repo_app();
    open_view(&mut app);
    let mut history = crate::domain::commit_message::MessageHistory::default();
    history.messages = vec!["Earlier\n\nWith a body.".into(), "First".into()];
    app.commit_dialog = Some(crate::app::CommitDialog {
        text: "typed".into(),
        history,
        ..Default::default()
    });
    let shift = |app: &mut App, code: KeyCode| {
        on_event(app, Event::Key(KeyEvent::new(code, KeyModifiers::SHIFT)));
    };
    let text = |app: &App| app.commit_dialog.as_ref().unwrap().text.clone();
    shift(&mut app, KeyCode::Up);
    assert_eq!(text(&app), "Earlier\n\nWith a body.");
    shift(&mut app, KeyCode::Up);
    assert_eq!(text(&app), "First");
    shift(&mut app, KeyCode::Down);
    shift(&mut app, KeyCode::Down);
    assert_eq!(text(&app), "typed");
    // The cursor is at the end: typing goes on there.
    type_line(&mut app, "!");
    assert_eq!(text(&app), "typed!");
}

#[test]
fn c_opens_the_commit_box_where_ctrl_s_or_three_enters_send() {
    use crate::domain::staging::FileState;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.states.insert(
            "src/main.rs".into(),
            FileState {
                index: 'M',
                worktree: '.',
            },
        );
    }
    app.cards[0].probe = Some(Ok(snapshot(
        Counts {
            modified: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    open_view(&mut app);
    press(&mut app, KeyCode::Char('c'));
    assert!(app.commit_dialog.is_some());
    type_line(&mut app, "Fix it");
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " Commit "));
    assert!(shown(&lines, "Ctrl+S commits"));
    for _ in 0..3 {
        press(&mut app, KeyCode::Enter);
    }
    assert!(app.commit_dialog.as_ref().unwrap().running.is_some());
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_none());
    press(&mut app, KeyCode::Char('c'));
    type_line(&mut app, "Again");
    on_event(
        &mut app,
        Event::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)),
    );
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_none());
    let runs = backend.runs.lock().unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].1[..2], ["commit", "--file"]);
}

#[test]
fn the_stash_tab_lists_the_stashes_and_space_applies_one() {
    use crate::domain::details::StashEntry;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.stashes.push(StashEntry {
            hash: "cafe".into(),
            name: "stash@{0}".into(),
            subject: "On main: src/".into(),
        });
    }
    open_view(&mut app);
    press(&mut app, KeyCode::Char('5'));
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " 5 Stash "));
    assert!(shown(&lines, "stash@{0} On main: src/"));
    press(&mut app, KeyCode::Char(' '));
    crate::app::tests::settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
    assert_eq!(
        backend.runs.lock().unwrap()[0].1,
        ["stash", "apply", "stash@{0}"]
    );
    press(&mut app, KeyCode::Char('d'));
    assert!(app.confirm.is_some(), "a drop asks");
}

#[test]
fn six_shows_where_head_has_been() {
    use crate::domain::details::parse_reflog;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.reflog =
            parse_reflog("aaaabbbb\taaaabbb\tHEAD@{0}\tcheckout: moving from main to side\n");
    }
    open_view(&mut app);
    press(&mut app, KeyCode::Char('6'));
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " 6 Reflog "));
    assert!(shown(&lines, "aaaabbb checkout moving from main to side"));
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "aaaabbbb [main] [v9]"), "the step's commit");
}

#[test]
fn a_on_a_commit_goes_to_the_board_where_ctrl_s_applies_it() {
    let (mut app, backend) = repo_app();
    app.cards
        .push(card("beta", Counts::default(), Upstream::None));
    open_commits(&mut app);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    press(&mut app, KeyCode::Char('a'));
    assert!(app.repo_view.is_none());
    let lines = screen(&mut app, 120, 30);
    assert!(
        shown(&lines, "Apply aaaabbb Fix the thing from alpha"),
        "{lines:#?}"
    );
    app.marked.insert(PathBuf::from("/repos/beta"));
    on_event(
        &mut app,
        Event::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)),
    );
    assert!(app.apply.is_none());
    crate::app::tests::settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
    let (dir, args) = backend.runs.lock().unwrap()[0].clone();
    assert_eq!(dir, PathBuf::from("/repos/beta"));
    assert_eq!(args[0], "apply");
}

#[test]
fn the_detail_strip_shows_the_chips_and_the_menu_copies_their_links() {
    use crate::domain::services::{Light, ServiceChip};
    let mut app = board_app();
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.remotes = vec![crate::domain::remote::Remote {
        name: "origin".into(),
        url: "git@github.com:o/r.git".into(),
    }];
    app.cards[0].probe = Some(Ok(snap));
    app.cards[0].chips = vec![
        ServiceChip {
            text: "PR #12".into(),
            light: Light::Green,
            url: Some("https://github.com/o/r/pull/12".into()),
            hint: String::new(),
        },
        ServiceChip {
            text: "CI".into(),
            light: Light::Red,
            url: Some("https://github.com/o/r/actions/runs/1".into()),
            hint: String::new(),
        },
    ];
    let lines = screen(&mut app, 100, 30);
    assert!(
        shown(&lines, "ssh github.com/o/r  PR #12  CI"),
        "{lines:#?}"
    );
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Copy the link of PR #12");
    assert_eq!(
        app.gui.copies,
        vec!["https://github.com/o/r/pull/12".to_owned()]
    );
}

/// The index of the first row of the shown tab whose line holds `text`.
fn row_of(app: &App, text: &str) -> usize {
    super::repo::rows(app)
        .iter()
        .position(|r| r.line.to_string().contains(text))
        .unwrap_or_else(|| panic!("no row with {text}"))
}

fn put_cursor(app: &mut App, text: &str) {
    let at = row_of(app, text);
    let tab = app.repo_view.as_ref().unwrap().tab;
    app.gui.view_cursor.insert(tab, at);
}

fn settle_runs(app: &mut App, backend: &FakeBackend, count: usize) {
    crate::app::tests::settle(app, |_| backend.runs.lock().unwrap().len() >= count);
}

fn dirty_view() -> (App, Arc<FakeBackend>) {
    let (mut app, backend) = repo_app();
    app.cards[0].probe = Some(Ok(snapshot(
        Counts {
            modified: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    open_view(&mut app);
    (app, backend)
}

#[test]
fn the_files_tab_keys_stage_edit_and_discard_a_file() {
    let (mut app, backend) = dirty_view();
    put_cursor(&mut app, "main.rs");
    press(&mut app, KeyCode::Char(' '));
    settle_runs(&mut app, &backend, 1);
    let first = backend.runs.lock().unwrap()[0].1.clone();
    assert!(first.iter().any(|a| a == "add"), "{first:?}");
    assert!(first.iter().any(|a| a == "src/main.rs"), "{first:?}");
    press(&mut app, KeyCode::Char('e'));
    assert!(
        app.toasts
            .iter()
            .any(|t| t.text == "src/main.rs is not in the working tree")
    );
    press(&mut app, KeyCode::Char('d'));
    let super::state::Mode::Menu(menu) = &app.gui.mode else {
        panic!("d opens the discard menu");
    };
    assert_eq!(menu.title, "src/main.rs");
    let labels: Vec<String> = menu.shown().iter().map(|i| i.label.clone()).collect();
    assert_eq!(labels.len(), 2, "the discards alone: {labels:?}");
}

#[test]
fn a_right_click_on_a_file_offers_edit_stage_and_stash() {
    let (mut app, backend) = dirty_view();
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    let at = row_of(&app, "main.rs");
    let row = list.y + u16::try_from(at).unwrap();
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Right), list.x + 1, row),
    );
    let super::state::Mode::Menu(menu) = &app.gui.mode else {
        panic!("the right click opens the file menu");
    };
    let labels: Vec<String> = menu.shown().iter().map(|i| i.label.clone()).collect();
    assert_eq!(labels[0], "Edit (not in the working tree)", "{labels:?}");
    assert!(labels.iter().any(|l| l == "Stash\u{2026}"), "{labels:?}");
    pick(&mut app, "Stash\u{2026}");
    assert!(matches!(&app.gui.mode, super::state::Mode::Prompt(_)));
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 1);
    let run = backend.runs.lock().unwrap()[0].1.clone();
    assert!(run.iter().any(|a| a == "stash"), "{run:?}");
    // A folder has no Edit.
    let at = row_of(&app, "src/");
    let row = list.y + u16::try_from(at).unwrap();
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Right), list.x + 1, row),
    );
    let super::state::Mode::Menu(menu) = &app.gui.mode else {
        panic!("the right click opens the folder menu");
    };
    assert!(menu.shown().iter().all(|i| !i.label.starts_with("Edit")));
}

#[test]
fn the_stash_tab_applies_pops_and_drops_a_stash() {
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.stashes = vec![crate::domain::details::StashEntry {
            hash: "5ta5h".into(),
            name: "stash@{0}".into(),
            subject: "WIP on main: try".into(),
        }];
    }
    open_view(&mut app);
    press(&mut app, KeyCode::Char('5'));
    put_cursor(&mut app, "WIP on main: try");
    press(&mut app, KeyCode::Char(' '));
    settle_runs(&mut app, &backend, 1);
    press(&mut app, KeyCode::Char('P'));
    settle_runs(&mut app, &backend, 2);
    let runs: Vec<Vec<String>> = backend
        .runs
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.1.clone())
        .collect();
    assert_eq!(runs[0], ["stash", "apply", "stash@{0}"]);
    assert_eq!(runs[1], ["stash", "pop", "stash@{0}"]);
    press(&mut app, KeyCode::Char('d'));
    assert!(app.confirm.is_some(), "a drop asks first");
    app.confirm = None;
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    let at = row_of(&app, "WIP on main: try");
    let row = list.y + u16::try_from(at).unwrap();
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Right), list.x + 1, row),
    );
    assert!(
        matches!(&app.gui.mode, super::state::Mode::Menu(m) if m.title == "stash@{0}"),
        "the right click opens the stash menu"
    );
}

#[test]
fn o_checks_out_the_one_branch_of_a_graph_row_and_a_right_click_lists_the_ways() {
    let (mut app, backend) = graph_app();
    open_view(&mut app);
    press(&mut app, KeyCode::Char('4'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view.as_ref().is_some_and(|v| v.graph.is_some())
    });
    put_cursor(&mut app, "Work on the side");
    press(&mut app, KeyCode::Char('o'));
    settle_runs(&mut app, &backend, 1);
    let run = backend.runs.lock().unwrap()[0].1.clone();
    assert!(run.iter().any(|a| a == "side-branch"), "{run:?}");
    screen(&mut app, 140, 34);
    let list = app.gui.list_area;
    let at = row_of(&app, "Tip of main");
    let row = list.y + u16::try_from(at).unwrap() - u16::try_from(app.gui.list_top).unwrap();
    keys::on_mouse(
        &mut app,
        mouse_event(MouseEventKind::Down(MouseButton::Right), list.x + 1, row),
    );
    let super::state::Mode::Menu(menu) = &app.gui.mode else {
        panic!("the right click opens the checkout menu");
    };
    assert_eq!(menu.title, "check out");
    assert!(menu.shown().len() > 1, "main and the commit");
}

/// The drawn cells, to look at their styles.
fn drawn(app: &mut App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| board::draw(frame, app)).unwrap();
    terminal.backend().buffer().clone()
}

fn is_dim(buffer: &ratatui::buffer::Buffer, x: u16, y: u16) -> bool {
    buffer[(x, y)]
        .modifier
        .contains(ratatui::style::Modifier::DIM)
}

/// Whether every cell of the line is dimmed.
fn line_is_dim(buffer: &ratatui::buffer::Buffer, y: u16) -> bool {
    (0..buffer.area.width).all(|x| is_dim(buffer, x, y))
}

/// Whether no cell of the line is dimmed.
fn line_is_bright(buffer: &ratatui::buffer::Buffer, y: u16) -> bool {
    (0..buffer.area.width).all(|x| !is_dim(buffer, x, y))
}

/// The line of the screen that shows the text.
fn line_of(buffer: &ratatui::buffer::Buffer, text: &str) -> u16 {
    (0..buffer.area.height)
        .find(|&y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .contains(text)
        })
        .unwrap()
}

#[test]
fn with_the_keys_on_the_table_nothing_is_dimmed() {
    let mut app = board_app();
    let buffer = drawn(&mut app, 100, 24);
    assert!((0..24).all(|y| line_is_bright(&buffer, y)));
}

#[test]
fn the_command_line_dims_everything_else_while_it_has_the_keys() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char(':'));
    assert_eq!(app.gui.mode, super::state::Mode::Command);
    let buffer = drawn(&mut app, 100, 24);
    assert!(line_is_bright(&buffer, 22), "the command line");
    assert!(line_is_dim(&buffer, 0), "the toolbar");
    assert!(line_is_dim(&buffer, line_of(&buffer, "alpha")), "the table");
    assert!(line_is_dim(&buffer, 23), "the status line");
    // Back on the board everything is bright again.
    press(&mut app, KeyCode::Esc);
    let buffer = drawn(&mut app, 100, 24);
    assert!((0..24).all(|y| line_is_bright(&buffer, y)));
}

#[test]
fn the_filter_dims_everything_but_its_text_while_it_has_the_keys() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('/'));
    type_line(&mut app, "al");
    assert_eq!(app.gui.mode, super::state::Mode::Filter);
    let buffer = drawn(&mut app, 100, 24);
    // The x stands one column after the filter text.
    let (x, y) = app.gui.filter_clear_at.unwrap();
    assert_eq!(y, 0);
    for (at, symbol) in [(x - 4, "/"), (x - 3, "a"), (x - 2, "l")] {
        assert_eq!(buffer[(at, 0)].symbol(), symbol);
        assert!(!is_dim(&buffer, at, 0), "{symbol} is bright");
    }
    assert!(is_dim(&buffer, 0, 0), "the rest of the toolbar");
    assert!(is_dim(&buffer, x - 5, 0), "left of the filter");
    assert!(is_dim(&buffer, x, 0), "the x");
    assert!(line_is_dim(&buffer, 1), "the buttons");
    assert!(line_is_dim(&buffer, line_of(&buffer, "alpha")), "the table");
    assert!(line_is_dim(&buffer, 22), "the command line");
}

#[test]
fn the_output_panel_dims_everything_else_while_it_has_the_keys() {
    let (mut app, _) = ran_status();
    drawn(&mut app, 100, 40);
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.gui.mode, super::state::Mode::Output);
    let buffer = drawn(&mut app, 100, 40);
    let panel = app.gui.output_area;
    assert!(panel.height > 0);
    // The panel with its title line above the output.
    for y in panel.y - 1..panel.y + panel.height {
        assert!(line_is_bright(&buffer, y), "line {y} of the panel");
    }
    assert!(line_is_dim(&buffer, 0), "the toolbar");
    assert!(line_is_dim(&buffer, line_of(&buffer, "alpha")), "the table");
    assert!(line_is_dim(&buffer, 38), "the command line");
}

/// Click the left button on this cell: press and release.
fn click(app: &mut App, column: u16, row: u16) {
    keys::on_mouse(
        app,
        mouse_event(MouseEventKind::Down(MouseButton::Left), column, row),
    );
    keys::on_mouse(
        app,
        mouse_event(MouseEventKind::Up(MouseButton::Left), column, row),
    );
}

/// Draw, and click the label where the screen shows it; the label has to
/// be recorded there as something to click.
fn click_label(app: &mut App, label: &str) {
    let lines = screen(app, 100, 30);
    let width = u16::try_from(label.chars().count()).unwrap();
    let area = app
        .gui
        .targets
        .iter()
        .map(|target| target.area)
        .find(|area| {
            let drawn: String = lines[usize::from(area.y)]
                .chars()
                .skip(usize::from(area.x))
                .take(usize::from(area.width))
                .collect();
            area.width == width && drawn == label
        })
        .unwrap_or_else(|| panic!("nothing to click says {label}"));
    click(app, area.x + area.width - 1, area.y);
}

/// Left and right clicks and the wheel on the first board row, which must
/// reach nothing: no mark, no other selection, no menu.
fn nothing_reaches_the_board(app: &mut App) {
    let mode = app.gui.mode.clone();
    let selected = super::state::selected(app);
    let marked = app.marked.clone();
    let (y, _) = app.gui.rows_at[0].clone();
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Down(MouseButton::Right),
        MouseEventKind::ScrollDown,
        MouseEventKind::ScrollUp,
    ] {
        keys::on_mouse(app, mouse_event(kind, 1, y));
    }
    assert_eq!(app.gui.mode, mode);
    assert_eq!(super::state::selected(app), selected);
    assert_eq!(app.marked, marked);
}

/// A board with alpha marked and a destructive command waiting for its
/// answer.
fn asking_app() -> (App, Arc<FakeBackend>) {
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    for name in ["alpha", "beta"] {
        app.cards
            .push(card(name, Counts::default(), Upstream::None));
        app.marked.insert(PathBuf::from(format!("/repos/{name}")));
    }
    app.run_cli_line("reset --hard");
    assert!(app.confirm.is_some());
    (app, backend)
}

#[test]
fn the_confirm_box_takes_the_mouse_and_its_keys_can_be_clicked() {
    let (mut app, backend) = asking_app();
    screen(&mut app, 100, 30);
    nothing_reaches_the_board(&mut app);
    assert!(
        app.confirm.is_some(),
        "a click beside the box leaves it open"
    );
    click_label(&mut app, "Esc cancels");
    assert!(app.confirm.is_none());
    assert!(backend.runs.lock().unwrap().is_empty());
    app.run_cli_line("reset --hard");
    click_label(&mut app, "Enter runs");
    assert!(app.confirm.is_none());
    crate::app::tests::settle(&mut app, |_| backend.runs.lock().unwrap().len() == 2);
}

#[test]
fn a_prompt_takes_the_mouse_and_keeps_its_text_on_a_right_click() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('+'));
    type_line(&mut app, "/no/such/place");
    screen(&mut app, 100, 30);
    nothing_reaches_the_board(&mut app);
    assert!(
        matches!(&app.gui.mode, super::state::Mode::Prompt(p) if p.input.text == "/no/such/place"),
        "the typed text is still there"
    );
    click_label(&mut app, "Esc: cancel");
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    let answered = |app: &App| app.toasts.iter().any(|t| t.text.starts_with("No folder"));
    assert!(!answered(&app), "nothing was answered");
    press(&mut app, KeyCode::Char('+'));
    type_line(&mut app, "/no/such/place");
    click_label(&mut app, "Enter: done");
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    assert!(answered(&app), "the answer was taken: {:?}", app.toasts);
}

#[test]
fn the_favorite_form_changes_color_and_emoji_and_saves_on_clicks() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "New favorite\u{2026}");
    type_line(&mut app, "etl");
    screen(&mut app, 100, 30);
    nothing_reaches_the_board(&mut app);
    let before = app.favorite_dialog.as_ref().unwrap().draft.clone();
    // The arrows are the four first things to click: color back and on,
    // emoji back and on. The name has the keys.
    let arrow = |app: &mut App, index: usize| {
        screen(app, 100, 30);
        let area = app.gui.targets[index].area;
        click(app, area.x, area.y);
    };
    arrow(&mut app, 1);
    let draft = app.favorite_dialog.as_ref().unwrap().draft.clone();
    assert_ne!(draft.color, before.color, "the color after it");
    assert!(
        matches!(&app.gui.mode, super::state::Mode::Favorite(f) if f.name.text == "etl"),
        "the name is untouched"
    );
    arrow(&mut app, 0);
    assert_eq!(
        app.favorite_dialog.as_ref().unwrap().draft.color,
        before.color,
        "and back"
    );
    arrow(&mut app, 3);
    let emoji = app.favorite_dialog.as_ref().unwrap().draft.emoji.clone();
    assert_ne!(emoji, before.emoji);
    arrow(&mut app, 2);
    assert_eq!(
        app.favorite_dialog.as_ref().unwrap().draft.emoji,
        before.emoji
    );
    arrow(&mut app, 3);
    // The color row's arrow stands where the screen shows it.
    let lines = screen(&mut app, 100, 30);
    let area = app.gui.targets[0].area;
    assert_eq!(
        lines[usize::from(area.y)].chars().nth(usize::from(area.x)),
        Some('\u{25c0}')
    );
    assert!(lines[usize::from(area.y)].contains("color"));
    click_label(&mut app, "Tab: next field");
    assert!(
        matches!(&app.gui.mode, super::state::Mode::Favorite(f) if f.field == super::favorites::Field::Name)
    );
    click_label(&mut app, "Enter: save");
    assert_eq!(app.config.favorites.len(), 1);
    assert_eq!(app.config.favorites[0].name, "etl");
    assert_eq!(app.config.favorites[0].emoji, emoji);
    // Esc cancels another one.
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "New favorite\u{2026}");
    click_label(&mut app, "Esc: cancel");
    assert!(app.favorite_dialog.is_none());
    assert_eq!(app.config.favorites.len(), 1);
}

#[test]
fn the_commit_box_takes_the_mouse_and_its_keys_can_be_clicked() {
    use crate::domain::staging::FileState;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.states.insert(
            "src/main.rs".into(),
            FileState {
                index: 'M',
                worktree: '.',
            },
        );
    }
    app.cards[0].probe = Some(Ok(snapshot(
        Counts {
            modified: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    open_view(&mut app);
    press(&mut app, KeyCode::Char('c'));
    type_line(&mut app, "Fix it");
    screen(&mut app, 100, 30);
    // Nothing reaches the repository view under the box.
    let tab = app.repo_view.as_ref().map(|view| view.tab);
    let cursor = app.gui.view_cursor.clone();
    let list = app.gui.list_area;
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Down(MouseButton::Right),
        MouseEventKind::ScrollDown,
    ] {
        keys::on_mouse(&mut app, mouse_event(kind, list.x + 1, list.y + 1));
    }
    assert_eq!(app.gui.view_cursor, cursor);
    assert_eq!(app.repo_view.as_ref().map(|view| view.tab), tab);
    assert_eq!(app.gui.mode, super::state::Mode::Board, "no menu opened");
    assert_eq!(app.commit_dialog.as_ref().unwrap().text, "Fix it");
    click_label(&mut app, "Esc cancels");
    assert!(app.commit_dialog.is_none());
    assert!(backend.runs.lock().unwrap().is_empty());
    press(&mut app, KeyCode::Char('c'));
    type_line(&mut app, "Fix it");
    click_label(&mut app, "Ctrl+S commits");
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_none());
    let runs = backend.runs.lock().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].1[..2], ["commit", "--file"]);
}

#[test]
fn the_wheel_scrolls_the_help_and_a_click_on_it_closes_it() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('?'));
    let lines = screen(&mut app, 100, 24);
    assert!(shown(&lines, " a click or any other key closes "));
    keys::on_mouse(&mut app, mouse_event(MouseEventKind::ScrollDown, 50, 12));
    assert_eq!(app.gui.help_scroll, 3);
    keys::on_mouse(&mut app, mouse_event(MouseEventKind::ScrollUp, 50, 12));
    assert_eq!(app.gui.help_scroll, 0);
    // The help is 64 columns wide in the middle: column 1 is beside it.
    let (y, _) = app.gui.rows_at[0].clone();
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Down(MouseButton::Right),
    ] {
        keys::on_mouse(&mut app, mouse_event(kind, 1, y));
    }
    assert!(app.gui.help, "a click beside it leaves it open");
    assert!(app.marked.is_empty());
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    click(&mut app, 50, 12);
    assert!(!app.gui.help);
    assert!(!app.gui.quit);
    assert!(app.marked.is_empty());
}

#[test]
fn the_filter_field_and_the_command_line_swallow_clicks_on_the_board() {
    let mut app = board_app();
    press(&mut app, KeyCode::Char('/'));
    screen(&mut app, 100, 24);
    nothing_reaches_the_board(&mut app);
    click_label(&mut app, "Enter, Esc: done");
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    press(&mut app, KeyCode::Char(':'));
    screen(&mut app, 100, 24);
    nothing_reaches_the_board(&mut app);
    click_label(&mut app, "Esc: board");
    assert_eq!(app.gui.mode, super::state::Mode::Board);
}

#[test]
fn enter_on_the_command_line_can_be_clicked() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));
    app.marked.insert(PathBuf::from("/repos/alpha"));
    press(&mut app, KeyCode::Char(':'));
    type_line(&mut app, "status -s");
    click_label(&mut app, "Enter: run");
    crate::app::tests::settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
    assert_eq!(backend.runs.lock().unwrap()[0].1, ["status", "-s"]);
}

/// Where the rows of the command line's list take a click, top to bottom:
/// everything to click above the command line of a screen 30 lines high.
fn list_rows(app: &App) -> Vec<ratatui::layout::Rect> {
    app.gui
        .targets
        .iter()
        .map(|target| target.area)
        .filter(|area| area.y < 28)
        .collect()
}

#[test]
fn a_click_on_a_row_of_the_completion_list_accepts_it() {
    let mut app = board_app();
    app.cards[0].probe = Some(Ok(snapshot(
        Counts::default(),
        Upstream::None,
        &["main", "feature-a", "feature-b"],
    )));
    app.marked.insert(PathBuf::from("/repos/alpha"));
    app.vocab.subcommands = vec!["switch".to_owned()];
    press(&mut app, KeyCode::Char(':'));
    type_line(&mut app, "switch f");
    press(&mut app, KeyCode::Tab);
    assert!(app.gui.cli.popup.is_some());
    let lines = screen(&mut app, 100, 30);
    let rows = super::cli::rows(&mut app);
    assert!(rows.len() > 1, "{rows:?}");
    assert_eq!(list_rows(&app).len(), rows.len());
    // The second row, while the first is the selected one.
    let area = list_rows(&app)[1];
    assert!(
        lines[usize::from(area.y)].contains(&rows[1].text),
        "{}",
        lines[usize::from(area.y)]
    );
    click(&mut app, area.x, area.y);
    assert!(app.gui.cli.popup.is_none());
    assert_eq!(app.gui.cli.input.text, rows[1].line);
    assert_eq!(app.gui.mode, super::state::Mode::Command);
    // And a row above the selected one.
    ctrl(&mut app, 'u');
    type_line(&mut app, "switch f");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Down);
    screen(&mut app, 100, 30);
    let rows = super::cli::rows(&mut app);
    let area = list_rows(&app)[0];
    click(&mut app, area.x, area.y);
    assert!(app.gui.cli.popup.is_none());
    assert_eq!(app.gui.cli.input.text, rows[0].line);
    // With the list open Esc closes it, by a click too.
    ctrl(&mut app, 'u');
    type_line(&mut app, "switch f");
    press(&mut app, KeyCode::Tab);
    assert!(app.gui.cli.popup.is_some());
    click_label(&mut app, "Esc: close");
    assert!(app.gui.cli.popup.is_none());
    assert_eq!(app.gui.mode, super::state::Mode::Command);
}

/// Click the right button on this cell.
fn right_click(app: &mut App, column: u16, row: u16) {
    keys::on_mouse(
        app,
        mouse_event(MouseEventKind::Down(MouseButton::Right), column, row),
    );
}

/// Where the board drew what does this on a click of this button.
fn spot_of(
    app: &App,
    button: MouseButton,
    action: &super::actions::Action,
) -> ratatui::layout::Rect {
    app.gui
        .spots
        .iter()
        .find(|spot| spot.button == button && spot.action == *action)
        .map(|spot| spot.area)
        .unwrap_or_else(|| panic!("nothing to click does {action:?}"))
}

/// What the screen shows in this area of one line.
fn drawn_in(lines: &[String], area: ratatui::layout::Rect) -> String {
    lines[usize::from(area.y)]
        .chars()
        .skip(usize::from(area.x))
        .take(usize::from(area.width))
        .collect()
}

/// The column where this line shows the text; the line is plain ASCII up
/// to there.
fn column_of(line: &str, text: &str) -> u16 {
    let at = line
        .find(text)
        .unwrap_or_else(|| panic!("{text} is not in {line}"));
    u16::try_from(at).unwrap()
}

#[test]
fn the_toolbar_takes_clicks_on_what_names_a_key() {
    use crate::app::MarkBy;
    use crate::domain::board::SortKey;
    let mut app = board_app();
    app.cards[1].probe = Some(Ok(snapshot(
        Counts {
            untracked: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    click_label(&mut app, "sort: name");
    assert!(matches!(app.gui.mode, super::state::Mode::Menu(_)));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.sort, SortKey::Path);
    // The mark keys; a right click marks the other rows.
    click_label(&mut app, "d");
    assert_eq!(app.marked_repos(), vec![PathBuf::from("/repos/beta")]);
    let alt_key = |app: &App, c: char| {
        let keys = vec![KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)];
        app.gui
            .right_targets
            .iter()
            .find(|target| target.keys == keys)
            .map(|target| target.area)
            .unwrap_or_else(|| panic!("no right click on {c}"))
    };
    let lines = screen(&mut app, 100, 30);
    let area = alt_key(&app, 'd');
    assert_eq!(drawn_in(&lines, area), "d");
    right_click(&mut app, area.x, area.y);
    assert_eq!(
        app.marked_repos(),
        vec![PathBuf::from("/repos/alpha"), PathBuf::from("/repos/gamma")]
    );
    click_label(&mut app, "a");
    assert_eq!(app.marked_repos().len(), 3);
    let area = alt_key(&app, 'a');
    right_click(&mut app, area.x, area.y);
    assert!(app.marked_repos().is_empty());
    // The filter buttons.
    click_label(&mut app, "[D] dirty (1)");
    assert_eq!(app.status_filter, Some(MarkBy::Dirty));
    press(&mut app, KeyCode::Char('A'));
    assert_eq!(app.status_filter, None);
    // The filter field, empty and with text.
    click_label(&mut app, "/ filter");
    assert_eq!(app.gui.mode, super::state::Mode::Filter);
    type_line(&mut app, "al");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    click_label(&mut app, "/al");
    assert_eq!(app.gui.mode, super::state::Mode::Filter);
    press(&mut app, KeyCode::Enter);
    app.filter.clear();
    // The key hints; a right click on them is nothing.
    let lines = screen(&mut app, 100, 30);
    right_click(&mut app, column_of(&lines[0], "q quit"), 0);
    assert!(!app.gui.quit);
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    click_label(&mut app, "? keys");
    assert!(app.gui.help);
    press(&mut app, KeyCode::Esc);
    click_label(&mut app, "q quit");
    assert!(app.gui.quit);
}

#[test]
fn a_click_on_a_column_heading_sorts_by_that_column() {
    use crate::domain::board::SortKey;
    for kawaii in [false, true] {
        let mut app = board_app();
        if kawaii {
            app.config.theme = crate::domain::config::Theme::Kawaii;
        }
        let lines = screen(&mut app, 110, 24);
        let y = app.gui.table.y;
        let header = &lines[usize::from(y)];
        for (name, sort) in [
            ("branch", SortKey::Branch),
            ("tag", SortKey::Tag),
            ("tree", SortKey::DirtyFirst),
            ("sync", SortKey::BehindFirst),
            ("repository", SortKey::Name),
        ] {
            click(&mut app, column_of(header, name), y);
            assert_eq!(app.sort, sort, "{name}, kawaii: {kawaii}");
        }
        click(&mut app, column_of(header, "repository"), y);
        assert_eq!(app.sort, SortKey::Name, "a second click changes nothing");
        // Nothing sorts by the last command.
        click(&mut app, column_of(header, "last"), y);
        assert_eq!(app.sort, SortKey::Name);
        assert_eq!(app.gui.mode, super::state::Mode::Board);
        assert!(app.marked.is_empty());
    }
    // An empty board has no headings.
    let mut app = app();
    screen(&mut app, 100, 24);
    assert!(app.gui.spots.is_empty());
}

#[test]
fn the_detail_strip_takes_clicks_on_buttons_favorites_remote_and_chips() {
    use super::actions::Action;
    use crate::domain::services::{Light, ServiceChip};
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.remotes = vec![crate::domain::remote::Remote {
        name: "origin".into(),
        url: "git@github.com:o/r.git".into(),
    }];
    app.cards[0].probe = Some(Ok(snap));
    app.cards[0].chips = vec![
        ServiceChip {
            text: "PR #12".into(),
            light: Light::Green,
            url: Some("https://github.com/o/r/pull/12".into()),
            hint: String::new(),
        },
        ServiceChip {
            text: "CI".into(),
            light: Light::Grey,
            url: None,
            hint: String::new(),
        },
    ];
    app.config
        .favorites
        .push(crate::domain::favorites::Favorite {
            name: "web".to_owned(),
            color: "blue".to_owned(),
            emoji: None,
            repos: vec![PathBuf::from("/repos/alpha")],
        });
    // The favorite's chip, as the one in the line of favorites.
    let lines = screen(&mut app, 100, 30);
    let chip = spot_of(&app, MouseButton::Left, &Action::ToggleFavorite(0));
    assert!(drawn_in(&lines, chip).contains("web"));
    click(&mut app, chip.x, chip.y);
    assert_eq!(app.active_favorite, Some(0));
    click(&mut app, chip.x, chip.y);
    assert_eq!(app.active_favorite, None);
    // The remote and the chip with a link copy, as in the row's menu.
    let url = "git@github.com:o/r.git".to_owned();
    let remote = spot_of(&app, MouseButton::Left, &Action::Copy(url.clone()));
    assert_eq!(drawn_in(&lines, remote), "ssh github.com/o/r");
    click(&mut app, remote.x, remote.y);
    let link = "https://github.com/o/r/pull/12".to_owned();
    let pr = spot_of(&app, MouseButton::Left, &Action::Copy(link.clone()));
    assert_eq!(drawn_in(&lines, pr), "PR #12");
    click(&mut app, pr.x + pr.width - 1, pr.y);
    assert_eq!(app.gui.copies, vec![url, link]);
    let copying = app
        .gui
        .spots
        .iter()
        .filter(|spot| matches!(spot.action, Action::Copy(_)))
        .count();
    assert_eq!(copying, 2, "a chip without a link takes no click");
    // A right click on the remote lists the remotes to track.
    right_click(&mut app, remote.x, remote.y);
    assert!(matches!(app.gui.mode, super::state::Mode::Menu(_)));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.gui.mode, super::state::Mode::Board);
    // A card button runs on the row.
    let first = app.config.buttons[0].clone();
    click_label(&mut app, &format!("1 {}", first.label));
    crate::app::tests::settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
    assert_eq!(
        backend.runs.lock().unwrap()[0].0,
        PathBuf::from("/repos/alpha")
    );
}

/// A board that is about to apply a commit of alpha to the marked beta.
fn applying() -> (App, Arc<FakeBackend>) {
    let (mut app, backend) = repo_app();
    app.cards
        .push(card("beta", Counts::default(), Upstream::None));
    open_commits(&mut app);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    press(&mut app, KeyCode::Char('a'));
    assert!(app.apply.is_some());
    app.marked.insert(PathBuf::from("/repos/beta"));
    (app, backend)
}

#[test]
fn the_apply_bar_applies_and_cancels_on_a_click() {
    let (mut app, backend) = applying();
    click_label(&mut app, "Esc cancels");
    assert!(app.apply.is_none());
    assert!(backend.runs.lock().unwrap().is_empty());
    let (mut app, backend) = applying();
    click_label(&mut app, "Ctrl+S applies");
    assert!(app.apply.is_none());
    crate::app::tests::settle(&mut app, |_| !backend.runs.lock().unwrap().is_empty());
    let (dir, args) = backend.runs.lock().unwrap()[0].clone();
    assert_eq!(dir, PathBuf::from("/repos/beta"));
    assert_eq!(args[0], "apply");
}

#[test]
fn the_output_title_takes_clicks_and_a_click_on_the_board_takes_the_keys_back() {
    use super::state::Mode;
    let (mut app, desktop) = ran_status();
    let alpha = PathBuf::from("/repos/alpha");
    // A click on a row gives the keys back to the board and marks.
    click_label(&mut app, "Tab: focus");
    assert_eq!(app.gui.mode, Mode::Output);
    screen(&mut app, 100, 30);
    let (y, _) = app.gui.rows_at[0].clone();
    click(&mut app, 1, y);
    assert_eq!(app.gui.mode, Mode::Board);
    assert!(!app.marked.contains(&alpha), "the click unmarked the row");
    // So does a click on what names a key, which then acts.
    click_label(&mut app, "Tab: focus");
    click_label(&mut app, "? keys");
    assert_eq!(app.gui.mode, Mode::Board);
    assert!(app.gui.help);
    press(&mut app, KeyCode::Esc);
    // The wheel and a click in the panel leave the keys where they are.
    click_label(&mut app, "Tab: focus");
    keys::on_mouse(&mut app, mouse_event(MouseEventKind::ScrollDown, 1, y));
    assert_eq!(app.gui.mode, Mode::Output);
    let panel = app.gui.output_area;
    click(&mut app, panel.x, panel.y);
    assert_eq!(app.gui.mode, Mode::Output);
    click_label(&mut app, "e/E: pager");
    assert_eq!(desktop.files.lock().unwrap().len(), 1);
    assert_eq!(app.gui.mode, Mode::Output);
    click_label(&mut app, "Tab: board");
    assert_eq!(app.gui.mode, Mode::Board);
    // Hide, and clear from the focused panel.
    click_label(&mut app, "o: hide");
    assert!(app.config.output_hidden);
    press(&mut app, KeyCode::Char('o'));
    click_label(&mut app, "Tab: focus");
    click_label(&mut app, "C: clear");
    assert!(app.log.is_empty());
    assert_eq!(app.gui.mode, Mode::Output, "the key went to the panel");
}

#[test]
fn the_board_takes_no_click_while_the_filter_or_the_command_line_has_the_keys() {
    use crate::domain::board::SortKey;
    let mut app = board_app();
    app.cards[1].probe = Some(Ok(snapshot(
        Counts {
            untracked: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    )));
    press(&mut app, KeyCode::Char('/'));
    let lines = screen(&mut app, 100, 30);
    assert!(app.gui.spots.is_empty());
    assert!(app.gui.right_targets.is_empty());
    assert_eq!(app.gui.targets.len(), 1, "only the field's own key");
    let header = app.gui.table.y;
    let dirty = column_of(&lines[1], "[D]");
    let branch = column_of(&lines[usize::from(header)], "branch");
    click(&mut app, dirty, 1);
    click(&mut app, branch, header);
    assert!(app.filter.is_empty(), "nothing was typed");
    assert_eq!(app.status_filter, None);
    assert_eq!(app.sort, SortKey::Name);
    assert_eq!(app.gui.mode, super::state::Mode::Filter);
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char(':'));
    screen(&mut app, 100, 30);
    assert!(app.gui.spots.is_empty());
    assert!(app.gui.right_targets.is_empty());
    click(&mut app, dirty, 1);
    click(&mut app, branch, header);
    assert!(app.gui.cli.input.text.is_empty(), "nothing was typed");
    assert_eq!(app.status_filter, None);
    assert_eq!(app.sort, SortKey::Name);
    assert_eq!(app.gui.mode, super::state::Mode::Command);
}

/// The wheel, one step down or up, on this cell.
fn wheel(app: &mut App, down: bool, column: u16, row: u16) {
    let kind = if down {
        MouseEventKind::ScrollDown
    } else {
        MouseEventKind::ScrollUp
    };
    keys::on_mouse(app, mouse_event(kind, column, row));
}

/// Draw the repository view, and where it drew this text to take a left
/// click that is no key.
fn pane_spot(app: &mut App, text: &str) -> ratatui::layout::Rect {
    let lines = screen(app, 120, 34);
    app.gui
        .spots
        .iter()
        .filter(|spot| spot.button == MouseButton::Left)
        .map(|spot| spot.area)
        .find(|area| drawn_in(&lines, *area).contains(text))
        .unwrap_or_else(|| panic!("nothing to click shows {text}"))
}

#[test]
fn the_repository_view_takes_clicks_on_its_head_and_tab_lines() {
    use crate::domain::details::RepoTab;
    let (mut app, backend) = dirty_view();
    let tab = |app: &App| app.repo_view.as_ref().unwrap().tab;
    press(&mut app, KeyCode::Char('1'));
    click_label(&mut app, " 3 Commits ");
    assert_eq!(tab(&app), RepoTab::Commits);
    let lines = screen(&mut app, 100, 30);
    assert!(!shown(&lines, "c commit"), "only the Files tab commits");
    click_label(&mut app, "[<]");
    assert_eq!(tab(&app), RepoTab::Files);
    click_label(&mut app, "[>]");
    assert_eq!(tab(&app), RepoTab::Commits);
    click_label(&mut app, " 1 Files ");
    assert_eq!(tab(&app), RepoTab::Files);
    // The switch names what a click gives.
    let tree = app.repo_view.as_ref().unwrap().tree;
    click_label(&mut app, if tree { "` flat" } else { "` tree" });
    assert_eq!(app.repo_view.as_ref().unwrap().tree, !tree);
    click_label(&mut app, if tree { "` tree" } else { "` flat" });
    assert_eq!(app.repo_view.as_ref().unwrap().tree, tree);
    // With the keys in the pane Tab gives them back, and says so; Esc is
    // no step back to the list.
    click_label(&mut app, "Tab pane");
    assert!(app.gui.pane_focus);
    let lines = screen(&mut app, 100, 30);
    assert!(!shown(&lines, "Esc list"));
    assert!(!shown(&lines, "Esc close"), "Esc leaves from the tab line");
    click_label(&mut app, "Tab list");
    assert!(!app.gui.pane_focus);
    assert!(app.repo_view.is_some());
    let read = *backend.details_read.lock().unwrap();
    click_label(&mut app, "r refresh");
    crate::app::tests::settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
    // Nothing is staged, so the commit asks first; the box then takes the
    // clicks, and the view under it none.
    click_label(&mut app, "c commit");
    assert!(app.confirm.is_some());
    let lines = screen(&mut app, 100, 30);
    let column = column_of(&lines[1], " 3 Commits ");
    click(&mut app, column + 1, 1);
    assert!(app.confirm.is_some());
    assert_eq!(tab(&app), RepoTab::Files);
    press(&mut app, KeyCode::Esc);
    assert!(app.confirm.is_none());
    assert!(app.repo_view.is_some(), "Esc only cancelled the question");
    let back = pane_spot(&mut app, "[back(esc)]");
    click(&mut app, back.x, back.y);
    assert!(app.repo_view.is_none());
}

#[test]
fn the_commits_tab_names_the_rewrite_keys_and_takes_their_clicks() {
    let (mut app, _backend) = dirty_view();
    let rewrites = ["W reword", "D drop", "F fixup"];
    let lines = screen(&mut app, 100, 30);
    for key in rewrites {
        assert!(!shown(&lines, key), "only the Commits tab names {key}");
    }
    press(&mut app, KeyCode::Char('3'));
    // They come last: a narrow line cuts them first.
    let lines = screen(&mut app, 120, 30);
    let at = |label: &str| column_of(&lines[0], label);
    assert!(at("y copy") < at("W reword"));
    assert!(at("W reword") < at("D drop"));
    assert!(at("D drop") < at("F fixup"));
    // A click on a key is the key: W opens the commit box on the commit.
    click(&mut app, at("W reword") + 1, 0);
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_some());
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " Reword aaaabbb "));
}

#[test]
fn a_click_on_the_repository_views_top_takes_the_keys_back_from_the_pane() {
    use crate::domain::details::RepoTab;
    let (mut app, _) = dirty_view();
    let tab = |app: &App| app.repo_view.as_ref().unwrap().tab;
    press(&mut app, KeyCode::Char('1'));
    click_label(&mut app, "Tab pane");
    assert!(app.gui.pane_focus);
    click_label(&mut app, " 3 Commits ");
    assert!(!app.gui.pane_focus, "the list has the keys again");
    assert_eq!(tab(&app), RepoTab::Commits);
    click_label(&mut app, "Tab pane");
    assert!(app.gui.pane_focus);
    let tree = app.repo_view.as_ref().unwrap().tree;
    click_label(&mut app, if tree { "` flat" } else { "` tree" });
    assert!(!app.gui.pane_focus);
    assert_eq!(app.repo_view.as_ref().unwrap().tree, !tree);
}

#[test]
fn the_wheel_scrolls_what_lies_under_it_and_reads_the_history_on() {
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Default::default());
    *backend.log_length.lock().unwrap() = 230;
    let mut app = app_on_front::<Tui>(backend, Arc::new(FakeDesktop::default()), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));
    open_commits(&mut app);
    let commits = |app: &App| {
        app.repo_view
            .as_ref()
            .unwrap()
            .details
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .commits
            .len()
    };
    let at = |app: &App| super::repo::cursor(app, usize::MAX);
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    let pane = app.gui.pane_area;
    assert!(pane.x > list.x && pane.y == list.y, "{list:?} {pane:?}");
    // Over the head and the tab lines the wheel does nothing.
    for row in [0, 1] {
        wheel(&mut app, true, list.x + 1, row);
        wheel(&mut app, true, pane.x + 1, row);
    }
    assert_eq!(at(&app), 0);
    assert_eq!(app.gui.pane_scroll, 0);
    // Over the pane it scrolls the pane, over the list the list.
    wheel(&mut app, true, pane.x + 1, pane.y);
    assert_eq!(app.gui.pane_scroll, 3);
    assert_eq!(at(&app), 0);
    wheel(&mut app, false, pane.x + 1, pane.y);
    assert_eq!(app.gui.pane_scroll, 0);
    wheel(&mut app, true, list.x + 1, list.y);
    assert_eq!(at(&app), 3);
    assert_eq!(app.gui.pane_scroll, 0);
    wheel(&mut app, false, list.x + 1, list.y);
    assert_eq!(at(&app), 0);
    // At the end of the list the history reads on, as with the keys.
    let before = commits(&app);
    for _ in 0..=before / 3 {
        wheel(&mut app, true, list.x + 1, list.y);
    }
    crate::app::tests::settle(&mut app, |app| commits(app) > before);
}

#[test]
fn shift_a_amends_the_newest_commit_and_its_menu_offers_it() {
    use crate::domain::status::RepoState;
    let (mut app, backend) = repo_app();
    let mut snap = snapshot(
        Counts::default(),
        Upstream::Tracking {
            ahead: 0,
            behind: 0,
        },
        &["main"],
    );
    snap.status.tracking = Some("origin/main".into());
    let labels = |app: &App| -> Vec<String> {
        let super::state::Mode::Menu(menu) = &app.gui.mode else {
            panic!("the right click opens the menu of the commit");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };

    // In a rebase nothing is amended: no key, no entry.
    let mut rebasing = snap.clone();
    rebasing.state = RepoState::Rebasing;
    *backend.snapshot.lock().unwrap() = Some(rebasing.clone());
    app.cards[0].probe = Some(Ok(rebasing));
    open_view(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('A'));
    assert!(app.commit_dialog.is_none());
    assert!(!app.repo_view.as_ref().unwrap().amend_wanted);
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert!(!labels(&app).contains(&"Amend\u{2026}".to_owned()));
    press(&mut app, KeyCode::Esc);

    // The box opens with the whole message and says the commit is pushed.
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    app.cards[0].probe = Some(Ok(snap));
    press(&mut app, KeyCode::Char('A'));
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_some());
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " Amend the last commit "));
    assert!(shown(&lines, "Fix the thing"));
    assert!(shown(&lines, "Because it was broken."));
    assert!(shown(
        &lines,
        "This commit is already on origin/main; amending it needs a force push."
    ));
    type_line(&mut app, " Really.");
    ctrl(&mut app, 's');
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_none());
    {
        let runs = backend.runs.lock().unwrap();
        let args = &runs.last().unwrap().1;
        assert_eq!(args[..3], ["commit", "--amend", "--file"]);
        assert_eq!(
            std::fs::read_to_string(&args[3]).unwrap(),
            "Fix the thing\n\nBecause it was broken. Really."
        );
    }

    // The menu of the row offers the same.
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert!(labels(&app).contains(&"Amend\u{2026}".to_owned()));
    pick(&mut app, "Amend\u{2026}");
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_some());
    assert!(app.commit_dialog.as_ref().unwrap().amend);
    press(&mut app, KeyCode::Esc);
    assert!(app.commit_dialog.is_none());
}

#[test]
fn a_stopped_rebase_takes_its_keys_and_clicks_and_a_conflicted_file_offers_its_sides() {
    use crate::domain::details::ChangeKind;
    use crate::domain::staging::FileState;
    use crate::domain::status::RepoState;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.files[0].kind = ChangeKind::Conflict;
        let both = FileState {
            index: 'U',
            worktree: 'U',
        };
        details.states.insert("src/main.rs".to_owned(), both);
    }
    // The card is read again after every command, and what was read before
    // may still be on its way: the state is set anew before each step.
    let in_state = |app: &mut App, state: RepoState| {
        let counts = Counts {
            conflicts: 1,
            ..Counts::default()
        };
        let mut snap = snapshot(counts, Upstream::None, &["main"]);
        snap.state = state;
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        app.cards[0].probe = Some(Ok(snap));
    };
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let labels = |app: &App| -> Vec<String> {
        let super::state::Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };

    // Nothing is in progress: nothing is offered, and the keys do nothing.
    in_state(&mut app, RepoState::Normal);
    open_view(&mut app);
    press(&mut app, KeyCode::Char('1'));
    let lines = screen(&mut app, 100, 30);
    assert!(!shown(&lines, "stopped"), "{lines:#?}");
    assert!(!shown(&lines, "C continue"));
    for key in ['C', 'S', 'X'] {
        press(&mut app, KeyCode::Char(key));
    }
    assert!(app.confirm.is_none());
    assert!(backend.runs.lock().unwrap().is_empty());

    in_state(&mut app, RepoState::Rebasing);
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "rebase stopped"), "{lines:#?}");
    for label in ["C continue", "S skip", "X abort", "r refresh"] {
        assert!(shown(&lines, label), "{label}: {lines:#?}");
    }
    click_label(&mut app, "C continue");
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), "-c core.editor=true rebase --continue");
    in_state(&mut app, RepoState::Rebasing);
    press(&mut app, KeyCode::Char('S'));
    settle_runs(&mut app, &backend, 2);
    assert_eq!(ran(1), "rebase --skip");

    // An abort asks first.
    in_state(&mut app, RepoState::Rebasing);
    click_label(&mut app, "X abort");
    assert!(app.confirm.is_some());
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " Abort rebase "), "{lines:#?}");
    assert!(shown(&lines, "Abort the rebase?"), "{lines:#?}");
    press(&mut app, KeyCode::Esc);
    assert!(app.confirm.is_none());
    assert!(app.repo_view.is_some());
    in_state(&mut app, RepoState::Rebasing);
    press(&mut app, KeyCode::Char('X'));
    assert!(app.confirm.is_some());
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 3);
    assert_eq!(ran(2), "rebase --abort");

    // A merge has nothing to skip, and names the sides its own way.
    in_state(&mut app, RepoState::Merging);
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "merge stopped"), "{lines:#?}");
    assert!(shown(&lines, "C continue") && shown(&lines, "X abort"));
    assert!(!shown(&lines, "S skip"));
    press(&mut app, KeyCode::Char('S'));
    put_cursor(&mut app, "main.rs");
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(
        labels(&app)[..2],
        ["Take my version", "Take the merged-in version"]
    );
    assert_eq!(labels(&app).len(), 4, "the sides and the discards");
    press(&mut app, KeyCode::Esc);
    // A file that is not in conflict has the discards alone.
    put_cursor(&mut app, "notes.txt");
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(labels(&app).len(), 2, "{:?}", labels(&app));
    press(&mut app, KeyCode::Esc);

    // In a rebase the sides are the branch's and the commit's; the right
    // click has them after Edit.
    in_state(&mut app, RepoState::Rebasing);
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    let at = row_of(&app, "main.rs");
    right_click(&mut app, list.x + 1, list.y + u16::try_from(at).unwrap());
    let offered = labels(&app);
    assert_eq!(offered[0], "Edit (not in the working tree)", "{offered:?}");
    assert_eq!(
        offered[1..3],
        ["Take the branch's version", "Take the commit's version"]
    );
    assert!(offered.iter().any(|l| l == "Stage"), "{offered:?}");
    pick(&mut app, "Take the commit's version");
    settle_runs(&mut app, &backend, 5);
    assert_eq!(
        ran(3),
        "--literal-pathspecs checkout --theirs -- src/main.rs"
    );
    assert_eq!(ran(4), "--literal-pathspecs add -- src/main.rs");
}

#[test]
fn a_right_click_on_a_commit_or_a_reflog_step_offers_what_its_keys_do() {
    use crate::domain::details::{DiffTarget, parse_reflog};
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.reflog =
            parse_reflog("aaaabbbb\taaaabbb\tHEAD@{0}\tcheckout: moving from main to side\n");
    }
    app.cards
        .push(card("beta", Counts::default(), Upstream::None));
    open_view(&mut app);
    for tab in ['6', '3'] {
        press(&mut app, KeyCode::Char(tab));
        screen(&mut app, 120, 34);
        let list = app.gui.list_area;
        right_click(&mut app, list.x + 1, list.y);
        let super::state::Mode::Menu(menu) = &app.gui.mode else {
            panic!("the right click opens the menu of the row in tab {tab}");
        };
        assert_eq!(menu.title, "aaaabbbb");
        let labels: Vec<String> = menu.shown().iter().map(|i| i.label.clone()).collect();
        let mut offered = vec![
            "Apply to repositories\u{2026}",
            "Copy\u{2026}",
            "Go to parent\u{2026}",
        ];
        // The newest commit of the branch can be amended, a step cannot.
        // It is the first of the repository too: reworded, not dropped.
        if tab == '3' {
            offered.push("Amend\u{2026}");
            offered.push("Revert");
            offered.push("Reword\u{2026}");
        }
        offered.push("Reset to here\u{2026}");
        // A commit of Commits has tags, a step of the Reflog does not.
        if tab == '3' {
            offered.push("Tags\u{2026}");
        }
        assert_eq!(labels, offered);
        assert_eq!(
            app.repo_view.as_ref().unwrap().selected,
            Some(DiffTarget::Commit("aaaabbbb".to_owned())),
            "the row is picked"
        );
        press(&mut app, KeyCode::Esc);
    }
    settle_diff(&mut app);
    screen(&mut app, 120, 34);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert!(
        app.repo_view.as_ref().unwrap().diff.is_some(),
        "a picked row is not read again"
    );
    pick(&mut app, "Copy\u{2026}");
    pick(&mut app, "Copy mail ada@example.org");
    assert_eq!(app.gui.copies, vec!["ada@example.org".to_owned()]);
    right_click(&mut app, list.x + 1, list.y);
    // The one parent is gone to straight away; the list does not hold it,
    // so it is marked in the Graph tab.
    pick(&mut app, "Go to parent\u{2026}");
    let view = app.repo_view.as_ref().unwrap();
    assert_eq!(view.tab, crate::domain::details::RepoTab::Graph);
    assert_eq!(
        view.selected,
        Some(DiffTarget::Commit("bbbbcccc".to_owned()))
    );
    press(&mut app, KeyCode::Char('3'));
    right_click(&mut app, list.x + 1, list.y);
    pick(&mut app, "Apply to repositories\u{2026}");
    assert!(app.repo_view.is_none());
    assert_eq!(app.apply.as_ref().unwrap().hash, "aaaabbbb");
}

#[test]
fn the_menu_of_a_graph_row_applies_its_commit_too() {
    let (mut app, _) = graph_app();
    open_view(&mut app);
    press(&mut app, KeyCode::Char('4'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view.as_ref().is_some_and(|v| v.graph.is_some())
    });
    screen(&mut app, 140, 34);
    let list = app.gui.list_area;
    let at = row_of(&app, "Tip of main");
    let row = list.y + u16::try_from(at).unwrap() - u16::try_from(app.gui.list_top).unwrap();
    right_click(&mut app, list.x + 1, row);
    let super::state::Mode::Menu(menu) = &app.gui.mode else {
        panic!("the right click opens the checkout menu");
    };
    let labels: Vec<String> = menu.shown().iter().map(|i| i.label.clone()).collect();
    assert_eq!(
        labels[labels.len() - 3..],
        [
            "Apply to repositories\u{2026}",
            "Reset to here\u{2026}",
            "Tags\u{2026}"
        ]
    );
    pick(&mut app, "Apply to repositories\u{2026}");
    assert!(app.repo_view.is_none());
    assert_eq!(app.apply.as_ref().unwrap().hash, "aa01");
}

#[test]
fn shift_r_resets_the_branch_to_the_commit_of_the_row_and_hard_asks_first() {
    use super::state::Mode;
    use crate::domain::details::{StashEntry, parse_reflog};
    use crate::domain::status::RepoState;
    let (mut app, backend) = graph_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.reflog =
            parse_reflog("ccccdddd\tccccddd\tHEAD@{0}\tcommit (amend): Fix the thing\n");
        details.stashes.push(StashEntry {
            hash: "cafe".into(),
            name: "stash@{0}".into(),
            subject: "On main: src/".into(),
        });
    }
    // The card is read again after every command, and what was read before
    // may still be on its way: the state is set anew before each step.
    let in_state = |app: &mut App, state: RepoState| {
        let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
        snap.state = state;
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        app.cards[0].probe = Some(Ok(snap));
    };
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let menu_of = |app: &App| -> (String, Vec<String>) {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        let labels = menu.shown().iter().map(|i| i.label.clone()).collect();
        (menu.title.clone(), labels)
    };
    let ways = [
        "Soft: keep the changes since, staged",
        "Mixed: keep the changes since, unstaged",
        "Hard: throw the changes since away",
    ];

    // In a rebase the branch is not reset: no key, no entry.
    in_state(&mut app, RepoState::Rebasing);
    open_view(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('R'));
    assert_eq!(app.gui.mode, Mode::Board);
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    let (_, labels) = menu_of(&app);
    assert!(!labels.contains(&"Reset to here\u{2026}".to_owned()));
    press(&mut app, KeyCode::Esc);

    // The key offers the three ways; soft runs without a question.
    in_state(&mut app, RepoState::Normal);
    press(&mut app, KeyCode::Char('R'));
    let (title, labels) = menu_of(&app);
    assert_eq!(title, "reset to aaaabbbb");
    assert_eq!(labels, ways);
    pick(&mut app, ways[0]);
    assert!(app.confirm.is_none());
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), "reset --soft aaaabbbb");

    // The menu of the row offers the same; mixed does not ask either.
    in_state(&mut app, RepoState::Normal);
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    pick(&mut app, "Reset to here\u{2026}");
    assert_eq!(menu_of(&app).0, "reset to aaaabbbb");
    pick(&mut app, ways[1]);
    assert!(app.confirm.is_none());
    settle_runs(&mut app, &backend, 2);
    assert_eq!(ran(1), "reset --mixed aaaabbbb");

    // Hard asks first and names the files that lose their changes.
    in_state(&mut app, RepoState::Normal);
    press(&mut app, KeyCode::Char('R'));
    pick(&mut app, ways[2]);
    let (heading, question) = app.confirm.clone().expect("hard asks").ask.unwrap();
    assert_eq!(heading, "Reset hard");
    assert_eq!(
        question,
        "Reset hard to aaaabbb? 3 files with uncommitted changes are thrown away."
    );
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " Reset hard "), "{lines:#?}");
    assert!(shown(&lines, "Reset hard to aaaabbb?"), "{lines:#?}");
    press(&mut app, KeyCode::Esc);
    assert!(app.confirm.is_none());
    assert!(app.repo_view.is_some());
    assert_eq!(backend.runs.lock().unwrap().len(), 2);
    in_state(&mut app, RepoState::Normal);
    press(&mut app, KeyCode::Char('R'));
    pick(&mut app, ways[2]);
    assert!(app.confirm.is_some());
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 3);
    assert_eq!(ran(2), "reset --hard aaaabbbb");

    // A step of the Reflog and a commit of the Graph take the key too; the
    // menu of a Graph row has the entry after its checkouts.
    in_state(&mut app, RepoState::Normal);
    press(&mut app, KeyCode::Char('6'));
    put_cursor(&mut app, "commit (amend)");
    press(&mut app, KeyCode::Char('R'));
    assert_eq!(menu_of(&app).0, "reset to ccccdddd");
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('4'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view.as_ref().is_some_and(|v| v.graph.is_some())
    });
    in_state(&mut app, RepoState::Normal);
    put_cursor(&mut app, "Work on the side");
    press(&mut app, KeyCode::Char('R'));
    assert_eq!(
        menu_of(&app),
        ("reset to 51de".to_owned(), ways.map(String::from).to_vec())
    );
    press(&mut app, KeyCode::Esc);

    // A stash is no place for the branch.
    press(&mut app, KeyCode::Char('5'));
    put_cursor(&mut app, "stash@{0}");
    press(&mut app, KeyCode::Char('R'));
    assert_eq!(app.gui.mode, Mode::Board);
}

#[test]
fn shift_v_reverts_the_commit_of_the_row_at_once_and_a_merge_is_not_offered() {
    use super::state::Mode;
    use crate::domain::details::{parse_log, parse_reflog};
    use crate::domain::status::RepoState;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.commits = parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n",
        );
        details.reflog = parse_reflog("aaaabbbb\taaaabbb\tHEAD@{0}\tcommit: Fix the thing\n");
    }
    // The card is read again after every command, and what was read before
    // may still be on its way: the state is set anew before each step.
    let in_state = |app: &mut App, state: RepoState| {
        let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
        snap.state = state;
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        app.cards[0].probe = Some(Ok(snap));
    };
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };
    let revert = "Revert".to_owned();

    // In a rebase nothing is reverted: no key, no entry.
    in_state(&mut app, RepoState::Rebasing);
    open_view(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('V'));
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert!(!labels(&app).contains(&revert));
    press(&mut app, KeyCode::Esc);

    // The key reverts at once: no menu, no question.
    in_state(&mut app, RepoState::Normal);
    press(&mut app, KeyCode::Char('V'));
    assert_eq!(app.gui.mode, Mode::Board);
    assert!(app.confirm.is_none());
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), "revert --no-edit aaaabbbb");

    // The menu of the row does the same, after Amend and before the
    // rewrites and the reset.
    in_state(&mut app, RepoState::Normal);
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    let offered = labels(&app);
    assert_eq!(
        offered[offered.len() - 6..],
        [
            "Amend\u{2026}",
            "Revert",
            "Reword\u{2026}",
            "Drop\u{2026}",
            "Reset to here\u{2026}",
            "Tags\u{2026}"
        ]
    );
    pick(&mut app, "Revert");
    assert!(app.confirm.is_none());
    settle_runs(&mut app, &backend, 2);
    assert_eq!(ran(1), "revert --no-edit aaaabbbb");

    // A merge is not reverted: no key, no entry.
    in_state(&mut app, RepoState::Normal);
    put_cursor(&mut app, "Merge side");
    press(&mut app, KeyCode::Char('V'));
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    let row = u16::try_from(row_of(&app, "Merge side")).unwrap();
    right_click(&mut app, list.x + 1, list.y + row);
    let offered = labels(&app);
    assert!(offered.contains(&"Reset to here\u{2026}".to_owned()));
    assert!(!offered.contains(&revert));
    press(&mut app, KeyCode::Esc);

    // Nor is a step of the Reflog, though its commit is one of the branch.
    press(&mut app, KeyCode::Char('6'));
    press(&mut app, KeyCode::Char('V'));
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert!(!labels(&app).contains(&revert));
    press(&mut app, KeyCode::Esc);
    assert_eq!(backend.runs.lock().unwrap().len(), 2);
}

#[test]
fn shift_w_rewords_and_shift_d_drops_the_commit_of_the_row_after_asking() {
    use super::state::Mode;
    use crate::domain::details::{parse_log, parse_reflog};
    use crate::domain::status::RepoState;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.commits = parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n\
             eeee0000\teeee000\tAda Lovelace\t1500000000\t2017-07-14 02:40\t\tOlder one\t99990000\n\
             99990000\t9999000\tAda Lovelace\t1400000000\t2014-05-13 16:53\t\tFirst\t\n",
        );
        details.reflog = parse_reflog("aaaabbbb\taaaabbb\tHEAD@{0}\tcommit: Fix the thing\n");
    }
    // What git says is on the upstream branch.
    *backend.pushed.lock().unwrap() = vec!["eeee0000".into(), "99990000".into()];
    // The card is read again after every command, and what was read before
    // may still be on its way: the state is set anew before each step.
    let in_state = |app: &mut App, state: RepoState| {
        let upstream = Upstream::Tracking {
            ahead: 2,
            behind: 0,
        };
        let mut snap = snapshot(Counts::default(), upstream, &["main"]);
        snap.status.tracking = Some("origin/main".into());
        snap.state = state;
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        app.cards[0].probe = Some(Ok(snap));
    };
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };
    let (reword, drop) = ("Reword\u{2026}".to_owned(), "Drop\u{2026}".to_owned());
    let waits = |app: &App| app.repo_view.as_ref().unwrap().rewrite_wanted.is_some();
    // The menu of the row with this text.
    let menu_of = |app: &mut App, text: &str| {
        screen(app, 120, 30);
        let list = app.gui.list_area;
        let row = u16::try_from(row_of(app, text)).unwrap();
        right_click(app, list.x + 1, list.y + row);
    };

    // In a rebase nothing is rewritten: no key, no entry.
    in_state(&mut app, RepoState::Rebasing);
    open_view(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('W'));
    press(&mut app, KeyCode::Char('D'));
    assert!(!waits(&app));
    menu_of(&mut app, "Fix the thing");
    assert!(!labels(&app).contains(&reword));
    assert!(!labels(&app).contains(&drop));
    press(&mut app, KeyCode::Esc);

    // D asks first, and Enter drops the commit.
    in_state(&mut app, RepoState::Normal);
    press(&mut app, KeyCode::Char('D'));
    assert!(app.confirm.is_none(), "git has not answered yet");
    crate::app::tests::settle(&mut app, |a| a.confirm.is_some());
    assert_eq!(
        app.confirm.clone().unwrap().ask.unwrap().1,
        "Drop aaaabbb \"Fix the thing\"? The commit is removed from the branch."
    );
    assert!(backend.runs.lock().unwrap().is_empty());
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 1);
    assert_eq!(
        ran(0),
        "rebase --autostash --rebase-merges --onto aaaabbbb^ aaaabbbb"
    );

    // W opens the commit box on the commit; the newest is amended.
    in_state(&mut app, RepoState::Normal);
    press(&mut app, KeyCode::Char('W'));
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_some());
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " Reword aaaabbb "));
    assert!(shown(&lines, "Because it was broken."));
    assert!(!shown(&lines, "needs a force push"));
    type_line(&mut app, " Really.");
    ctrl(&mut app, 's');
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_none());
    {
        let runs = backend.runs.lock().unwrap();
        assert_eq!(runs.len(), 2);
        let args = &runs[1].1;
        assert_eq!(args[..4], ["commit", "--amend", "--only", "--file"]);
        assert_eq!(
            std::fs::read_to_string(&args[4]).unwrap(),
            "Fix the thing\n\nBecause it was broken. Really."
        );
    }

    // The menu of an older row does the same; a pushed commit warns.
    in_state(&mut app, RepoState::Normal);
    menu_of(&mut app, "Older one");
    let offered = labels(&app);
    assert_eq!(
        offered[offered.len() - 6..],
        [
            "Revert",
            "Reword\u{2026}",
            "Drop\u{2026}",
            "Fixup into parent\u{2026}",
            "Reset to here\u{2026}",
            "Tags\u{2026}"
        ]
    );
    pick(&mut app, "Drop\u{2026}");
    crate::app::tests::settle(&mut app, |a| a.confirm.is_some());
    assert_eq!(
        app.confirm.clone().unwrap().ask.unwrap().1,
        "Drop eeee000 \"Older one\"? The commit is removed from the branch. \
         This commit is already on origin/main; dropping it needs a force push."
    );
    press(&mut app, KeyCode::Esc);
    assert!(app.confirm.is_none());
    menu_of(&mut app, "Older one");
    pick(&mut app, "Reword\u{2026}");
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_some());
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " Reword eeee000 "));
    assert!(shown(
        &lines,
        "This commit is already on origin/main; rewording it needs a force push."
    ));
    ctrl(&mut app, 's');
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_none());
    assert_eq!(backend.runs.lock().unwrap().len(), 4);
    assert!(ran(2).starts_with("commit --only --allow-empty --file "));
    assert_eq!(
        ran(3),
        "-c sequence.editor=true rebase -i --autosquash --autostash --rebase-merges eeee0000^"
    );

    // A merge is neither reworded nor dropped: no key, no entry.
    in_state(&mut app, RepoState::Normal);
    put_cursor(&mut app, "Merge side");
    press(&mut app, KeyCode::Char('W'));
    press(&mut app, KeyCode::Char('D'));
    assert!(!waits(&app));
    menu_of(&mut app, "Merge side");
    let offered = labels(&app);
    assert!(offered.contains(&"Reset to here\u{2026}".to_owned()));
    assert!(!offered.contains(&reword) && !offered.contains(&drop));
    press(&mut app, KeyCode::Esc);

    // The first commit of the repository is reworded, but not dropped.
    put_cursor(&mut app, "First");
    press(&mut app, KeyCode::Char('D'));
    assert!(!waits(&app));
    menu_of(&mut app, "First");
    let offered = labels(&app);
    assert!(offered.contains(&reword) && !offered.contains(&drop));
    press(&mut app, KeyCode::Esc);

    // Nor is a step of the Reflog, though its commit is one of the branch.
    press(&mut app, KeyCode::Char('6'));
    press(&mut app, KeyCode::Char('W'));
    press(&mut app, KeyCode::Char('D'));
    assert!(!waits(&app));
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert!(!labels(&app).contains(&reword) && !labels(&app).contains(&drop));
    press(&mut app, KeyCode::Esc);
    assert!(app.commit_dialog.is_none() && app.confirm.is_none());
    assert_eq!(backend.runs.lock().unwrap().len(), 4);
}

#[test]
fn a_in_the_files_tab_picks_the_commit_to_amend_into() {
    use crate::domain::details::{RepoTab, parse_log};
    use crate::domain::staging::FileState;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.commits = parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n\
             eeee0000\teeee000\tAda Lovelace\t1500000000\t2017-07-14 02:40\t\tOlder one\t99990000\n\
             99990000\t9999000\tAda Lovelace\t1400000000\t2014-05-13 16:53\t\tFirst\t\n",
        );
    }
    let snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    let on_main = |app: &mut App| {
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        app.cards[0].probe = Some(Ok(snap.clone()));
    };
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let heading = "Pick the commit to amend into: Enter picks, Esc cancels";
    on_main(&mut app);
    open_view(&mut app);
    press(&mut app, KeyCode::Char('1'));
    assert!(shown(&screen(&mut app, 200, 30), "a amend into"));

    // Nothing staged: it asks first; Enter stages everything and the
    // Commits tab waits for the commit.
    press(&mut app, KeyCode::Char('a'));
    let (_, question) = app.confirm.clone().expect("the question").ask.unwrap();
    assert_eq!(question, "Nothing staged. Stage all changes and amend?");
    press(&mut app, KeyCode::Enter);
    assert!(app.amend_picking());
    assert_eq!(app.repo_view.as_ref().unwrap().tab, RepoTab::Commits);
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), "add --all");
    let lines = screen(&mut app, 200, 30);
    assert!(shown(&lines, heading));
    assert!(shown(&lines, "Esc cancel"));

    // What git staged is read.
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.states.insert(
            "src/main.rs".into(),
            FileState {
                index: 'M',
                worktree: '.',
            },
        );
    }
    app.refresh_repo_view();
    crate::app::tests::settle(
        &mut app,
        |a| matches!(&a.repo_view.as_ref().unwrap().details, Some(Ok(d)) if !d.states.is_empty()),
    );
    on_main(&mut app);

    // Enter on a merge does nothing; Esc cancels and the view stays.
    put_cursor(&mut app, "Merge side");
    press(&mut app, KeyCode::Enter);
    assert!(app.amend_picking());
    press(&mut app, KeyCode::Esc);
    assert!(!app.amend_picking());
    assert!(app.repo_view.is_some());
    assert!(!shown(&screen(&mut app, 200, 30), heading));

    // Enter on the first commit of the repository amends it.
    press(&mut app, KeyCode::Char('1'));
    press(&mut app, KeyCode::Char('a'));
    assert!(app.confirm.is_none());
    assert!(app.amend_picking());
    put_cursor(&mut app, "First");
    press(&mut app, KeyCode::Enter);
    assert!(!app.amend_picking());
    settle_runs(&mut app, &backend, 3);
    assert_eq!(ran(1), "commit --message fixup! 99990000");
    assert_eq!(
        ran(2),
        "-c sequence.editor=true rebase -i --autosquash --autostash --rebase-merges --root"
    );

    // A click on a commit picks it too.
    on_main(&mut app);
    press(&mut app, KeyCode::Char('1'));
    press(&mut app, KeyCode::Char('a'));
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    let row = u16::try_from(row_of(&app, "Older one")).unwrap();
    click(&mut app, list.x + 1, list.y + row);
    assert!(!app.amend_picking());
    settle_runs(&mut app, &backend, 5);
    assert_eq!(ran(3), "commit --message fixup! eeee0000");
}

#[test]
fn x_in_the_commit_pane_removes_the_file_or_the_lines_picked_with_shift_arrows() {
    let (mut app, backend) = repo_app();
    // What the card reads again after a command.
    *backend.snapshot.lock().unwrap() =
        Some(snapshot(Counts::default(), Upstream::None, &["main"]));
    app.config.file_tree = false;
    open_commits(&mut app);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    let pane_row = |app: &App, text: &str| {
        super::repo::pane_rows(app.repo_view.as_ref().unwrap())
            .iter()
            .position(|row| row.line.to_string().contains(text))
            .unwrap()
    };
    let picked = |app: &App| {
        app.repo_view
            .as_ref()
            .unwrap()
            .picked_lines
            .as_ref()
            .map(|p| p.lines.len())
    };
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let shift = |app: &mut App, code: KeyCode| {
        on_event(app, Event::Key(KeyEvent::new(code, KeyModifiers::SHIFT)));
    };
    press(&mut app, KeyCode::Tab);
    let lines = screen(&mut app, 250, 34);
    assert!(shown(&lines, "x remove from commit"), "{lines:#?}");

    // src/main.rs has uncommitted changes: refused.
    app.gui.pane_cursor = pane_row(&app, "M src/main.rs");
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(
        app.toasts.last().map(|t| t.text.as_str()),
        Some("src/main.rs has uncommitted changes; commit or stash them first.")
    );
    assert!(backend.runs.lock().unwrap().is_empty());

    // docs/new.md has none: out of the newest commit, by an amend.
    app.gui.pane_cursor = pane_row(&app, "A docs/new.md");
    press(&mut app, KeyCode::Char('x'));
    settle_runs(&mut app, &backend, 4);
    assert!(
        ran(0).starts_with("-c log.showRoot=true --literal-pathspecs show "),
        "{}",
        ran(0)
    );
    assert!(ran(0).ends_with(" -- docs/new.md"), "{}", ran(0));
    assert!(
        ran(2).starts_with("--literal-pathspecs commit --amend"),
        "{}",
        ran(2)
    );

    // Lines: Shift and an arrow pick them, a plain arrow lets them go.
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.files.clear();
    }
    app.refresh_repo_view();
    crate::app::tests::settle(
        &mut app,
        |app| matches!(&app.repo_view.as_ref().unwrap().details, Some(Ok(d)) if d.files.is_empty()),
    );
    settle_diff(&mut app);
    app.gui.pane_cursor = pane_row(&app, "M src/main.rs");
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| v.unfolded.values().any(Option::is_some))
    });
    app.gui.pane_cursor = pane_row(&app, "-before");
    shift(&mut app, KeyCode::Down);
    assert_eq!(picked(&app), Some(2));
    assert_eq!(app.gui.pane_cursor, pane_row(&app, "+after in src/main.rs"));
    shift(&mut app, KeyCode::Up);
    assert_eq!(picked(&app), Some(1));
    // Esc lets picked lines go before it leaves the view.
    press(&mut app, KeyCode::Esc);
    assert_eq!(picked(&app), None);
    assert!(app.repo_view.is_some() && app.gui.pane_focus);
    shift(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    assert_eq!(picked(&app), None);
    // x on a line that is not picked takes that line alone.
    app.gui.pane_cursor = pane_row(&app, "-before");
    press(&mut app, KeyCode::Char('x'));
    settle_runs(&mut app, &backend, 7);
    assert!(
        ran(4).starts_with("apply --whitespace=nowarn --index -R "),
        "{}",
        ran(4)
    );
}

#[test]
fn shift_m_amends_the_commit_of_the_row_with_what_is_staged() {
    use super::state::Mode;
    use crate::domain::details::{parse_log, parse_reflog};
    use crate::domain::staging::FileState;
    use crate::domain::status::RepoState;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.commits = parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n\
             eeee0000\teeee000\tAda Lovelace\t1500000000\t2017-07-14 02:40\t\tOlder one\t99990000\n\
             99990000\t9999000\tAda Lovelace\t1400000000\t2014-05-13 16:53\t\tFirst\t\n",
        );
        details.reflog = parse_reflog("aaaabbbb\taaaabbb\tHEAD@{0}\tcommit: Fix the thing\n");
    }
    // What git says is on the upstream branch.
    *backend.pushed.lock().unwrap() = vec!["eeee0000".into(), "99990000".into()];
    // The card is read again after every command, and what was read before
    // may still be on its way: the state is set anew before each step.
    let in_state = |app: &mut App, state: RepoState| {
        let upstream = Upstream::Tracking {
            ahead: 2,
            behind: 0,
        };
        let mut snap = snapshot(Counts::default(), upstream, &["main"]);
        snap.status.tracking = Some("origin/main".into());
        snap.state = state;
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        app.cards[0].probe = Some(Ok(snap));
    };
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };
    let entry = "Amend with staged".to_owned();
    let waits = |app: &App| app.repo_view.as_ref().unwrap().rewrite_wanted.is_some();
    let told = |app: &App| app.toasts.iter().any(|t| t.text == "Nothing is staged");
    // The menu of the row with this text.
    let menu_of = |app: &mut App, text: &str| {
        screen(app, 120, 30);
        let list = app.gui.list_area;
        let row = u16::try_from(row_of(app, text)).unwrap();
        right_click(app, list.x + 1, list.y + row);
    };

    // With nothing staged a merge stays silent, and a commit that could be
    // amended says what is missing; the menu leaves the entry out.
    in_state(&mut app, RepoState::Normal);
    open_view(&mut app);
    press(&mut app, KeyCode::Char('3'));
    put_cursor(&mut app, "Merge side");
    press(&mut app, KeyCode::Char('M'));
    assert!(!told(&app));
    put_cursor(&mut app, "Fix the thing");
    press(&mut app, KeyCode::Char('M'));
    assert!(told(&app));
    assert!(!waits(&app));
    menu_of(&mut app, "Fix the thing");
    assert!(!labels(&app).contains(&entry));
    press(&mut app, KeyCode::Esc);
    app.toasts.clear();

    // Something is staged.
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.states.insert(
            "src/main.rs".into(),
            FileState {
                index: 'M',
                worktree: '.',
            },
        );
    }
    app.refresh_repo_view();
    crate::app::tests::settle(
        &mut app,
        |a| matches!(&a.repo_view.as_ref().unwrap().details, Some(Ok(d)) if !d.states.is_empty()),
    );

    // In a rebase nothing is amended: no key, no entry, and nothing said.
    in_state(&mut app, RepoState::Rebasing);
    put_cursor(&mut app, "Fix the thing");
    press(&mut app, KeyCode::Char('M'));
    assert!(!waits(&app) && !told(&app));
    menu_of(&mut app, "Fix the thing");
    assert!(!labels(&app).contains(&entry));
    press(&mut app, KeyCode::Esc);

    // M on the newest commit amends it at once: no question, no box.
    in_state(&mut app, RepoState::Normal);
    put_cursor(&mut app, "Fix the thing");
    press(&mut app, KeyCode::Char('M'));
    assert!(waits(&app), "git has not answered yet");
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), "commit --amend --no-edit");
    assert!(app.confirm.is_none() && app.commit_dialog.is_none());
    assert!(!told(&app));

    // The menu of an older row has it after the fixup and before the
    // reset; a pushed commit asks first, and Enter runs it.
    in_state(&mut app, RepoState::Normal);
    menu_of(&mut app, "Older one");
    let offered = labels(&app);
    assert_eq!(
        offered[offered.len() - 4..],
        [
            "Fixup into parent\u{2026}",
            "Amend with staged",
            "Reset to here\u{2026}",
            "Tags\u{2026}"
        ]
    );
    pick(&mut app, "Amend with staged");
    assert!(app.confirm.is_none(), "git has not answered yet");
    crate::app::tests::settle(&mut app, |a| a.confirm.is_some());
    let (heading, question) = app.confirm.clone().unwrap().ask.unwrap();
    assert_eq!(heading, "Amend with staged");
    assert_eq!(
        question,
        "Amend eeee000 with what is staged? \
         This commit is already on origin/main; amending it needs a force push."
    );
    assert_eq!(backend.runs.lock().unwrap().len(), 1, "nothing ran yet");
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 3);
    assert_eq!(ran(1), "commit --message fixup! eeee0000");
    assert_eq!(
        ran(2),
        "-c sequence.editor=true rebase -i --autosquash --autostash --rebase-merges eeee0000^"
    );

    // A merge is not amended: no key, no entry.
    in_state(&mut app, RepoState::Normal);
    put_cursor(&mut app, "Merge side");
    press(&mut app, KeyCode::Char('M'));
    assert!(!waits(&app) && !told(&app));
    menu_of(&mut app, "Merge side");
    let offered = labels(&app);
    assert!(offered.contains(&"Reset to here\u{2026}".to_owned()));
    assert!(!offered.contains(&entry));
    press(&mut app, KeyCode::Esc);

    // The first commit of the repository is; Esc at the question runs
    // nothing.
    put_cursor(&mut app, "First");
    press(&mut app, KeyCode::Char('M'));
    crate::app::tests::settle(&mut app, |a| a.confirm.is_some());
    assert_eq!(
        app.confirm.clone().unwrap().ask.unwrap().1,
        "Amend 9999000 with what is staged? \
         This commit is already on origin/main; amending it needs a force push."
    );
    press(&mut app, KeyCode::Esc);
    assert!(app.confirm.is_none());

    // Nor is a step of the Reflog, though its commit is one of the branch.
    press(&mut app, KeyCode::Char('6'));
    press(&mut app, KeyCode::Char('M'));
    assert!(!waits(&app) && !told(&app));
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert!(!labels(&app).contains(&entry));
    press(&mut app, KeyCode::Esc);
    assert!(app.commit_dialog.is_none() && app.confirm.is_none());
    assert_eq!(backend.runs.lock().unwrap().len(), 3);
}

#[test]
fn shift_f_melds_the_commit_of_the_row_into_its_parent_with_the_picked_message() {
    use super::state::Mode;
    use crate::domain::details::{parse_log, parse_reflog};
    use crate::domain::status::RepoState;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.commits = parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix a typo\tbbbb1111\n\
             bbbb1111\tbbbb111\tAda Lovelace\t1650000000\t2022-04-15 05:20\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n\
             eeee0000\teeee000\tAda Lovelace\t1500000000\t2017-07-14 02:40\t\tOlder one\t99990000\n\
             99990000\t9999000\tAda Lovelace\t1400000000\t2014-05-13 16:53\t\tFirst\t\n",
        );
        details.reflog = parse_reflog("aaaabbbb\taaaabbb\tHEAD@{0}\tcommit: Fix a typo\n");
    }
    // What git says is on the upstream branch.
    *backend.pushed.lock().unwrap() = vec!["99990000".into()];
    // The card is read again after every command, and what was read before
    // may still be on its way: the state is set anew before each step.
    let in_state = |app: &mut App, state: RepoState| {
        let upstream = Upstream::Tracking {
            ahead: 4,
            behind: 0,
        };
        let mut snap = snapshot(Counts::default(), upstream, &["main"]);
        snap.status.tracking = Some("origin/main".into());
        snap.state = state;
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        app.cards[0].probe = Some(Ok(snap));
    };
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.clone();
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };
    let fixup = "Fixup into parent\u{2026}".to_owned();
    let waits = |app: &App| app.repo_view.as_ref().unwrap().meld_wanted.is_some();
    let asked = |app: &mut App| crate::app::tests::settle(app, |a| a.meld.is_some());
    // The menu of the row with this text.
    let menu_of = |app: &mut App, text: &str| {
        screen(app, 120, 30);
        let list = app.gui.list_area;
        let row = u16::try_from(row_of(app, text)).unwrap();
        right_click(app, list.x + 1, list.y + row);
    };
    // The line of the screen that shows this text.
    let line_of = |lines: &[String], text: &str| {
        let at = lines.iter().position(|line| line.contains(text));
        u16::try_from(at.unwrap_or_else(|| panic!("no line with {text}"))).unwrap()
    };
    let warning = "This commit is already on origin/main; melding it needs a force push.";

    // In a rebase nothing is melded: no key, no entry.
    in_state(&mut app, RepoState::Rebasing);
    open_view(&mut app);
    press(&mut app, KeyCode::Char('3'));
    press(&mut app, KeyCode::Char('F'));
    assert!(!waits(&app));
    menu_of(&mut app, "Fix a typo");
    assert!(!labels(&app).contains(&fixup));
    press(&mut app, KeyCode::Esc);

    // F asks which message is kept, once git answered; the parent's is
    // first, so Enter makes a plain fixup.
    in_state(&mut app, RepoState::Normal);
    put_cursor(&mut app, "Fix a typo");
    press(&mut app, KeyCode::Char('F'));
    assert!(app.meld.is_none(), "git has not answered yet");
    asked(&mut app);
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " Meld aaaabbb into bbbb111 "));
    assert!(shown(&lines, "Keep \"Fix the thing\""));
    assert!(shown(&lines, "Keep \"Fix a typo\""));
    assert!(shown(&lines, "Both, edit\u{2026}"));
    assert!(!shown(&lines, "needs a force push"));
    assert!(backend.runs.lock().unwrap().is_empty());
    press(&mut app, KeyCode::Enter);
    assert!(app.meld.is_none() && app.commit_dialog.is_none());
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0)[..2], ["meld", "aaaabbbb"]);
    assert_eq!(
        std::fs::read_to_string(&ran(0)[2]).unwrap(),
        "Subject of bbbb1111\n\nBody of bbbb1111.\n"
    );

    // The keys move between the three entries and stop at the ends; the
    // second keeps the commit's own message.
    in_state(&mut app, RepoState::Normal);
    put_cursor(&mut app, "Fix a typo");
    press(&mut app, KeyCode::Char('F'));
    asked(&mut app);
    press(&mut app, KeyCode::Up);
    assert_eq!(app.meld.as_ref().unwrap().selected, 0);
    for _ in 0..5 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(app.meld.as_ref().unwrap().selected, 2);
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(app.meld.as_ref().unwrap().selected, 1);
    // Other keys are not the view's while the question is open.
    press(&mut app, KeyCode::Char('D'));
    assert!(app.meld.is_some() && app.confirm.is_none());
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 2);
    assert_eq!(ran(1)[..2], ["meld", "aaaabbbb"]);
    assert_eq!(
        std::fs::read_to_string(&ran(1)[2]).unwrap(),
        "Subject of aaaabbbb\n\nBody of aaaabbbb.\n"
    );

    // Esc melds nothing.
    in_state(&mut app, RepoState::Normal);
    put_cursor(&mut app, "Fix a typo");
    press(&mut app, KeyCode::Char('F'));
    asked(&mut app);
    press(&mut app, KeyCode::Esc);
    assert!(app.meld.is_none());
    assert_eq!(app.gui.mode, Mode::Board);
    assert!(app.repo_view.is_some());

    // The menu of a row does the same, after Drop; a parent that is on
    // the upstream branch warns, and the warning takes no click.
    menu_of(&mut app, "Older one");
    let offered = labels(&app);
    assert_eq!(
        offered[offered.len() - 4..],
        [
            "Drop\u{2026}",
            fixup.as_str(),
            "Reset to here\u{2026}",
            "Tags\u{2026}"
        ]
    );
    pick(&mut app, &fixup);
    asked(&mut app);
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " Meld eeee000 into 9999000 "));
    assert!(shown(&lines, warning));
    assert_eq!(app.meld.as_ref().unwrap().selected, 0);
    click(&mut app, 60, line_of(&lines, warning));
    assert!(app.meld.is_some());
    // A click on the third entry opens the commit box with both messages.
    click(&mut app, 60, line_of(&lines, "Both, edit\u{2026}"));
    assert!(app.meld.is_none());
    let dialog = app.commit_dialog.clone().unwrap();
    assert_eq!(
        dialog.text,
        "Subject of 99990000\n\nBody of 99990000.\n\n\
         Subject of eeee0000\n\nBody of eeee0000."
    );
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, " Meld eeee000 into 9999000 "));
    assert!(shown(&lines, warning));
    assert_eq!(backend.runs.lock().unwrap().len(), 2, "nothing ran yet");
    type_line(&mut app, " Really.");
    ctrl(&mut app, 's');
    crate::app::tests::settle(&mut app, |a| a.commit_dialog.is_none());
    assert_eq!(backend.runs.lock().unwrap().len(), 3);
    assert_eq!(ran(2)[..2], ["meld", "eeee0000"]);
    assert_eq!(
        std::fs::read_to_string(&ran(2)[2]).unwrap(),
        "Subject of 99990000\n\nBody of 99990000.\n\n\
         Subject of eeee0000\n\nBody of eeee0000. Really.\n"
    );

    // A click beside the question closes it.
    in_state(&mut app, RepoState::Normal);
    put_cursor(&mut app, "Older one");
    press(&mut app, KeyCode::Char('F'));
    asked(&mut app);
    screen(&mut app, 120, 30);
    click(&mut app, 0, 0);
    assert!(app.meld.is_none());
    assert!(app.repo_view.is_some());

    // A merge is not melded, nothing is melded into one, and the first
    // commit of the repository has no parent: no key, no entry.
    for text in ["Merge side", "Fix the thing", "First"] {
        put_cursor(&mut app, text);
        press(&mut app, KeyCode::Char('F'));
        assert!(!waits(&app), "{text}");
        menu_of(&mut app, text);
        let offered = labels(&app);
        assert!(offered.contains(&"Reset to here\u{2026}".to_owned()));
        assert!(!offered.contains(&fixup), "{text}");
        press(&mut app, KeyCode::Esc);
    }

    // Nor is a step of the Reflog, though its commit is one of the branch.
    press(&mut app, KeyCode::Char('6'));
    press(&mut app, KeyCode::Char('F'));
    assert!(!waits(&app));
    screen(&mut app, 120, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert!(!labels(&app).contains(&fixup));
    press(&mut app, KeyCode::Esc);
    assert!(app.meld.is_none() && app.commit_dialog.is_none());
    assert_eq!(backend.runs.lock().unwrap().len(), 3);
}

#[test]
fn clicks_in_the_commit_pane_copy_values_go_to_parents_and_unfold_files() {
    use super::actions::Action;
    use crate::domain::details::DiffTarget;
    let (mut app, _) = repo_app();
    // The files of a commit by their whole paths.
    app.config.file_tree = false;
    open_commits(&mut app);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    let lines = screen(&mut app, 120, 34);
    // Each value that copies takes a click just where it is drawn.
    for (value, drawn) in [
        ("aaaabbbb", "aaaabbbb"),
        ("main", "[main]"),
        ("v9", "[v9]"),
        ("Ada Lovelace", "Ada Lovelace"),
        ("ada@example.org", "ada@example.org"),
        ("2026-11-12 20:03", "2026-11-12 20:03"),
    ] {
        let area = spot_of(&app, MouseButton::Left, &Action::Copy(value.to_owned()));
        assert_eq!(drawn_in(&lines, area), drawn);
        click(&mut app, area.x + area.width - 1, area.y);
        assert_eq!(app.gui.copies.last().map(String::as_str), Some(value));
    }
    assert_eq!(app.gui.copies.len(), 6);
    assert!(!app.gui.pane_focus);
    // A file unfolds what the commit did to it, and folds again; the pane
    // has the keys then.
    let file = pane_spot(&mut app, "M src/main.rs");
    click(&mut app, file.x + 4, file.y);
    assert!(app.gui.pane_focus);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| v.unfolded.values().any(Option::is_some))
    });
    let lines = screen(&mut app, 120, 34);
    assert!(shown(&lines, "+after in src/main.rs"), "{lines:#?}");
    // With the keys in the pane the wheel over it moves its cursor.
    let pane = app.gui.pane_area;
    let cursor = app.gui.pane_cursor;
    wheel(&mut app, false, pane.x + 1, pane.y);
    assert_eq!(app.gui.pane_cursor, cursor - 3);
    wheel(&mut app, true, pane.x + 1, pane.y);
    assert_eq!(app.gui.pane_cursor, cursor);
    let file = pane_spot(&mut app, "M src/main.rs");
    click(&mut app, file.x + 4, file.y);
    assert!(app.repo_view.as_ref().unwrap().unfolded.is_empty());
    // Under a menu the pane takes no click.
    press(&mut app, KeyCode::Char('c'));
    screen(&mut app, 120, 34);
    assert!(app.gui.spots.is_empty());
    assert!(app.gui.targets.is_empty());
    press(&mut app, KeyCode::Esc);
    // A click in the list gives the keys back to it.
    screen(&mut app, 120, 34);
    let list = app.gui.list_area;
    click(&mut app, list.x + 1, list.y);
    assert!(!app.gui.pane_focus);
    settle_diff(&mut app);
    // What names `p` goes to the one parent, as a click on the parent
    // does; the list does not hold it, so it is marked in the Graph tab.
    let lines = screen(&mut app, 120, 34);
    let hint = spot_of(&app, MouseButton::Left, &Action::Key(KeyCode::Char('p')));
    assert_eq!(drawn_in(&lines, hint), "(p goes there)");
    let parent = spot_of(
        &app,
        MouseButton::Left,
        &Action::GoToCommit("bbbbcccc".to_owned()),
    );
    assert_eq!(drawn_in(&lines, parent), "bbbbcccc");
    click(&mut app, hint.x, hint.y);
    assert!(!matches!(&app.gui.mode, super::state::Mode::Menu(_)));
    let view = app.repo_view.as_ref().unwrap();
    assert_eq!(view.tab, crate::domain::details::RepoTab::Graph);
    assert_eq!(
        view.selected,
        Some(DiffTarget::Commit("bbbbcccc".to_owned()))
    );
}

#[test]
fn going_to_a_parent_moves_the_mark_of_the_list_and_a_merge_lists_its_parents() {
    use super::state::Mode;
    use crate::domain::details::{DiffTarget, RepoTab, parse_log};
    let (mut app, backend) = repo_app();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.commits = parse_log(
            "eeeeffff\teeeefff\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tMerge\tbbbbcccc aaaabbbb\n\
             aaaabbbb\taaaabbb\tAda Lovelace\t1690000000\t2023-07-22 04:26\t\tFix\tbbbbcccc\n\
             bbbbcccc\tbbbbccc\tAda Lovelace\t1680000000\t2023-03-28 10:40\t\tBase\t\n",
        );
    }
    let selected = |app: &App| app.repo_view.as_ref().unwrap().selected.clone();
    let commit = |hash: &str| Some(DiffTarget::Commit(hash.to_owned()));
    open_commits(&mut app);
    screen(&mut app, 120, 34);
    // A merge: p lists its parents; picking one moves the list's cursor.
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    press(&mut app, KeyCode::Char('p'));
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("a merge lists its parents");
    };
    assert_eq!(menu.title, "go to parent");
    assert_eq!(menu.items.len(), 2);
    pick(&mut app, "aaaabbbb");
    assert_eq!(selected(&app), commit("aaaabbbb"));
    screen(&mut app, 120, 34);
    assert_eq!(app.gui.view_cursor.get(&RepoTab::Commits), Some(&1));
    // One parent: p goes there at once.
    settle_diff(&mut app);
    press(&mut app, KeyCode::Char('p'));
    assert!(!matches!(app.gui.mode, Mode::Menu(_)));
    assert_eq!(selected(&app), commit("bbbbcccc"));
    screen(&mut app, 120, 34);
    assert_eq!(app.gui.view_cursor.get(&RepoTab::Commits), Some(&2));
    assert_eq!(app.repo_view.as_ref().unwrap().tab, RepoTab::Commits);

    // In Branches the middle column's cursor goes there, and the column
    // takes the keys; the tab stays.
    press(&mut app, KeyCode::Char('2'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    app.go_to_parent("main");
    app.gui.branch_column = 0;
    app.gui.pane_focus = true;
    screen(&mut app, 140, 30);
    assert_eq!(app.repo_view.as_ref().unwrap().tab, RepoTab::Branches);
    assert_eq!(selected(&app), commit("main"));
    assert_eq!(app.gui.branch_column, 1);
    assert!(!app.gui.pane_focus);
    assert!(app.repo_view.as_ref().unwrap().reveal.is_none());
}

/// The Settings row the cursor is on.
fn settings_at(app: &App) -> super::settings::Row {
    let rows = super::settings::rows(app);
    rows[super::settings::cursor(app, &rows)].clone()
}

/// Draw the Settings, and click this column of the first row that is `row`.
fn click_settings_row(app: &mut App, row: &super::settings::Row, column: u16) {
    screen(app, 100, 40);
    let rows = super::settings::rows(app);
    let at = rows.iter().position(|r| r == row).unwrap();
    click(app, 1 + column, 1 + u16::try_from(at).unwrap());
}

#[test]
fn a_click_selects_a_settings_row_and_does_what_the_selected_row_offers() {
    use super::settings::Row;
    let mut app = board_app();
    press(&mut app, KeyCode::Char('S'));
    let before = app.config.concurrency;
    let right = 33 + u16::try_from(before.to_string().len()).unwrap();
    click_settings_row(&mut app, &Row::Concurrency, right);
    assert_eq!(settings_at(&app), Row::Concurrency);
    assert_eq!(app.config.concurrency, before, "the first click selects");
    click_settings_row(&mut app, &Row::Concurrency, 2);
    assert_eq!(app.config.concurrency, before, "the name is no key");
    click_settings_row(&mut app, &Row::Concurrency, right);
    assert_eq!(app.config.concurrency, before + 1);
    click_settings_row(&mut app, &Row::Concurrency, 30);
    assert_eq!(app.config.concurrency, before);
    let single = app.config.auto_insert_single_match;
    click_settings_row(&mut app, &Row::SingleMatch, 1);
    assert_eq!(settings_at(&app), Row::SingleMatch);
    assert_eq!(app.config.auto_insert_single_match, single);
    click_settings_row(&mut app, &Row::SingleMatch, 70);
    assert_eq!(app.config.auto_insert_single_match, single, "beside it");
    click_settings_row(&mut app, &Row::SingleMatch, 1);
    assert_ne!(app.config.auto_insert_single_match, single);
    let count = app.config.buttons.len();
    click_settings_row(&mut app, &Row::AddButton, 4);
    assert_eq!(settings_at(&app), Row::AddButton);
    click_settings_row(&mut app, &Row::AddButton, 4);
    assert_eq!(app.config.buttons.len(), count + 1);
    // The cursor is on the new button now; its keys are in the hint line.
    assert_eq!(settings_at(&app), Row::Button(count));
    click_label(&mut app, "\u{2190}");
    assert_eq!(app.config.buttons[count - 1].label, "new", "moved up");
    click_label(&mut app, "d: remove");
    assert_eq!(app.config.buttons.len(), count);
    assert!(app.config.buttons.iter().all(|b| b.label != "new"));
    click_label(&mut app, "Esc: close");
    assert!(!app.settings_open);
}

#[test]
fn the_wheel_moves_the_settings_cursor_and_not_the_board() {
    use super::settings::Row;
    let mut app = board_app();
    press(&mut app, KeyCode::Char('S'));
    screen(&mut app, 100, 40);
    let selected = app.gui.selected.clone();
    assert_eq!(settings_at(&app), Row::FetchInterval);
    wheel(&mut app, true, 5, 5);
    assert_eq!(settings_at(&app), Row::FetchPause);
    wheel(&mut app, false, 5, 5);
    assert_eq!(settings_at(&app), Row::FetchInterval);
    assert_eq!(app.gui.selected, selected);
    assert!(app.settings_open);
}

#[test]
fn about_takes_clicks_where_it_has_keys() {
    use super::settings::Row;
    use crate::app::SettingsPage;
    let mut app = board_app();
    press(&mut app, KeyCode::Char('S'));
    click_settings_row(&mut app, &Row::About, 2);
    assert_eq!(app.settings_page, SettingsPage::Settings, "selected only");
    click_settings_row(&mut app, &Row::About, 2);
    assert_eq!(app.settings_page, SettingsPage::About);
    let link = settings_at(&app);
    let Row::Link(_, target) = link.clone() else {
        panic!("the cursor starts on the first link");
    };
    // The heading above the links is no key.
    screen(&mut app, 100, 40);
    click(&mut app, 3, 1);
    assert_eq!(settings_at(&app), link);
    assert!(app.gui.copies.is_empty());
    click_settings_row(&mut app, &link, 2);
    assert_eq!(app.gui.copies, vec![target]);
    click_settings_row(&mut app, &Row::Licenses, 2);
    click_settings_row(&mut app, &Row::Licenses, 2);
    assert_eq!(app.settings_page, SettingsPage::Licenses);
    click_settings_row(&mut app, &Row::Back, 1);
    assert_eq!(app.settings_page, SettingsPage::About);
    // The copy's toast stands where the keys are named.
    app.toasts.clear();
    click_label(&mut app, "Esc: back");
    assert_eq!(app.settings_page, SettingsPage::Settings);
    assert!(app.settings_open);
}

#[test]
fn a_prompt_over_the_settings_takes_the_mouse() {
    use super::settings::Row;
    use super::state::Mode;
    let mut app = board_app();
    press(&mut app, KeyCode::Char('S'));
    settings_to(&mut app, Row::Editor);
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.gui.mode, Mode::Prompt(_)));
    // A row of the page under the prompt.
    screen(&mut app, 100, 30);
    click(&mut app, 3, 2);
    wheel(&mut app, true, 3, 2);
    assert!(matches!(app.gui.mode, Mode::Prompt(_)));
    assert_eq!(settings_at(&app), Row::Editor);
    click_label(&mut app, "Esc: cancel");
    assert_eq!(app.gui.mode, Mode::Board);
    assert!(app.settings_open);
    assert_eq!(settings_at(&app), Row::Editor);
}

#[test]
fn m_lists_the_card_buttons_of_the_repository_view_and_a_digit_runs_one() {
    use super::state::Mode;
    use crate::domain::config::ButtonDef;
    use crate::domain::details::RepoTab;
    let (mut app, backend) = repo_app();
    // The card is read again after every command.
    let snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    app.cards[0].probe = Some(Ok(snap));
    app.config.buttons = (1..=10)
        .map(|n| ButtonDef::new(&format!("b{n}"), &format!("log -{n}")))
        .collect();
    open_view(&mut app);
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };

    // In the view itself the digits stay the tabs.
    press(&mut app, KeyCode::Char('3'));
    assert_eq!(app.repo_view.as_ref().unwrap().tab, RepoTab::Commits);
    assert!(backend.runs.lock().unwrap().is_empty());

    // The head line names the key, and takes the click.
    click_label(&mut app, "m buttons");
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " run in alpha "), "{lines:#?}");
    let listed = labels(&app);
    assert_eq!(listed.len(), 10);
    assert_eq!(listed[0], "1 b1");
    assert_eq!(listed[8], "9 b9");
    assert_eq!(listed[9], "b10", "no digit past the ninth");

    // A digit runs that button in this repository; the view reads again.
    let read = *backend.details_read.lock().unwrap();
    press(&mut app, KeyCode::Char('3'));
    assert_eq!(app.gui.mode, Mode::Board);
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), "log -3");
    assert_eq!(
        backend.runs.lock().unwrap()[0].0,
        PathBuf::from("/repos/alpha")
    );
    assert!(!app.log.is_empty(), "the run is in the output panel");
    crate::app::tests::settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
    assert!(app.repo_view.is_some());

    // Enter runs the selected one, the last has no digit.
    press(&mut app, KeyCode::Char('m'));
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 2);
    assert_eq!(ran(1), "log -1");
    press(&mut app, KeyCode::Char('m'));
    pick(&mut app, "b10");
    settle_runs(&mut app, &backend, 3);
    assert_eq!(ran(2), "log -10");

    // A repository that could not be read runs nothing.
    crate::app::tests::settle(&mut app, |app| !app.is_busy(&PathBuf::from("/repos/alpha")));
    app.handle_events();
    app.cards[0].probe = None;
    press(&mut app, KeyCode::Char('m'));
    assert_eq!(labels(&app), ["the repository is not read yet"]);
    press(&mut app, KeyCode::Char('1'));
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.gui.mode, Mode::Menu(_)));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.gui.mode, Mode::Board);
    assert_eq!(backend.runs.lock().unwrap().len(), 3);
    // No card buttons: the menu says so.
    app.cards[0].probe = Some(Ok(snapshot(Counts::default(), Upstream::None, &["main"])));
    app.config.buttons.clear();
    press(&mut app, KeyCode::Char('m'));
    assert_eq!(labels(&app), ["no card buttons: add them in the settings"]);
}

#[test]
fn f_u_and_shift_u_fetch_pull_and_push_in_the_repository_view() {
    use crate::domain::remote::Remote;
    use crate::domain::repo::Snapshot;
    use crate::domain::status::RepoState;
    let (mut app, backend) = repo_app();
    // The card is read again after every command: git and the card say
    // the same.
    let state = |app: &mut App, snap: Snapshot| {
        crate::app::tests::settle(app, |app| !app.is_busy(&PathBuf::from("/repos/alpha")));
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
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let count = || backend.runs.lock().unwrap().len();
    let said = |app: &App, text: &str| app.toasts.iter().any(|t| t.text == text);
    // The row of the open question's entry `index`.
    let entry = |app: &mut App, index: usize| -> u16 {
        screen(app, 100, 30);
        let rows = &app.gui.menu_rows;
        rows.iter().find(|(_, i)| *i == index).unwrap().0
    };

    // Behind: the head line names the three between refresh and the card
    // buttons, and each takes the click.
    state(&mut app, tracking(0, 2));
    open_view(&mut app);
    // In the Branches tab `f` fast-forwards instead.
    assert!(screen(&mut app, 100, 30)[0].contains("f fast-forward"));
    press(&mut app, KeyCode::Char('3'));
    let lines = screen(&mut app, 100, 30);
    let head = &lines[0];
    let at = |label: &str| {
        head.find(label)
            .unwrap_or_else(|| panic!("no {label}: {head}"))
    };
    assert!(at("r refresh") < at("f fetch"));
    assert!(at("f fetch") < at("u pull"));
    assert!(at("u pull") < at("U push"));
    assert!(at("U push") < at("m buttons"));
    let read = *backend.details_read.lock().unwrap();
    click_label(&mut app, "f fetch");
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), "fetch --all --prune");
    assert_eq!(app.log.len(), 1, "the run is in the output panel");
    crate::app::tests::settle(&mut app, |_| *backend.details_read.lock().unwrap() > read);
    click_label(&mut app, "u pull");
    settle_runs(&mut app, &backend, 2);
    assert_eq!(ran(1), "pull --ff-only");
    click_label(&mut app, "U push");
    assert!(said(&app, "Nothing to push; the branch is behind"));
    assert_eq!(count(), 2);

    // Ahead: U pushes.
    state(&mut app, tracking(1, 0));
    press(&mut app, KeyCode::Char('U'));
    settle_runs(&mut app, &backend, 3);
    assert_eq!(ran(2), "push");

    // Both moved: u asks how. The menu has Cancel, and Esc closes it.
    state(&mut app, tracking(2, 3));
    press(&mut app, KeyCode::Char('u'));
    assert!(app.run_ask.is_some());
    let lines = screen(&mut app, 100, 30);
    for label in ["Rebase onto upstream", "Merge upstream", "Cancel"] {
        assert!(shown(&lines, label), "{label}: {lines:#?}");
    }
    press(&mut app, KeyCode::Esc);
    assert!(app.run_ask.is_none());
    assert!(app.repo_view.is_some(), "the view stays open");
    press(&mut app, KeyCode::Char('u'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    assert_eq!(app.run_ask.as_ref().unwrap().selected, 2, "Cancel");
    press(&mut app, KeyCode::Enter);
    assert!(app.run_ask.is_none());
    assert_eq!(count(), 3);
    // Other keys are the question's while it is open.
    press(&mut app, KeyCode::Char('u'));
    press(&mut app, KeyCode::Char('f'));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 4);
    assert_eq!(ran(3), "pull --no-rebase --no-edit --autostash");
    assert!(app.run_ask.is_none());
    // A click picks an entry; one beside the menu closes it.
    state(&mut app, tracking(2, 3));
    press(&mut app, KeyCode::Char('u'));
    let row = entry(&mut app, 0);
    click(&mut app, 50, row);
    settle_runs(&mut app, &backend, 5);
    assert_eq!(ran(4), "pull --rebase=merges --autostash");
    state(&mut app, tracking(2, 3));
    press(&mut app, KeyCode::Char('u'));
    screen(&mut app, 100, 30);
    click(&mut app, 0, 29);
    assert!(app.run_ask.is_none());
    assert_eq!(count(), 5);

    // Parted: the head line says force push, and it asks first.
    click_label(&mut app, "U force push");
    let pending = app.confirm.clone().expect("asks");
    assert_eq!(
        pending.ask.unwrap().1,
        "Force push main to origin/main? 3 commits on origin/main are replaced."
    );
    press(&mut app, KeyCode::Esc);
    assert!(app.confirm.is_none());
    assert_eq!(count(), 5);
    press(&mut app, KeyCode::Char('U'));
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 6);
    assert_eq!(ran(5), "push --force-with-lease --force-if-includes");

    // No upstream, two remotes and no origin: U asks which one.
    let mut new = snapshot(Counts::default(), Upstream::None, &["main"]);
    new.remotes = ["fork", "mirror"]
        .map(|name| Remote {
            name: name.to_owned(),
            url: String::new(),
        })
        .to_vec();
    state(&mut app, new);
    press(&mut app, KeyCode::Char('U'));
    let lines = screen(&mut app, 100, 30);
    for label in [" Publish main to ", "fork", "mirror", "Cancel"] {
        assert!(shown(&lines, label), "{label}: {lines:#?}");
    }
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 7);
    assert_eq!(ran(6), "push -u mirror HEAD");

    // A stopped operation: fetch only.
    let mut stopped = tracking(1, 1);
    stopped.state = RepoState::Rebasing;
    state(&mut app, stopped);
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, "f fetch"), "{lines:#?}");
    assert!(!shown(&lines, "u pull"));
    assert!(!shown(&lines, "U push") && !shown(&lines, "U force push"));
    press(&mut app, KeyCode::Char('u'));
    press(&mut app, KeyCode::Char('U'));
    assert!(said(&app, "Not while an operation is stopped"));
    assert!(app.confirm.is_none() && app.run_ask.is_none());
    assert_eq!(count(), 7);
    press(&mut app, KeyCode::Char('f'));
    settle_runs(&mut app, &backend, 8);
    assert_eq!(ran(7), "fetch --all --prune");
}

#[test]
fn a_click_on_no_upstream_publishes_the_branch_of_that_row() {
    use super::actions::Action;
    use super::state::Mode;
    use crate::domain::remote::Remote;
    use crate::domain::repo::Snapshot;
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    let new = |remotes: &[&str]| {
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
    // alpha can be published; beta has no remote, gamma has an upstream.
    for name in ["alpha", "beta", "gamma"] {
        app.cards
            .push(card(name, Counts::default(), Upstream::None));
    }
    let mut tracking = snapshot(
        Counts::default(),
        Upstream::Tracking {
            ahead: 1,
            behind: 0,
        },
        &["main"],
    );
    tracking.remotes = new(&["origin"]).remotes;
    app.cards[2].probe = Some(Ok(tracking));
    let alpha = PathBuf::from("/repos/alpha");
    let beta = PathBuf::from("/repos/beta");
    // The card is read again after every command: git and the card say
    // the same.
    let state = |app: &mut App, snap: Snapshot| {
        crate::app::tests::settle(app, |app| !app.is_busy(&PathBuf::from("/repos/alpha")));
        app.handle_events();
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        app.cards[0].probe = Some(Ok(snap));
    };
    let ran = |at: usize| {
        let (repo, args) = backend.runs.lock().unwrap()[at].clone();
        (repo, args.join(" "))
    };
    let count = || backend.runs.lock().unwrap().len();
    // What publishes alpha on a click: its cell in the table, and the
    // text in the detail strip while alpha is the selected row.
    let cells = |app: &mut App| -> Vec<ratatui::layout::Rect> {
        let lines = screen(app, 100, 30);
        let publish = Action::Publish(PathBuf::from("/repos/alpha"));
        let cells: Vec<_> = app
            .gui
            .spots
            .iter()
            .filter(|spot| spot.button == MouseButton::Left && spot.action == publish)
            .map(|spot| spot.area)
            .collect();
        for cell in &cells {
            assert_eq!(drawn_in(&lines, *cell), "no upstream");
        }
        cells
    };
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };

    state(&mut app, new(&["fork", "origin"]));
    app.marked.insert(PathBuf::from("/repos/gamma"));
    let found = cells(&mut app);
    assert_eq!(found.len(), 2, "the row and the detail strip");
    let publishing = app
        .gui
        .spots
        .iter()
        .filter(|spot| matches!(spot.action, Action::Publish(_)))
        .count();
    assert_eq!(publishing, 2, "beta and gamma cannot be published");
    let (alpha_y, _) = app.gui.rows_at[0].clone();
    let (beta_y, _) = app.gui.rows_at[1].clone();
    let cell = *found.iter().find(|cell| cell.y == alpha_y).unwrap();

    // The same cell of a row without remote marks the row, as any click.
    click(&mut app, cell.x, beta_y);
    assert!(app.marked.contains(&beta));
    assert_eq!(count(), 0);
    // Beside the text the click on alpha's row marks it, too.
    click(&mut app, cell.x + cell.width, alpha_y);
    assert!(app.marked.contains(&alpha));
    app.marked.remove(&alpha);
    app.gui.last_click = None;
    assert_eq!(count(), 0);

    // On the text it publishes that one repository, whatever is marked,
    // and marks nothing. The run is in the output panel.
    screen(&mut app, 100, 30);
    click(&mut app, cell.x + cell.width - 1, alpha_y);
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), (alpha.clone(), "push -u origin HEAD".to_owned()));
    assert!(!app.marked.contains(&alpha));
    assert!(app.confirm.is_none(), "no question first");
    assert_eq!(app.log.len(), 1);

    // The text in the detail strip does the same.
    state(&mut app, new(&["fork", "origin"]));
    app.gui.selected = Some(alpha.clone());
    let found = cells(&mut app);
    let strip = *found.iter().find(|cell| cell.y != alpha_y).unwrap();
    click(&mut app, strip.x, strip.y);
    settle_runs(&mut app, &backend, 2);
    assert_eq!(ran(1), (alpha.clone(), "push -u origin HEAD".to_owned()));

    // The key path: Publish in the row's menu, only where it can be done.
    state(&mut app, new(&["upstream"]));
    press(&mut app, KeyCode::Char('x'));
    assert!(labels(&app).contains(&"Publish".to_owned()));
    pick(&mut app, "Publish");
    assert_eq!(app.gui.mode, Mode::Board);
    settle_runs(&mut app, &backend, 3);
    assert_eq!(ran(2), (alpha.clone(), "push -u upstream HEAD".to_owned()));
    app.gui.selected = Some(beta.clone());
    press(&mut app, KeyCode::Char('x'));
    assert!(!labels(&app).contains(&"Publish".to_owned()));
    press(&mut app, KeyCode::Esc);
    app.gui.selected = Some(PathBuf::from("/repos/gamma"));
    press(&mut app, KeyCode::Char('x'));
    assert!(!labels(&app).contains(&"Publish".to_owned()));
    press(&mut app, KeyCode::Esc);

    // Several remotes and no origin: the menu of the remotes asks, over
    // the board.
    state(&mut app, new(&["fork", "mirror"]));
    app.gui.selected = Some(alpha.clone());
    let found = cells(&mut app);
    let cell = *found.iter().find(|cell| cell.y == alpha_y).unwrap();
    click(&mut app, cell.x, cell.y);
    assert!(app.run_ask.is_some());
    assert!(app.repo_view.is_none());
    let lines = screen(&mut app, 100, 30);
    for label in [" Publish main to ", "fork", "mirror", "Cancel"] {
        assert!(shown(&lines, label), "{label}: {lines:#?}");
    }
    press(&mut app, KeyCode::Esc);
    assert!(app.run_ask.is_none());
    assert_eq!(count(), 3);
    screen(&mut app, 100, 30);
    click(&mut app, cell.x, cell.y);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    settle_runs(&mut app, &backend, 4);
    assert_eq!(ran(3), (alpha.clone(), "push -u mirror HEAD".to_owned()));
    assert!(app.run_ask.is_none());

    // No branch checked out: the text takes no click, the menu has no
    // entry.
    let mut detached = new(&["origin"]);
    detached.status.head = crate::domain::status::Head::Detached("abc1234".into());
    state(&mut app, detached);
    assert!(cells(&mut app).is_empty());
    press(&mut app, KeyCode::Char('x'));
    assert!(!labels(&app).contains(&"Publish".to_owned()));
}

#[test]
fn a_click_on_upstream_gone_takes_that_row_back_to_main() {
    use super::actions::Action;
    use super::state::Mode;
    use crate::domain::repo::Snapshot;
    use crate::domain::status::{Head, RepoState};
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    // On the branch topic, whose upstream is gone; the main branch is
    // known or not.
    let gone = |heads: &[&str]| {
        let mut snap = snapshot(Counts::default(), Upstream::Gone, &["main", "topic"]);
        snap.status.head = Head::Branch("topic".into());
        snap.status.tracking = Some("origin/topic".into());
        snap.remote_heads = heads.iter().map(|head| (*head).to_owned()).collect();
        snap
    };
    // alpha can go back; beta is the main branch itself, gamma has no
    // upstream at all.
    for name in ["alpha", "beta", "gamma"] {
        app.cards
            .push(card(name, Counts::default(), Upstream::None));
    }
    let mut main = gone(&["origin/main"]);
    main.status.head = Head::Branch("main".into());
    app.cards[1].probe = Some(Ok(main));
    let alpha = PathBuf::from("/repos/alpha");
    let beta = PathBuf::from("/repos/beta");
    // The card is read again after every command: git and the card say
    // the same.
    let state = |app: &mut App, snap: Snapshot| {
        crate::app::tests::settle(app, |app| !app.is_busy(&PathBuf::from("/repos/alpha")));
        app.handle_events();
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        app.cards[0].probe = Some(Ok(snap));
    };
    let ran = |at: usize| {
        let (repo, args) = backend.runs.lock().unwrap()[at].clone();
        (repo, args.join(" "))
    };
    let count = || backend.runs.lock().unwrap().len();
    // What takes alpha back on a click: its cell in the table, and the
    // text in the detail strip while alpha is the selected row.
    let cells = |app: &mut App| -> Vec<ratatui::layout::Rect> {
        let lines = screen(app, 100, 30);
        let back = Action::BackToMain(PathBuf::from("/repos/alpha"));
        let cells: Vec<_> = app
            .gui
            .spots
            .iter()
            .filter(|spot| spot.button == MouseButton::Left && spot.action == back)
            .map(|spot| spot.area)
            .collect();
        for cell in &cells {
            assert_eq!(drawn_in(&lines, *cell), "upstream gone");
        }
        cells
    };
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };
    let entry = "Back to main".to_owned();

    state(&mut app, gone(&["origin/main"]));
    app.marked.insert(PathBuf::from("/repos/gamma"));
    let found = cells(&mut app);
    assert_eq!(found.len(), 2, "the row and the detail strip");
    let going_back = app
        .gui
        .spots
        .iter()
        .filter(|spot| matches!(spot.action, Action::BackToMain(_)))
        .count();
    assert_eq!(going_back, 2, "beta and gamma do not go back");
    let (alpha_y, _) = app.gui.rows_at[0].clone();
    let (beta_y, _) = app.gui.rows_at[1].clone();
    let cell = *found.iter().find(|cell| cell.y == alpha_y).unwrap();

    // The same cell of the row on the main branch marks the row, as any
    // click.
    click(&mut app, cell.x, beta_y);
    assert!(app.marked.contains(&beta));
    assert_eq!(count(), 0);
    // Beside the text the click on alpha's row marks it, too.
    click(&mut app, cell.x + cell.width, alpha_y);
    assert!(app.marked.contains(&alpha));
    app.marked.remove(&alpha);
    app.gui.last_click = None;
    assert_eq!(count(), 0);

    // On the text it takes that one repository back, whatever is marked,
    // and marks nothing. Nothing is asked; the run is in the output panel.
    screen(&mut app, 100, 30);
    click(&mut app, cell.x + cell.width - 1, alpha_y);
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), (alpha.clone(), "back origin topic Stop".to_owned()));
    assert!(!app.marked.contains(&alpha));
    assert!(app.confirm.is_none(), "no question first");
    assert_eq!(app.log.len(), 1);
    assert_eq!(
        app.log.last().map(|run| run.command.as_str()),
        Some("switch main && git pull --ff-only && git branch -d topic")
    );

    // The text in the detail strip does the same.
    state(&mut app, gone(&["origin/main"]));
    app.gui.selected = Some(alpha.clone());
    let found = cells(&mut app);
    let strip = *found.iter().find(|cell| cell.y != alpha_y).unwrap();
    click(&mut app, strip.x, strip.y);
    settle_runs(&mut app, &backend, 2);
    assert_eq!(ran(1), (alpha.clone(), "back origin topic Stop".to_owned()));

    // The key path: Back to main in the row's menu, only where it is
    // offered. A clone that does not know the main branch has it too.
    state(&mut app, gone(&[]));
    press(&mut app, KeyCode::Char('x'));
    assert!(labels(&app).contains(&entry));
    assert!(!labels(&app).contains(&"Publish".to_owned()));
    pick(&mut app, "Back to main");
    assert_eq!(app.gui.mode, Mode::Board);
    settle_runs(&mut app, &backend, 3);
    assert_eq!(ran(2), (alpha.clone(), "back origin topic Stop".to_owned()));
    for other in ["beta", "gamma"] {
        app.gui.selected = Some(PathBuf::from(format!("/repos/{other}")));
        press(&mut app, KeyCode::Char('x'));
        assert!(!labels(&app).contains(&entry), "{other}");
        press(&mut app, KeyCode::Esc);
    }

    // A stopped operation: the text takes no click, the menu has no
    // entry.
    let mut stopped = gone(&["origin/main"]);
    stopped.state = RepoState::Rebasing;
    state(&mut app, stopped);
    app.gui.selected = Some(alpha.clone());
    assert!(cells(&mut app).is_empty());
    press(&mut app, KeyCode::Char('x'));
    assert!(!labels(&app).contains(&entry));
    assert_eq!(count(), 3);
}

#[test]
fn n_and_u_mark_and_filter_new_and_gone_rows_and_m_runs_publish_and_back_to_main() {
    use super::state::Mode;
    use crate::app::MarkBy;
    use crate::domain::remote::Remote;
    use crate::domain::status::Head;
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    for name in ["alpha", "beta", "gamma"] {
        app.cards
            .push(card(name, Counts::default(), Upstream::None));
    }
    let origin = vec![Remote {
        name: "origin".to_owned(),
        url: String::new(),
    }];
    // alpha is on a new branch, the upstream of beta's branch is gone,
    // gamma has no remote.
    let mut new = snapshot(Counts::default(), Upstream::None, &["main"]);
    new.remotes = origin.clone();
    let mut gone = snapshot(Counts::default(), Upstream::Gone, &["main", "topic"]);
    gone.status.head = Head::Branch("topic".into());
    gone.status.tracking = Some("origin/topic".into());
    gone.remote_heads = vec!["origin/main".to_owned()];
    gone.remotes = origin;
    app.cards[0].probe = Some(Ok(new));
    app.cards[1].probe = Some(Ok(gone));
    let alpha = PathBuf::from("/repos/alpha");
    let beta = PathBuf::from("/repos/beta");
    let gamma = PathBuf::from("/repos/gamma");
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };
    let ran = |at: usize| {
        let (repo, args) = backend.runs.lock().unwrap()[at].clone();
        (repo, args.join(" "))
    };
    let count = || backend.runs.lock().unwrap().len();

    // The keys, drawn in the toolbar beside the others.
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "mark a d b p n u"), "{lines:#?}");
    assert!(shown(&lines, "[N] new (1) [U] gone (1)"), "{lines:#?}");
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(app.marked_repos(), vec![alpha.clone()]);
    alt(&mut app, 'n');
    assert_eq!(app.marked_repos(), vec![beta.clone(), gamma.clone()]);
    press(&mut app, KeyCode::Char('u'));
    assert_eq!(app.marked_repos(), vec![beta.clone()]);
    assert_eq!(app.status_filter, None, "marking never filters");
    press(&mut app, KeyCode::Char('N'));
    assert_eq!(app.status_filter, Some(MarkBy::New));
    assert_eq!(app.shown_cards().len(), 1);
    assert_eq!(app.marked_repos(), vec![alpha.clone()]);
    press(&mut app, KeyCode::Char('U'));
    assert_eq!(app.status_filter, Some(MarkBy::Gone));
    assert_eq!(app.marked_repos(), vec![beta.clone()]);
    press(&mut app, KeyCode::Char('A'));
    assert_eq!(app.status_filter, None);

    // They take clicks as the others do; a right click on a mark key
    // marks the other rows.
    let lines = screen(&mut app, 120, 30);
    let n = column_of(&lines[1], " n ") + 1;
    let u = column_of(&lines[1], " u ") + 1;
    click(&mut app, n, 1);
    assert_eq!(app.marked_repos(), vec![alpha.clone()]);
    click(&mut app, u, 1);
    assert_eq!(app.marked_repos(), vec![beta.clone()]);
    right_click(&mut app, u, 1);
    assert_eq!(app.marked_repos(), vec![alpha.clone(), gamma.clone()]);
    click(&mut app, column_of(&lines[1], "[U]"), 1);
    assert_eq!(app.status_filter, Some(MarkBy::Gone));
    screen(&mut app, 120, 30);
    click(&mut app, column_of(&lines[1], "[N]"), 1);
    assert_eq!(app.status_filter, Some(MarkBy::New));
    press(&mut app, KeyCode::Char('A'));

    // Nothing marked: the menu has nothing to run.
    alt(&mut app, 'a');
    press(&mut app, KeyCode::Char('m'));
    assert_eq!(labels(&app), ["mark repositories first"]);
    press(&mut app, KeyCode::Esc);

    // Publish and Back to main stand after the card buttons.
    press(&mut app, KeyCode::Char('a'));
    press(&mut app, KeyCode::Char('m'));
    let entries = labels(&app);
    assert_eq!(entries.len(), app.config.buttons.len() + 2);
    assert_eq!(
        entries[app.config.buttons.len()..],
        ["Publish", "Back to main"]
    );
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "Publish") && shown(&lines, "Back to main"));

    // Publish runs where the branch is new and names the rest.
    pick(&mut app, "Publish");
    assert_eq!(app.gui.mode, Mode::Board);
    assert!(
        app.run_ask.is_none() && app.confirm.is_none(),
        "nobody asks"
    );
    let skipped = app.log.last().unwrap();
    assert_eq!(skipped.command, "# Publish: skipped");
    let text = skipped.text("", None);
    assert!(
        text.contains("beta: skipped, the branch has an upstream"),
        "{text}"
    );
    assert!(text.contains("gamma: skipped, no remote"), "{text}");
    assert!(!text.contains("alpha"), "{text}");
    settle_runs(&mut app, &backend, 1);
    assert_eq!(ran(0), (alpha.clone(), "push -u origin HEAD".to_owned()));

    // Back to main runs where the upstream is gone, and leaves local
    // changes alone without a question.
    crate::app::tests::settle(&mut app, |app| !app.is_busy(&alpha));
    app.handle_events();
    app.marked.remove(&alpha);
    press(&mut app, KeyCode::Char('m'));
    pick(&mut app, "Back to main");
    assert!(
        app.run_ask.is_none() && app.confirm.is_none(),
        "nobody asks"
    );
    let skipped = app.log.last().unwrap();
    assert_eq!(skipped.command, "# Back to main: skipped");
    let text = skipped.text("", None);
    assert!(
        text.contains("gamma: skipped, the upstream is not gone"),
        "{text}"
    );
    settle_runs(&mut app, &backend, 2);
    assert_eq!(ran(1), (beta.clone(), "back origin topic Skip".to_owned()));

    // Nothing marked fits: nothing runs, and a toast says so.
    crate::app::tests::settle(&mut app, |app| !app.is_busy(&beta));
    app.handle_events();
    app.marked.clear();
    app.marked.insert(gamma);
    let runs = app.log.len();
    for (entry, toast) in [
        ("Publish", "No marked repository has a new branch"),
        ("Back to main", "No marked repository has a gone upstream"),
    ] {
        press(&mut app, KeyCode::Char('m'));
        pick(&mut app, entry);
        assert_eq!(app.toasts.last().map(|t| t.text.as_str()), Some(toast));
    }
    assert_eq!(app.log.len(), runs);
    assert_eq!(count(), 2);
}

#[test]
fn the_teach_box_shows_what_runs_and_settings_switch_it_on_and_show_all_again() {
    use super::settings::Row;
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_on_front::<Tui>(backend.clone(), Arc::new(FakeDesktop::default()), None);
    app.cards
        .push(card("alpha", Counts::default(), Upstream::None));

    // Settings switch teach mode on.
    press(&mut app, KeyCode::Char('S'));
    let lines = screen(&mut app, 100, 40);
    assert!(shown(&lines, "[ ] Teach mode"));
    settings_to(&mut app, Row::Teach);
    press(&mut app, KeyCode::Enter);
    assert!(app.config.teach);
    press(&mut app, KeyCode::Esc);

    // A switch from the card's menu shows its teach box; Esc cancels.
    let repo = PathBuf::from("/repos/alpha");
    app.run_entry("switch main", repo.clone());
    let lines = screen(&mut app, 100, 30);
    assert!(shown(&lines, " Switch to a branch "));
    assert!(shown(&lines, "git switch main"));
    assert!(shown(&lines, "Switches to the branch"));
    nothing_reaches_the_board(&mut app);
    press(&mut app, KeyCode::Esc);
    assert!(app.teach.is_none());
    assert!(backend.runs.lock().unwrap().is_empty());

    // Enter runs, and the action is seen.
    app.run_entry("switch main", repo.clone());
    click_label(&mut app, "Enter runs");
    assert!(app.teach.is_none());
    crate::app::tests::settle(&mut app, |_| backend.runs.lock().unwrap().len() == 1);
    assert!(app.config.taught.contains("switch"));

    // Show all again in Settings.
    press(&mut app, KeyCode::Char('S'));
    let lines = screen(&mut app, 100, 40);
    assert!(shown(&lines, "Show all again (1 seen)"));
    settings_to(&mut app, Row::TeachAgain);
    press(&mut app, KeyCode::Enter);
    assert!(app.config.taught.is_empty());
}

#[test]
fn the_branches_tab_draws_three_columns_and_tab_moves_between_them() {
    use super::state::Mode;
    let (mut app, backend) = repo_app();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    open_view(&mut app);
    press(&mut app, KeyCode::Char('2'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    let lines = screen(&mut app, 140, 30);
    assert!(shown(&lines, " 2 Branches "));
    assert!(shown(&lines, " Local branches "));
    assert!(shown(&lines, " Commits of main "));
    assert!(shown(&lines, " origin \u{25be} (o) "));
    // main is the main branch; topic is behind its upstream.
    assert!(shown(&lines, "\u{26a0} main"));
    assert!(shown(&lines, "topic \u{2193}2"));
    assert!(shown(&lines, "tip of main"));
    assert!(shown(&lines, "\u{267b} done"));
    // x opens the row's menu; Tab goes to the next column.
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('x'));
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu is open");
    };
    assert_eq!(menu.title, "topic");
    let labels: Vec<String> = menu.shown().iter().map(|i| i.label.clone()).collect();
    assert_eq!(labels[0], "Fast-forward");
    assert!(labels.contains(&"Set tag\u{2026}".to_owned()));
    press(&mut app, KeyCode::Esc);
    // A commit of the middle column has the commit menu of Commits.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('x'));
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu is open");
    };
    assert_eq!(menu.title, "main");
    assert_eq!(menu.shown()[0].label, "Apply to repositories\u{2026}");
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.gui.branch_column, 2);
    // The newest first: origin/main, then origin/topic.
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |app| {
        backend.branch_logs.lock().unwrap().len() == 2
            && app
                .repo_view
                .as_ref()
                .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    let lines = screen(&mut app, 140, 30);
    assert!(shown(&lines, " Commits of origin/topic "));
    // The right column is split: the remote branches over the commit's
    // pane, which says what to do while no commit is picked.
    assert!(shown(&lines, " Commit "));
    assert!(shown(&lines, "Pick a commit to see it."));
    press(&mut app, KeyCode::BackTab);
    assert_eq!(app.gui.branch_column, 1);
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view.as_ref().is_some_and(|v| v.diff.is_some())
    });
    let lines = screen(&mut app, 140, 30);
    assert!(shown(&lines, "2 files changed"));
    assert!(shown(&lines, " origin \u{25be} (o) "));
    assert!(shown(&lines, "\u{267b} done"));
    assert!(!shown(&lines, "back to origin"));
    // The pane is the fourth stop of Tab: j moves its cursor, Enter
    // unfolds a file; Tab goes on to the left column, Shift+Tab back.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert!(app.gui.pane_focus);
    let pane = app.gui.pane_area;
    let files = (0..10).find(|_| {
        press(&mut app, KeyCode::Char('j'));
        let row = app.gui.pane_cursor;
        app.repo_view.as_ref().is_some_and(|v| {
            super::repo::pane_rows(v)
                .get(row)
                .is_some_and(|r| r.file.is_some())
        })
    });
    assert!(files.is_some(), "a file row of the commit");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.repo_view.as_ref().unwrap().unfolded.len(), 1);
    press(&mut app, KeyCode::BackTab);
    assert!(!app.gui.pane_focus);
    assert_eq!(app.gui.branch_column, 2);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert!(!app.gui.pane_focus);
    assert_eq!(app.gui.branch_column, 0);
    press(&mut app, KeyCode::BackTab);
    assert!(app.gui.pane_focus);
    // The wheel over the pane moves its cursor while it has the keys.
    let at = app.gui.pane_cursor;
    wheel(
        &mut app,
        true,
        pane.x.saturating_add(2),
        pane.y.saturating_add(2),
    );
    assert!(app.gui.pane_cursor > at);
    // A click in a column takes the keys back from the pane.
    let local = app.gui.branch_areas[0];
    click(&mut app, local.x.saturating_add(2), local.y);
    assert!(!app.gui.pane_focus);
    // The remote's name lists the remotes to pick, add and remove.
    let heading = app.gui.branch_heading;
    click(&mut app, heading.x.saturating_add(2), heading.y);
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu is open");
    };
    let labels: Vec<String> = menu.shown().iter().map(|i| i.label.clone()).collect();
    assert_eq!(
        labels,
        [
            "origin (shown)",
            "Add remote\u{2026}",
            "Remove origin\u{2026}"
        ]
    );
    // Esc closes the menu first, then goes back to the board.
    press(&mut app, KeyCode::Esc);
    assert!(app.repo_view.is_some());
    press(&mut app, KeyCode::Esc);
    assert!(app.repo_view.is_none());
}

#[test]
fn a_commit_in_the_branches_tab_has_the_commit_menu_of_the_commits_tab() {
    use super::state::Mode;
    use crate::domain::details::parse_log;
    let (mut app, backend) = repo_app();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    // The fake history of a branch is one commit named as the branch: the
    // tip of main is the newest commit of the Commits tab too.
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.commits = parse_log(
            "main\tmain\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tTip\tbbbb\n\
             bbbb\tbbbb\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tBase\t\n",
        );
    }
    let snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    app.cards[0].probe = Some(Ok(snap));
    open_view(&mut app);
    press(&mut app, KeyCode::Char('2'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    screen(&mut app, 140, 30);
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };
    // x on the commit picks it and opens the full menu, the same items as
    // in Commits.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('x'));
    let offered = labels(&app);
    for entry in [
        "Apply to repositories\u{2026}",
        "Copy\u{2026}",
        "Go to parent\u{2026}",
        "Amend\u{2026}",
        "Revert",
        "Reword\u{2026}",
        "Drop\u{2026}",
        "Reset to here\u{2026}",
        "Tags\u{2026}",
    ] {
        assert!(
            offered.contains(&entry.to_owned()),
            "{entry} in {offered:?}"
        );
    }
    // The very items of the same commit's menu in Commits.
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('3'));
    screen(&mut app, 140, 30);
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert_eq!(labels(&app), offered);
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('2'));
    screen(&mut app, 140, 30);
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(
        app.repo_view.as_ref().unwrap().selected,
        Some(crate::domain::details::DiffTarget::Commit("main".into()))
    );
    settle_diff(&mut app);
    // The entries act on this commit.
    pick(&mut app, "Copy\u{2026}");
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu is open");
    };
    assert_eq!(menu.title, "copy");
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Reset to here\u{2026}");
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu is open");
    };
    assert_eq!(menu.title, "reset to main");
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Tags\u{2026}");
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu is open");
    };
    assert_eq!(menu.title, "tags of main");
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('x'));
    pick(&mut app, "Revert");
    settle_runs(&mut app, &backend, 1);
    assert_eq!(
        backend.runs.lock().unwrap()[0].1.join(" "),
        "revert --no-edit main"
    );
    // A commit the Commits tab does not list has no rewrites: the tip of
    // another branch.
    let right = app.gui.branch_areas[2];
    click(&mut app, right.x.saturating_add(2), right.y);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view.as_ref().is_some_and(|v| {
            v.branches.log.as_ref().is_some_and(|l| {
                l.as_ref()
                    .is_ok_and(|l| l.first().is_some_and(|c| c.hash != "main"))
            })
        })
    });
    screen(&mut app, 140, 30);
    let middle = app.gui.branch_areas[1];
    right_click(&mut app, middle.x.saturating_add(2), middle.y);
    assert_eq!(
        labels(&app),
        [
            "Apply to repositories\u{2026}",
            "Copy\u{2026}",
            "Go to parent\u{2026}",
            "Reset to here\u{2026}",
            "Tags\u{2026}"
        ]
    );
}

#[test]
fn space_checks_out_the_branch_under_the_cursor_in_the_branches_tab() {
    use super::state::Mode;
    let (mut app, backend) = repo_app();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    open_view(&mut app);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    screen(&mut app, 140, 30);
    // The checked-out branch: nothing to do, and no menu.
    press(&mut app, KeyCode::Char(' '));
    assert!(backend.runs.lock().unwrap().is_empty());
    assert!(!matches!(app.gui.mode, Mode::Menu(_)));
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char(' '));
    settle_runs(&mut app, &backend, 1);
    assert_eq!(backend.runs.lock().unwrap()[0].1, ["switch", "topic"]);
    // A commit takes nothing; a remote branch is checked out as its menu's
    // first entry does.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(backend.runs.lock().unwrap().len(), 1);
    assert!(!matches!(app.gui.mode, Mode::Menu(_)));
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char(' '));
    settle_runs(&mut app, &backend, 2);
}

#[test]
fn f_fast_forwards_the_local_branch_under_the_cursor() {
    let (mut app, backend) = repo_app();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    open_view(&mut app);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    screen(&mut app, 140, 30);
    // The checked-out branch pulls; another one is fetched into.
    press(&mut app, KeyCode::Char('f'));
    settle_runs(&mut app, &backend, 1);
    assert_eq!(backend.runs.lock().unwrap()[0].1, ["pull", "--ff-only"]);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('f'));
    settle_runs(&mut app, &backend, 2);
    assert_eq!(
        backend.runs.lock().unwrap()[1].1,
        ["fetch", "origin", "topic:topic"]
    );
    // A remote branch has nothing to fast-forward, and `f` fetches nothing.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('f'));
    crate::app::tests::settle(&mut app, |_| true);
    assert_eq!(backend.runs.lock().unwrap().len(), 2);
}

#[test]
fn shift_r_renames_the_local_branch_under_the_cursor() {
    use super::state::Mode;
    let (mut app, backend) = repo_app();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    open_view(&mut app);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    screen(&mut app, 140, 30);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('R'));
    assert!(
        matches!(&app.gui.mode, Mode::Prompt(p) if p.title == "rename topic to"),
        "R asks for the new name of topic"
    );
}

#[test]
fn d_deletes_the_branch_under_the_cursor_here_or_on_the_remote() {
    let (mut app, backend) = repo_app();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    open_view(&mut app);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    screen(&mut app, 140, 30);
    // The checked-out branch stays.
    press(&mut app, KeyCode::Char('d'));
    assert!(backend.runs.lock().unwrap().is_empty());
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Char('d'));
    settle_runs(&mut app, &backend, 1);
    assert_eq!(backend.runs.lock().unwrap()[0].1, ["branch", "-d", "topic"]);
    // On the remote it asks first.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('d'));
    let (_, question) = app.confirm.clone().unwrap().ask.unwrap();
    assert!(question.contains("on origin"), "{question}");
}

#[test]
fn t_switches_a_branches_column_to_tags_and_back() {
    use super::state::Mode;
    let (mut app, backend) = repo_app();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    *backend.remote_tags.lock().unwrap() = Some(crate::app::tests::remote_tags());
    open_view(&mut app);
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    press(&mut app, KeyCode::Char('t'));
    let lines = screen(&mut app, 140, 30);
    assert!(shown(&lines, " Local tags (t) "));
    assert!(shown(&lines, "v1"));
    press(&mut app, KeyCode::Char('x'));
    match &app.gui.mode {
        Mode::Menu(menu) => assert!(menu.items.iter().any(|i| i.label == "Checkout (detached)")),
        other => panic!("{other:?}"),
    }
    press(&mut app, KeyCode::Esc);
    // `d` deletes the tag here, after asking.
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.confirm.clone().unwrap().command, "tag -d v1");
    app.cancel_run();
    // The right column asks the remote.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Char('t'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| v.branches.remote_tag_list.is_some())
    });
    let lines = screen(&mut app, 140, 30);
    assert!(shown(&lines, "v2"));
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(
        app.confirm.clone().unwrap().command,
        "push origin --delete refs/tags/v2"
    );
    app.cancel_run();
    press(&mut app, KeyCode::Char('t'));
    let lines = screen(&mut app, 140, 30);
    assert!(shown(&lines, "branches (t)"));
}

#[test]
fn a_click_on_dirty_in_the_branches_tab_goes_to_the_files_tab() {
    use crate::domain::details::RepoTab;
    let (mut app, backend) = dirty_view();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    press(&mut app, KeyCode::Char('2'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    let lines = screen(&mut app, 140, 30);
    let (y, line) = lines
        .iter()
        .enumerate()
        .find(|(_, line)| line.contains("(dirty)"))
        .unwrap();
    let x = line
        .char_indices()
        .position(|(at, _)| {
            line.get(at..)
                .is_some_and(|rest| rest.starts_with("(dirty)"))
        })
        .unwrap();
    let x = u16::try_from(x).unwrap();
    let y = u16::try_from(y).unwrap();
    let tab = |app: &App| app.repo_view.as_ref().unwrap().tab;
    // A click on the branch's name picks it and stays.
    click(&mut app, x.saturating_sub(3), y);
    assert_eq!(tab(&app), RepoTab::Branches);
    click(&mut app, x.saturating_add(1), y);
    assert_eq!(tab(&app), RepoTab::Files);
}

#[test]
fn t_sets_pushes_and_deletes_the_tags_of_a_commit() {
    use super::state::Mode;
    use crate::domain::details::parse_log;
    let (mut app, backend) = repo_app();
    if let Some(details) = backend.details.lock().unwrap().as_mut() {
        details.commits = parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\ttag: v0\tFix the thing\n",
        );
    }
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.remotes = vec![crate::domain::remote::Remote {
        name: "origin".into(),
        url: "git@github.com:o/r.git".into(),
    }];
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    app.cards[0].probe = Some(Ok(snap));
    let ran = |at: usize| backend.runs.lock().unwrap()[at].1.join(" ");
    let labels = |app: &App| -> Vec<String> {
        let Mode::Menu(menu) = &app.gui.mode else {
            panic!("no menu is open");
        };
        menu.shown().iter().map(|i| i.label.clone()).collect()
    };
    open_view(&mut app);
    press(&mut app, KeyCode::Char('3'));
    put_cursor(&mut app, "Fix the thing");
    press(&mut app, KeyCode::Char('T'));
    assert_eq!(
        labels(&app),
        [
            "Set tag\u{2026}",
            "Push tag v0 to origin",
            "Delete tag v0\u{2026}",
            "Delete tag v0 on origin\u{2026}",
            "Delete tag v0 here and on origin\u{2026}",
        ]
    );
    // A name and a message make an annotated tag; it goes to origin too.
    pick(&mut app, "Set tag\u{2026}");
    assert!(matches!(app.gui.mode, Mode::Prompt(_)));
    type_line(&mut app, "v1 First release");
    press(&mut app, KeyCode::Enter);
    pick(&mut app, "Set tag v1 and push it to origin");
    crate::app::tests::settle(&mut app, |_| backend.runs.lock().unwrap().len() >= 2);
    assert_eq!(ran(0), "tag -a v1 -m First release aaaabbbb");
    assert_eq!(ran(1), "push origin refs/tags/v1");

    // Deleting asks first.
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view.as_ref().is_some_and(|v| v.details.is_some())
    });
    put_cursor(&mut app, "Fix the thing");
    press(&mut app, KeyCode::Char('T'));
    pick(&mut app, "Delete tag v0 here and on origin\u{2026}");
    assert!(app.confirm.is_some());
    let lines = screen(&mut app, 120, 30);
    assert!(shown(&lines, "Delete the tag v0 here and on origin?"));
    press(&mut app, KeyCode::Enter);
    crate::app::tests::settle(&mut app, |_| backend.runs.lock().unwrap().len() >= 4);
    assert_eq!(ran(2), "push origin --delete refs/tags/v0");
    assert_eq!(ran(3), "tag -d v0");

    // A right click on a commit offers the tags too.
    let list = app.gui.list_area;
    right_click(&mut app, list.x + 1, list.y);
    assert!(labels(&app).contains(&"Tags\u{2026}".to_owned()));
}

/// Whether the cell at `x`, `y` is drawn reversed.
fn reversed_at(app: &mut App, width: u16, height: u16, x: u16, y: u16) -> bool {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| board::draw(frame, app)).unwrap();
    terminal.backend().buffer()[(x, y)]
        .modifier
        .contains(ratatui::style::Modifier::REVERSED)
}

#[test]
fn a_drag_in_the_commit_pane_selects_characters_and_copies_them_on_release() {
    use super::actions::Action;
    use super::state::Mode;
    let (mut app, _) = repo_app();
    app.config.file_tree = false;
    open_commits(&mut app);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    screen(&mut app, 120, 34);
    let pane = app.gui.pane_area;
    let rows = super::repo::pane_rows(app.repo_view.as_ref().unwrap());
    let text = |at: usize| rows[at].line.to_string();
    let mouse = |app: &mut App, kind: MouseEventKind, x: u16, y: u16| {
        keys::on_mouse(app, mouse_event(kind, x, y));
    };
    // From the third cell of the first row (on the hash, which copies on
    // a click) to the fourth cell of the second row.
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        pane.x + 2,
        pane.y,
    );
    mouse(
        &mut app,
        MouseEventKind::Drag(MouseButton::Left),
        pane.x + 3,
        pane.y + 1,
    );
    assert!(app.gui.copies.is_empty(), "nothing before the release");
    assert!(reversed_at(&mut app, 120, 34, pane.x + 2, pane.y));
    assert!(reversed_at(&mut app, 120, 34, pane.x + 3, pane.y + 1));
    assert!(!reversed_at(&mut app, 120, 34, pane.x + 1, pane.y));
    assert!(!reversed_at(&mut app, 120, 34, pane.x + 4, pane.y + 1));
    mouse(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        pane.x + 3,
        pane.y + 1,
    );
    let first: String = text(0).chars().skip(2).collect();
    let second: String = text(1).chars().take(4).collect();
    let selected = format!("{first}\n{second}");
    assert_eq!(
        app.gui.copies,
        std::slice::from_ref(&selected),
        "not the hash"
    );
    // `y` copies the selection, and so does Copy of the right click.
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.gui.copies.last(), Some(&selected));
    screen(&mut app, 120, 34);
    right_click(&mut app, pane.x + 5, pane.y + 3);
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu");
    };
    assert_eq!(menu.items.len(), 1);
    assert_eq!(menu.items[0].label, "Copy");
    assert_eq!(menu.items[0].action, Action::Copy(selected.clone()));
    press(&mut app, KeyCode::Esc);
    // Esc lets the selection go first, then leaves the view.
    press(&mut app, KeyCode::Esc);
    assert!(app.repo_view.is_some());
    assert!(app.gui.pane_selection.is_none());
    assert!(!reversed_at(&mut app, 120, 34, pane.x + 2, pane.y));
    // Without a selection `y` and Copy copy the whole pane.
    let all = app.text_of(&crate::app::TextOf::Pane).unwrap();
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.gui.copies.last(), Some(&all));
    press(&mut app, KeyCode::Esc);
    assert!(app.repo_view.is_none());
}

#[test]
fn shift_and_the_arrows_select_whole_lines_of_the_commit_pane() {
    let (mut app, _) = repo_app();
    app.config.file_tree = false;
    open_commits(&mut app);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    screen(&mut app, 120, 34);
    let rows = super::repo::pane_rows(app.repo_view.as_ref().unwrap());
    let shift = |app: &mut App, code: KeyCode| {
        on_event(app, Event::Key(KeyEvent::new(code, KeyModifiers::SHIFT)));
    };
    press(&mut app, KeyCode::Tab);
    shift(&mut app, KeyCode::Down);
    shift(&mut app, KeyCode::Down);
    shift(&mut app, KeyCode::Down);
    shift(&mut app, KeyCode::Up);
    assert_eq!(app.gui.pane_cursor, 2);
    let pane = app.gui.pane_area;
    // Whole lines, over the pane's width.
    let right = pane.x + pane.width - 1;
    assert!(reversed_at(&mut app, 120, 34, right, pane.y + 1));
    assert!(!reversed_at(&mut app, 120, 34, right, pane.y + 3));
    // The cursor's row, the last selected, is reversed as the others.
    assert!(reversed_at(&mut app, 120, 34, right, pane.y + 2));
    assert!(reversed_at(&mut app, 120, 34, pane.x, pane.y + 2));
    press(&mut app, KeyCode::Char('y'));
    let lines: Vec<String> = rows[..3].iter().map(|r| r.line.to_string()).collect();
    assert_eq!(app.gui.copies.last(), Some(&lines.join("\n")));
    // A plain arrow lets them go.
    press(&mut app, KeyCode::Down);
    assert!(app.gui.pane_selection.is_none());
}

#[test]
fn the_branches_commit_pane_selects_and_copies_as_the_commits_pane_does() {
    use super::actions::Action;
    use super::state::Mode;
    let (mut app, backend) = repo_app();
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    open_view(&mut app);
    press(&mut app, KeyCode::Char('2'));
    crate::app::tests::settle(&mut app, |app| {
        app.repo_view
            .as_ref()
            .is_some_and(|v| matches!(v.branches.log, Some(Ok(_))))
    });
    // The first commit of the middle column, shown in the pane.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    screen(&mut app, 140, 30);
    let pane = app.gui.pane_area;
    let rows = super::repo::pane_rows(app.repo_view.as_ref().unwrap());
    let mouse = |app: &mut App, kind: MouseEventKind, x: u16, y: u16| {
        keys::on_mouse(app, mouse_event(kind, x, y));
    };
    // A drag over the first row's cells 1 to 4 copies them on release.
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        pane.x + 1,
        pane.y,
    );
    mouse(
        &mut app,
        MouseEventKind::Drag(MouseButton::Left),
        pane.x + 4,
        pane.y,
    );
    assert!(reversed_at(&mut app, 140, 30, pane.x + 1, pane.y));
    mouse(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        pane.x + 4,
        pane.y,
    );
    let selected: String = rows[0].line.to_string().chars().skip(1).take(4).collect();
    assert_eq!(app.gui.copies, std::slice::from_ref(&selected));
    press(&mut app, KeyCode::Char('y'));
    assert_eq!(app.gui.copies.last(), Some(&selected));
    // The right click offers Copy.
    screen(&mut app, 140, 30);
    right_click(&mut app, pane.x + 2, pane.y + 2);
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu");
    };
    assert_eq!(menu.items[0].label, "Copy");
    assert_eq!(menu.items[0].action, Action::Copy(selected.clone()));
    press(&mut app, KeyCode::Esc);
    // Esc lets the selection go before it leaves.
    press(&mut app, KeyCode::Esc);
    assert!(app.repo_view.is_some());
    assert!(app.gui.pane_selection.is_none());
    // With the keys in the pane Shift and the arrows select lines.
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Tab);
    assert!(app.gui.pane_focus);
    on_event(
        &mut app,
        Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT)),
    );
    press(&mut app, KeyCode::Char('y'));
    let lines: Vec<String> = rows[..2].iter().map(|r| r.line.to_string()).collect();
    assert_eq!(app.gui.copies.last(), Some(&lines.join("\n")));
}

#[test]
fn a_drag_over_blank_cells_of_the_pane_copies_nothing_and_clicks_nowhere() {
    let (mut app, _) = repo_app();
    app.config.file_tree = false;
    open_commits(&mut app);
    press(&mut app, KeyCode::Enter);
    settle_diff(&mut app);
    let drag = |app: &mut App, from: (u16, u16), to: (u16, u16)| {
        keys::on_mouse(
            app,
            mouse_event(MouseEventKind::Down(MouseButton::Left), from.0, from.1),
        );
        keys::on_mouse(
            app,
            mouse_event(MouseEventKind::Drag(MouseButton::Left), to.0, to.1),
        );
        keys::on_mouse(
            app,
            mouse_event(MouseEventKind::Up(MouseButton::Left), to.0, to.1),
        );
    };
    // Past the end of a file's row, which unfolds on a click.
    let file = pane_spot(&mut app, "M src/main.rs");
    let pane = app.gui.pane_area;
    let right = pane.x + pane.width - 1;
    drag(&mut app, (right - 3, file.y), (right, file.y));
    // Below the last row.
    let bottom = pane.y + pane.height - 1;
    drag(&mut app, (pane.x, bottom), (pane.x + 5, bottom));
    assert!(app.gui.copies.is_empty());
    assert!(app.gui.pane_selection.is_none());
    assert!(app.repo_view.as_ref().unwrap().unfolded.is_empty());
    assert_eq!(app.gui.mode, super::state::Mode::Board);
}

#[test]
fn space_d_and_the_right_click_stage_unstage_and_discard_in_the_files_pane() {
    use super::actions::Action;
    use super::state::Mode;
    use crate::domain::details::{ChangeKind, DiffTarget, FileChange};
    use crate::domain::staging::join_sections;
    let (mut app, backend) = repo_app();
    open_view(&mut app);
    press(&mut app, KeyCode::Char('1'));
    // Rows: the file, "Unstaged", its four lines, "Staged", its three.
    let show = |app: &mut App| {
        let view = app.repo_view.as_mut().unwrap();
        view.selected = Some(DiffTarget::File(FileChange {
            path: "src/main.rs".into(),
            kind: ChangeKind::Modified,
        }));
        view.diff = Some(Ok(join_sections(
            "@@ -1 +1,3 @@\n one\n+two\n+three\n",
            "@@ -1 +1,2 @@\n one\n+zero\n",
        )));
        screen(app, 120, 34);
    };
    let runs = |backend: &FakeBackend| backend.runs.lock().unwrap().len();
    // The run reads the file again: the fake's diff has no sections.
    let reloaded = |app: &App| matches!(&app.repo_view.as_ref().unwrap().diff, Some(Ok(diff)) if !diff.contains('\0'));
    let last = |backend: &FakeBackend| backend.runs.lock().unwrap().last().unwrap().1.join(" ");
    let patch = |ran: &str| std::fs::read_to_string(ran.rsplit(' ').next().unwrap()).unwrap();
    show(&mut app);
    let rows = super::repo::pane_rows(app.repo_view.as_ref().unwrap());
    let texts: Vec<String> = rows.iter().map(|r| r.line.to_string()).collect();
    assert_eq!(
        texts[1..],
        [
            "Unstaged",
            "@@ -1 +1,3 @@",
            " one",
            "+two",
            "+three",
            "Staged",
            "@@ -1 +1,2 @@",
            " one",
            "+zero"
        ]
    );

    // Space with nothing selected: the hunk under the cursor.
    press(&mut app, KeyCode::Tab);
    for _ in 0..4 {
        press(&mut app, KeyCode::Char('j'));
    }
    let before = runs(&backend);
    press(&mut app, KeyCode::Char(' '));
    crate::app::tests::settle(&mut app, |a| runs(&backend) > before && reloaded(a));
    let ran = last(&backend);
    assert!(
        ran.starts_with("apply --whitespace=nowarn --cached /"),
        "{ran}"
    );
    assert!(patch(&ran).ends_with("@@ -1,1 +1,3 @@\n one\n+two\n+three\n"));

    // Shift and the arrows select lines: only the changed ones count.
    show(&mut app);
    app.gui.pane_cursor = 3;
    on_event(
        &mut app,
        Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT)),
    );
    let before = runs(&backend);
    press(&mut app, KeyCode::Char(' '));
    crate::app::tests::settle(&mut app, |a| runs(&backend) > before && reloaded(a));
    assert!(patch(&last(&backend)).ends_with("@@ -1,1 +1,2 @@\n one\n+two\n"));

    // Space in Staged unstages; `d` there only says why not.
    show(&mut app);
    app.gui.pane_cursor = 9;
    let before = runs(&backend);
    press(&mut app, KeyCode::Char(' '));
    crate::app::tests::settle(&mut app, |a| runs(&backend) > before && reloaded(a));
    assert!(last(&backend).contains("--cached -R"));
    show(&mut app);
    app.gui.pane_cursor = 9;
    press(&mut app, KeyCode::Char('d'));
    assert!(app.confirm.is_none());
    // `d` in Unstaged asks first.
    app.gui.pane_cursor = 5;
    press(&mut app, KeyCode::Char('d'));
    let (heading, question) = app.confirm.clone().unwrap().ask.unwrap();
    assert_eq!(heading, "Discard lines");
    assert!(question.contains("2 changed lines"), "{question}");
    app.confirm = None;

    // The right click: what fits the row's section and the selection.
    let pane = app.gui.pane_area;
    let labels = |app: &App| match &app.gui.mode {
        Mode::Menu(menu) => menu.items.iter().map(|i| i.label.clone()).collect(),
        _ => Vec::new(),
    };
    right_click(&mut app, pane.x + 2, pane.y + 9);
    assert_eq!(app.gui.pane_cursor, 9);
    assert_eq!(
        labels(&app),
        [
            "Unstage hunk",
            "Copy",
            "Edit in $EDITOR (not in the working tree)"
        ]
    );
    app.gui.mode = Mode::Board;
    app.gui.pane_cursor = 3;
    on_event(
        &mut app,
        Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT)),
    );
    screen(&mut app, 120, 34);
    right_click(&mut app, pane.x + 2, pane.y + 4);
    assert_eq!(
        labels(&app)[..4],
        ["Stage lines", "Stage hunk", "Discard lines", "Discard hunk"]
    );
    let Mode::Menu(menu) = &app.gui.mode else {
        panic!("no menu");
    };
    assert!(matches!(
        &menu.items[0].action,
        Action::Lines(crate::domain::staging::LinesAct::Stage, lines) if lines.len() == 1
    ));
}
