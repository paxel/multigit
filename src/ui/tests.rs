//! Headless interaction tests of the full app view (no GPU rendering).

use crate::domain::history::History;
use crate::domain::status::{Counts, Upstream};
use crate::ui::app::tests::{FakeBackend, app_with, snapshot};
use crate::ui::app::{App, Card};
use crate::ui::cli::{PopupKind, input_id};
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn harness(app: App) -> Harness<'static, App> {
    harness_stepping(app, 0.25)
}

/// A harness whose frames are `step` seconds apart.
fn harness_stepping(app: App, step: f32) -> Harness<'static, App> {
    let h = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .with_step_dt(step)
        // egui 0.37 repaints once more for every widget it styles the first time, and the
        // Windows runner needs up to 7 frames to settle a new popup.
        .with_max_steps(8)
        // egui_kittest 0.37 fails on unnamed widgets; the app has some (spin buttons, text inputs).
        .with_accessibility_check(false)
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    crate::ui::style::apply(&h.ctx);
    h
}

/// App with one marked card whose snapshot has the given branches.
fn marked_app(backend: Arc<FakeBackend>, history: &[&str]) -> App {
    *backend.snapshot.lock().unwrap() = Some(snapshot(
        Counts::default(),
        Upstream::None,
        &["main", "feature-a", "feature-b"],
    ));
    let mut app = app_with(backend, None);
    let mut card = Card {
        path: PathBuf::from("/repo"),
        probe: None,
        fetch_error: None,
        last_command: None,
        chips: Vec::new(),
        merged: None,
        chips_for: None,
    };
    card.probe = Some(Ok(snapshot(
        Counts::default(),
        Upstream::None,
        &["main", "feature-a", "feature-b"],
    )));
    app.cards.push(card);
    app.marked.insert(PathBuf::from("/repo"));
    app.history = History::from_lines(history.iter().map(|s| s.to_string()));
    app
}

/// Step until worker events (subcommand list etc.) have arrived.
fn settle(h: &mut Harness<'static, App>, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done(h.state()) {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
}

fn focus_cli(h: &mut Harness<'static, App>) {
    h.ctx.memory_mut(|m| m.request_focus(input_id()));
    h.run();
}

fn type_text(h: &mut Harness<'static, App>, text: &str) {
    h.event(egui::Event::Text(text.to_owned()));
    h.run();
}

fn key(h: &mut Harness<'static, App>, key: Key) {
    h.key_press(key);
    h.run();
}

fn ready(backend: Arc<FakeBackend>, history: &[&str]) -> Harness<'static, App> {
    let mut h = harness(marked_app(backend, history));
    h.run();
    settle(&mut h, |a| !a.vocab.subcommands.is_empty());
    focus_cli(&mut h);
    h
}

#[test]
fn tab_single_match_inserts_inline() {
    let mut h = ready(Arc::default(), &[]);
    type_text(&mut h, "reba");
    key(&mut h, Key::Tab);
    assert_eq!(h.state().gui.cli.text, "rebase ");
    assert!(h.state().gui.cli.popup.is_none());
}

#[test]
fn tab_many_opens_popup_and_enter_accepts() {
    let mut h = ready(Arc::default(), &[]);
    type_text(&mut h, "switch fea");
    key(&mut h, Key::Tab);
    assert_eq!(h.state().gui.cli.text, "switch feature-");
    assert_eq!(
        h.state().gui.cli.popup.as_ref().map(|p| p.kind),
        Some(PopupKind::Completion)
    );
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Enter);
    assert_eq!(h.state().gui.cli.text, "switch feature-b ");
    assert!(h.state().gui.cli.popup.is_none());
    // Focus stays in the command line.
    assert!(h.ctx.memory(|m| m.has_focus(input_id())));
}

#[test]
fn popup_row_click_inserts() {
    let mut h = ready(Arc::default(), &[]);
    type_text(&mut h, "switch fea");
    key(&mut h, Key::Tab);
    h.get_by_label("feature-a").click();
    h.run();
    assert_eq!(h.state().gui.cli.text, "switch feature-a ");
    assert!(h.state().gui.cli.popup.is_none());
}

#[test]
fn auto_insert_off_opens_popup_for_single_match() {
    let mut app = marked_app(Arc::default(), &[]);
    app.config.auto_insert_single_match = false;
    let mut h = harness(app);
    h.run();
    settle(&mut h, |a| !a.vocab.subcommands.is_empty());
    focus_cli(&mut h);
    type_text(&mut h, "reba");
    key(&mut h, Key::Tab);
    assert_eq!(h.state().gui.cli.text, "reba");
    assert!(h.state().gui.cli.popup.is_some());
    key(&mut h, Key::Escape);
    assert!(h.state().gui.cli.popup.is_none());
    assert!(h.ctx.memory(|m| m.has_focus(input_id())));
}

#[test]
fn history_suggestion_and_up_down() {
    let mut h = ready(Arc::default(), &["pull --rebase", "status"]);
    type_text(&mut h, "pu");
    key(&mut h, Key::ArrowRight);
    assert_eq!(h.state().gui.cli.text, "pull --rebase");

    let mut h = ready(Arc::default(), &["pull --rebase", "status", "push"]);
    type_text(&mut h, "pu");
    key(&mut h, Key::ArrowUp);
    assert_eq!(h.state().gui.cli.text, "push");
    key(&mut h, Key::ArrowUp);
    assert_eq!(h.state().gui.cli.text, "pull --rebase");
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::ArrowDown);
    assert_eq!(h.state().gui.cli.text, "pu");
    assert!(h.ctx.memory(|m| m.has_focus(input_id())));
}

#[test]
fn ctrl_r_fuzzy_history() {
    let mut h = ready(
        Arc::default(),
        &["log --oneline", "status", "pull --rebase"],
    );
    h.key_press_modifiers(Modifiers::CTRL, Key::R);
    h.run();
    assert_eq!(
        h.state().gui.cli.popup.as_ref().map(|p| p.kind),
        Some(PopupKind::History)
    );
    type_text(&mut h, "lgo");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().gui.cli.text, "log --oneline");
}

#[test]
fn enter_runs_in_marked_repos() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = ready(backend.clone(), &[]);
    type_text(&mut h, "status -sb");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().gui.cli.text, "");
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    let runs = backend.runs.lock().unwrap().clone();
    assert!(runs.contains(&(
        PathBuf::from("/repo"),
        vec!["status".to_owned(), "-sb".to_owned()]
    )));
    assert_eq!(h.state().history.entries(), &["status -sb"]);
    assert!(h.ctx.memory(|m| m.has_focus(input_id())));
}

#[test]
fn bulk_destructive_shows_confirm_dialog() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = marked_app(backend.clone(), &[]);
    app.cards.push(Card {
        path: PathBuf::from("/other"),
        probe: None,
        fetch_error: None,
        last_command: None,
        chips: Vec::new(),
        merged: None,
        chips_for: None,
    });
    app.marked.insert(PathBuf::from("/other"));
    let mut h = harness(app);
    h.run();
    h.state_mut()
        .start_run("reset --hard", vec!["/repo".into(), "/other".into()]);
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().confirm.is_none());
    assert!(h.state().log.is_empty());
}

#[test]
fn card_shows_its_status() {
    let mut h = harness(marked_app(Arc::default(), &[]));
    h.run();
    h.get_by_label("repo");
    h.get_by_label("clean");
    h.get_by_label("no upstream");
    h.get_by_label("no tag");
    assert!(
        h.query_by_label("\u{d7}").is_none(),
        "no remove button on the card"
    );
    assert!(h.query_by_label("Remove marked").is_none());
}

/// The remote with this name, at example.org.
fn remote(name: &str, url: &str) -> crate::domain::remote::Remote {
    crate::domain::remote::Remote {
        name: name.into(),
        url: url.into(),
    }
}

#[test]
fn card_shows_the_remote_of_its_branch_and_a_click_copies_its_url() {
    let app = marked_app(Arc::default(), &[]);
    let snap = |app: &mut App, change: &dyn Fn(&mut crate::domain::repo::Snapshot)| {
        let Some(Ok(snap)) = &mut app.cards[0].probe else {
            panic!("no snapshot");
        };
        change(snap);
    };
    let mut h = harness(app);
    h.run();
    h.get_by_label("no remote");

    // Two remotes; the branch tracks the second one.
    snap(h.state_mut(), &|snap| {
        snap.remotes = vec![
            remote("origin", "https://me:s3cret@example.org/team/multigit.git"),
            remote("fork", "git@github.com:paxel/multigit.git"),
        ];
        snap.status.tracking = Some("fork/main".into());
    });
    h.run();
    h.get_by_label("remote");
    assert!(h.query_by_label_contains("push:").is_none());
    h.get_by_label("ssh github.com/paxel/multigit").click();
    h.step();
    assert_eq!(
        copied(&h),
        vec!["git@github.com:paxel/multigit.git".to_owned()]
    );
    assert!(h.state().marked.contains(&PathBuf::from("/repo")));
    h.event(egui::Event::PointerGone);
    h.run();

    // It pushes to the other one: the card says so, and shows no password.
    snap(h.state_mut(), &|snap| {
        snap.status.tracking = Some("origin/main".into());
        snap.push = Some("fork".into());
    });
    h.run();
    h.get_by_label("https example.org/team/multigit");
    h.get_by_label("push:");
    h.get_by_label("fork");
    assert!(h.query_by_label_contains("s3cret").is_none());

    // Several remotes, none of them origin, and no upstream.
    snap(h.state_mut(), &|snap| {
        snap.remotes = vec![remote("a", "/srv/a.git"), remote("b", "/srv/b.git")];
        snap.status.tracking = None;
        snap.push = None;
    });
    h.run();
    h.get_by_label("no remote for this branch");
}

#[test]
fn right_click_on_the_remote_moves_the_upstream_to_another_remote() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = marked_app(backend.clone(), &[]);
    let dated = |name: &str| crate::domain::repo::DatedRef {
        name: name.into(),
        commit: String::new(),
        date: 1,
    };
    let Some(Ok(snap)) = &mut app.cards[0].probe else {
        panic!("no snapshot");
    };
    snap.remotes = vec![
        remote("origin", "https://example.org/team/multigit.git"),
        remote("fork", "git@github.com:paxel/multigit.git"),
        remote("mirror", "/srv/mirror.git"),
    ];
    snap.dated.remote_branches = vec![dated("origin/main"), dated("fork/main")];
    snap.status.tracking = Some("origin/main".into());
    // What the next probe reads is the same.
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    let mut h = harness(app);
    h.run();
    assert!(h.query_by_label("Remote of main").is_none());
    h.get_by_label("https example.org/team/multigit")
        .click_secondary();
    h.run();
    h.get_by_label("Remote of main");
    // The one it tracks and the one without a branch main cannot be picked.
    let off = |h: &Harness<'static, App>, label: &str| {
        use egui_kittest::kittest::NodeT;
        h.get_by_label(label).accesskit_node().is_disabled()
    };
    assert!(off(&h, "origin  https example.org/team/multigit"));
    assert!(off(&h, "mirror  file /srv/mirror"));
    assert!(!off(&h, "fork  ssh github.com/paxel/multigit"));
    h.get_by_label("fork  ssh github.com/paxel/multigit")
        .click();
    h.run();
    assert!(
        h.query_by_label("Remote of main").is_none(),
        "the menu closed"
    );
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    let moved = (
        PathBuf::from("/repo"),
        vec![
            "branch".to_owned(),
            "--set-upstream-to=fork/main".to_owned(),
        ],
    );
    assert_eq!(backend.runs.lock().unwrap().last(), Some(&moved));
}

#[test]
fn right_click_removes_or_hides_the_marked_cards_and_settings_unhides() {
    let mut h = favorites_app();
    // An unmarked card: it alone is removed.
    h.get_by_label("web").click_secondary();
    h.run();
    h.get_by_label("Remove from board").click();
    h.run();
    assert_eq!(h.state().cards.len(), 2);
    assert!(h.state().config.hidden.is_empty());

    // A marked card: all marked cards are hidden.
    h.get_by_label("etl-load").click_secondary();
    h.run();
    h.get_by_label("2 repositories");
    h.get_by_label("Hide").click();
    h.run();
    assert!(h.state().cards.is_empty());
    assert!(h.state().marked.is_empty());
    let hidden = vec![PathBuf::from("/r/etl-load"), PathBuf::from("/r/etl-store")];
    assert_eq!(h.state().config.hidden, hidden);

    h.state_mut().settings_open = true;
    h.run();
    h.get_by_label("Hidden repositories");
    h.get_by_label("/r/etl-store");
    // Below the bottom of a 800 px screen: clicked through accessibility.
    h.get_all_by_label("Unhide")
        .next()
        .unwrap()
        .click_accesskit();
    h.run();
    assert_eq!(h.state().config.hidden, hidden[1..].to_vec());
    assert_eq!(h.state().cards.len(), 1);
    h.get_by_label("Unhide all").click_accesskit();
    h.run();
    assert!(h.state().config.hidden.is_empty());
    assert_eq!(h.state().cards.len(), 2);
    assert!(h.query_by_label("Hidden repositories").is_none());
}

/// A primary click at `pos` (for places without a widget of their own).
fn click_at(h: &mut Harness<'static, App>, pos: egui::Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
}

/// Empty card space right of the title, left of the × button.
fn card_space(h: &Harness<'static, App>) -> egui::Pos2 {
    let title = h.get_by_label("repo").rect();
    title.right_center() + egui::vec2(60.0, 0.0)
}

#[test]
fn clicking_card_space_toggles_its_mark_but_its_buttons_do_not() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    let space = card_space(&h);
    click_at(&mut h, space);
    assert!(h.state().marked.is_empty());
    click_at(&mut h, space);
    assert!(h.state().marked.contains(&PathBuf::from("/repo")));

    // A card button runs its command and leaves the mark alone.
    h.get_all_by_label("push").last().unwrap().click();
    h.run();
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    assert!(h.state().marked.contains(&PathBuf::from("/repo")));
    assert!(
        backend
            .runs
            .lock()
            .unwrap()
            .contains(&(PathBuf::from("/repo"), vec!["push".to_owned()]))
    );
}

fn copied(h: &Harness<'static, App>) -> Vec<String> {
    h.output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn clicking_a_value_copies_it_and_keeps_the_mark() {
    let mut h = harness(marked_app(Arc::default(), &[]));
    h.run();
    // The path line of `/repo` shows its parent and copies the whole path.
    for (label, copy) in [("repo", "repo"), ("main", "main"), ("/", "/repo")] {
        h.get_by_label(label).click();
        // The click lands on the last of the queued events: read that pass.
        h.step();
        assert_eq!(copied(&h), vec![copy.to_owned()], "{label}");
        assert!(h.state().gui.copy_flash.is_some(), "{label}");
        h.run();
    }
    assert!(h.state().marked.contains(&PathBuf::from("/repo")));
}

#[test]
fn clicking_a_field_name_or_state_marks_the_card_and_copies_nothing() {
    let mut h = harness(marked_app(Arc::default(), &[]));
    h.run();
    let mut marked = true;
    for label in ["branch", "clean", "no upstream", "no tag", "status"] {
        h.get_by_label(label).click();
        h.step();
        assert!(copied(&h).is_empty(), "{label}");
        h.run();
        marked = !marked;
        assert_eq!(
            h.state().marked.contains(&PathBuf::from("/repo")),
            marked,
            "{label}"
        );
    }
    assert!(h.state().gui.copy_flash.is_none());
}

#[test]
fn detached_head_copies_the_sha_only() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = marked_app(backend.clone(), &[]);
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.status.head = crate::domain::status::Head::Detached("1a2b3c4".into());
    // The first refresh must bring the same snapshot.
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    app.cards[0].probe = Some(Ok(snap));
    let mut h = harness(app);
    h.run();
    h.get_by_label("detached @");
    h.get_by_label("1a2b3c4").click();
    h.step();
    assert_eq!(copied(&h), vec!["1a2b3c4".to_owned()]);
}

#[test]
fn fetch_error_is_one_line_and_a_click_copies_all_of_it_and_removes_it() {
    let mut h = harness(marked_app(Arc::default(), &[]));
    h.run();
    // Set after the start, whose first (successful) fetch would clear it.
    settle(&mut h, |a| a.cards[0].snapshot().is_some());
    let long =
        "cannot lock ref 'refs/remotes/origin/some/very/long/branch/name/that/goes/on': exists";
    let output = format!("From x\nerror: {long}\n ! [new branch] a");
    h.state_mut().cards[0].fetch_error = Some(crate::domain::repo::FetchError {
        summary: format!("error: {long}"),
        output: output.clone(),
    });
    h.run();
    let line = h.get_by_label_contains("Error: cannot lock ref");
    let card_right = h.get_by_label("status").rect().left() + 290.0;
    assert!(line.rect().right() <= card_right + 1.0, "{:?}", line.rect());
    assert!(line.rect().height() < 30.0, "{:?}", line.rect());
    line.click();
    h.step();
    assert_eq!(copied(&h), vec![output]);
    h.run();
    assert!(h.state().cards[0].fetch_error.is_none());
    assert!(h.state().marked.contains(&PathBuf::from("/repo")));
}

#[test]
fn a_mark_button_marks_on_a_click_and_the_others_on_a_right_click() {
    let mut app = app_with(Arc::default(), None);
    app.cards = vec![card("/r/a"), card("/r/b")];
    let mut h = harness(app);
    h.run();
    // Mark: all, dirty, behind, ahead; there is no "none" button.
    assert!(h.query_by_label("none").is_none());
    for label in ["all", "dirty", "behind", "ahead"] {
        h.get_by_label(label);
    }
    h.get_by_label("all").click();
    h.run();
    assert_eq!(h.state().marked.len(), 2);
    h.get_by_label("all").click();
    h.run();
    assert_eq!(h.state().marked.len(), 2, "a second click does the same");
    h.get_by_label("all").click_secondary();
    h.run();
    assert!(h.state().marked.is_empty(), "the opposite of all is none");
    // Nothing here is behind: its right click marks every card.
    h.get_by_label("behind").click_secondary();
    h.run();
    assert_eq!(h.state().marked.len(), 2);
    h.get_by_label("behind").click();
    h.run();
    assert!(h.state().marked.is_empty());
    assert_eq!(h.state().status_filter, None, "marking never filters");
}

#[test]
fn a_filter_button_shows_only_its_cards_and_stays_pressed() {
    use crate::ui::app::MarkBy;
    let mut app = app_with(Arc::default(), None);
    app.cards = vec![card("/r/alpha"), card("/r/beta")];
    let mut h = harness(app);
    h.run();
    // Each filter button counts what it would show.
    for label in ["all (2)", "dirty (0)", "behind (0)", "ahead (0)"] {
        h.get_by_label(label);
    }
    assert!(h.query_by_label_contains("showing").is_none());
    h.get_by_label("behind (0)").click();
    h.run();
    assert_eq!(h.state().status_filter, Some(MarkBy::Behind));
    assert!(h.state().marked.is_empty(), "filtering marks nothing here");
    assert!(h.query_by_label("alpha").is_none());
    // Again: it stays.
    h.get_by_label("behind (0)").click();
    h.run();
    assert_eq!(h.state().status_filter, Some(MarkBy::Behind));
    // A mark button leaves the filter alone.
    h.get_by_label("all").click();
    h.run();
    assert_eq!(h.state().status_filter, Some(MarkBy::Behind));
    h.get_by_label("all (2)").click();
    h.run();
    assert_eq!(h.state().status_filter, None);
    h.get_by_label("alpha");
}

#[test]
fn filter_field_hides_cards_and_counts_the_shown_ones() {
    let mut app = app_with(Arc::default(), None);
    app.cards = vec![card("/r/etl-load"), card("/r/web"), card("/r/Etl-store")];
    app.press_mark(crate::ui::app::MarkBy::All, false);
    let mut h = harness(app);
    h.run();
    assert!(
        h.query_by_label("3 of 3").is_none(),
        "no count without text"
    );
    // The field keeps the right end of the toolbar, in the buttons' row.
    // Two text fields exist: the filter on top, the command line at the bottom.
    let field = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .map(|n| n.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    let first = h.get_by_label(" + ").rect();
    assert!(field.right() > 1150.0, "{field:?}");
    assert!(
        (field.top() - first.top()).abs() < 3.0,
        "{field:?} {first:?}"
    );
    h.ctx
        .memory_mut(|m| m.request_focus(crate::ui::view::filter_id()));
    h.run();
    type_text(&mut h, "etl");
    assert_eq!(h.state().filter, "etl");
    h.get_by_label("etl-load");
    h.get_by_label("Etl-store");
    assert!(h.query_by_label("web").is_none());
    h.get_by_label("2 of 3");
    h.get_by_label("2 marked:");

    type_text(&mut h, "x");
    h.get_by_label("No repository matches the filter.");
    h.get_by_label("0 of 3");
    // The command line has nothing to run in.
    assert!(h.state().marked_repos().is_empty());
}

#[test]
fn the_x_in_the_filter_field_empties_it() {
    let mut app = app_with(Arc::default(), None);
    app.cards = vec![card("/r/etl-load"), card("/r/web")];
    let mut h = harness(app);
    h.run();
    assert!(
        h.query_by_label("Clear the filter").is_none(),
        "no x in an empty field"
    );
    h.state_mut().filter = "etl".to_owned();
    h.run();
    assert!(h.query_by_label("web").is_none());
    let field = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .map(|n| n.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    let x = h.get_by_label("Clear the filter").rect();
    assert!(field.contains_rect(x), "{x:?} in {field:?}");
    assert!((field.right() - x.right()).abs() < 1.0, "{x:?} {field:?}");
    // A click of the pointer: the x is hit, not the field below it.
    h.get_by_label("Clear the filter").click();
    h.run();
    assert_eq!(h.state().filter, "");
    h.get_by_label("web");
    assert!(h.query_by_label("Clear the filter").is_none());
}

#[test]
fn sort_button_lists_the_keys_and_a_pick_reorders_the_cards() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = app_with(backend, None);
    app.cards = vec![card("/b/alpha"), card("/a/zeta")];
    let mut h = harness(app);
    h.run();
    let left_of = |h: &Harness<'static, App>, a: &str, b: &str| {
        h.get_by_label(a).rect().left() < h.get_by_label(b).rect().left()
    };
    assert!(left_of(&h, "alpha", "zeta"));
    h.get_by_label("Sort: name").click();
    h.run();
    // Every key is in the list; one click picks any of them.
    for key in crate::domain::board::SortKey::ALL {
        h.get_by_label(key.label());
    }
    h.get_by_label("path").click();
    h.run();
    h.get_by_label("Sort: path");
    assert!(
        h.query_by_label("behind first").is_none(),
        "the list closed"
    );
    assert!(left_of(&h, "zeta", "alpha"));
    h.get_by_label("Sort: path").click();
    h.run();
    h.get_by_label("name").click();
    h.run();
    assert!(left_of(&h, "alpha", "zeta"));
}

/// A harness with one card whose checked-out commit has this subject.
fn commit_card(subject: &str) -> Harness<'static, App> {
    let backend = Arc::new(FakeBackend::default());
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.commit = Some(crate::domain::repo::Commit {
        hash: "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d".into(),
        short: "1a2b3c4".into(),
        subject: subject.into(),
    });
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    let mut app = app_with(backend, None);
    app.cards = vec![card("/r/repo")];
    app.cards[0].probe = Some(Ok(snap));
    let mut h = harness(app);
    h.run();
    h
}

#[test]
fn card_shows_the_commit_on_one_line() {
    let h = commit_card("Fix race in SSE handler");
    h.get_by_label("commit");
    h.get_by_label("1a2b3c4 Fix race in SSE handler");

    let long = "Rewrite the whole thing from scratch, twice, with a very long subject line";
    let h = commit_card(long);
    let line = h.get_by_label_contains("1a2b3c4 Rewrite").rect();
    let card_right = h.get_by_label("status").rect().left() + 290.0;
    assert!(line.right() <= card_right + 1.0, "{line:?}");
    assert!(line.height() < 30.0, "{line:?}");
}

#[test]
fn commit_line_has_one_tooltip_with_the_subject() {
    let long = "Rewrite the whole thing from scratch, twice, with a very long subject line";
    let mut h = commit_card(long);
    h.get_by_label_contains("1a2b3c4 Rewrite").hover();
    // Tooltips come up after the pointer has rested.
    for _ in 0..8 {
        h.step();
    }
    // The line itself and one tooltip; a cut-off label would bring a second.
    assert_eq!(
        h.get_all_by_label_contains("with a very long subject line")
            .count(),
        2
    );
    h.get_by_label(long);
}

#[test]
fn clicking_the_commit_line_copies_the_full_hash() {
    let mut h = commit_card("Fix race in SSE handler");
    h.get_by_label("1a2b3c4 Fix race in SSE handler").click();
    h.step();
    assert_eq!(
        copied(&h),
        vec!["1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d".to_owned()]
    );
    h.run();
    assert!(
        h.state().marked.is_empty(),
        "the click does not mark the card"
    );
}

#[test]
fn output_button_folds_the_panel_away_and_marks_unseen_results() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = harness(marked_app(backend, &[]));
    h.run();
    h.get_by_label("Clear");
    // The panel's heading reads "Output" too; the button is the lower one.
    let toggle = |h: &Harness<'static, App>| {
        h.get_all_by_label("Output")
            .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .unwrap()
            .click();
    };
    toggle(&h);
    h.run();
    assert!(h.state().config.output_hidden);
    assert!(h.query_by_label("Clear").is_none(), "the panel is gone");

    // A command leaves the panel hidden; the button tells its result.
    h.state_mut().start_run("status", vec!["/repo".into()]);
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    h.run();
    assert!(h.state().config.output_hidden);
    assert_eq!(h.state().unseen_outcome(), Some(Some(true)));
    let mark = format!("Output {}", crate::ui::view::OUTPUT_MARK);
    h.get_by_label(&mark).click();
    h.run();
    h.get_by_label("Clear");
    // Shown once, the result is no news when the panel is hidden again.
    toggle(&h);
    h.run();
    assert_eq!(h.state().unseen_outcome(), None);
    h.get_by_label("Output");
}

#[test]
fn open_in_editor_buttons_hand_the_output_to_the_desktop() {
    let desktop = Arc::new(crate::ui::app::tests::FakeDesktop::default());
    let backend = Arc::new(FakeBackend::default());
    *backend.snapshot.lock().unwrap() =
        Some(snapshot(Counts::default(), Upstream::None, &["main"]));
    let mut app = crate::ui::app::tests::app_on(backend, desktop.clone(), None);
    app.cards = vec![card("/r/one"), card("/r/two")];
    let mut h = harness(app);
    h.run();
    h.state_mut()
        .start_run("status", vec!["/r/one".into(), "/r/two".into()]);
    settle(&mut h, |a| a.log.last().unwrap().outcome().is_some());
    h.run();
    // One button for the command, one per repository.
    let buttons: Vec<_> = h.get_all_by_label("Open in editor").collect();
    assert_eq!(buttons.len(), 3);
    for button in buttons {
        button.click();
    }
    h.run();
    let scratch = h.state().scratch.clone();
    assert_eq!(
        desktop.files.lock().unwrap().clone(),
        ["output-0.txt", "output-0-one.txt", "output-0-two.txt"].map(|f| scratch.join(f))
    );
}

#[test]
fn terminal_button_opens_a_terminal_in_the_repository() {
    let desktop = Arc::new(crate::ui::app::tests::FakeDesktop::default());
    let backend = Arc::new(FakeBackend::default());
    *backend.snapshot.lock().unwrap() =
        Some(snapshot(Counts::default(), Upstream::None, &["main"]));
    let mut app = crate::ui::app::tests::app_on(backend.clone(), desktop.clone(), None);
    app.cards = vec![card("/r/one")];
    app.config.terminal = "foot".into();
    let mut h = harness(app);
    h.run();
    h.get_by_label(crate::ui::view::TERMINAL_LABEL).click();
    h.run();
    assert_eq!(
        desktop.terminals.lock().unwrap().clone(),
        vec![(PathBuf::from("/r/one"), "foot".to_owned())]
    );
    assert!(h.state().marked.is_empty(), "the button does not mark");

    // A folder that is gone gets no terminal.
    h.state_mut().cards[0].probe = Some(Err(crate::domain::repo::ProbeError::PathMissing));
    h.run();
    h.get_by_label(crate::ui::view::TERMINAL_LABEL).click();
    h.run();
    assert_eq!(desktop.terminals.lock().unwrap().len(), 1);
}

#[test]
fn right_click_on_the_branch_switches_this_repository() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    h.get_by_label("main").click_secondary();
    h.run();
    h.get_by_label("Switch to");
    h.get_by_label("Create new branch");
    // Newest first: the snapshot lists main, feature-a, feature-b oldest first.
    let top = |h: &Harness<'static, App>, label: &str| h.get_by_label(label).rect().top();
    assert!(top(&h, "feature-b") < top(&h, "feature-a"));

    // A click into a field of the menu leaves it open.
    let mut fields: Vec<_> = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .map(|n| n.rect())
        .collect();
    fields.sort_by(|a, b| a.top().total_cmp(&b.top()));
    assert_eq!(
        fields.len(),
        4,
        "board filter, menu filter, new branch, command line"
    );
    click_at(&mut h, fields[1].center());
    type_text(&mut h, "-a");
    h.get_by_label("Switch to");
    assert!(h.query_by_label("feature-b").is_none(), "filtered out");
    h.get_by_label("feature-a").click();
    h.run();
    assert!(h.query_by_label("Switch to").is_none(), "the menu closed");
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    let switched = (
        PathBuf::from("/repo"),
        vec!["switch".to_owned(), "feature-a".to_owned()],
    );
    assert_eq!(backend.runs.lock().unwrap().last(), Some(&switched));
    assert!(h.state().marked.contains(&PathBuf::from("/repo")));
}

#[test]
fn branch_menu_creates_a_new_branch() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    h.get_by_label("main").click_secondary();
    h.run();
    let mut fields: Vec<_> = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .map(|n| n.rect())
        .collect();
    fields.sort_by(|a, b| a.top().total_cmp(&b.top()));
    click_at(&mut h, fields[2].center());
    type_text(&mut h, "fix/it");
    // The filter of the list is not what names the new branch.
    h.get_by_label("feature-a");
    h.get_by_label("Create").click();
    h.run();
    assert!(h.query_by_label("Switch to").is_none(), "the menu closed");
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    let created = (
        PathBuf::from("/repo"),
        vec!["switch".to_owned(), "-c".to_owned(), "fix/it".to_owned()],
    );
    assert_eq!(backend.runs.lock().unwrap().last(), Some(&created));

    // Opened again, the fields are empty.
    h.get_by_label("main").click_secondary();
    h.run();
    h.get_by_label("feature-b");
    h.get_by_label("Create").click();
    h.run();
    assert_eq!(
        backend.runs.lock().unwrap().last(),
        Some(&created),
        "a blank name creates nothing"
    );
}

/// Tags `old`, `v2`, `v1` made in that order on a card that shows `shown`.
fn tagged_card(backend: &Arc<FakeBackend>, shown: &[&str]) -> Harness<'static, App> {
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.tags = shown.iter().map(|t| t.to_string()).collect();
    snap.dated.tags = ["old", "v2", "v1"]
        .iter()
        .zip(0..)
        .map(|(name, date)| crate::domain::repo::DatedRef {
            name: name.to_string(),
            commit: String::new(),
            date,
        })
        .collect();
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    let mut app = app_with(backend.clone(), None);
    app.cards = vec![card("/r/repo")];
    app.cards[0].probe = Some(Ok(snap));
    let mut h = harness(app);
    h.run();
    h
}

#[test]
fn right_click_on_the_tag_line_switches_to_a_tag() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = tagged_card(&backend, &["v2"]);
    h.get_by_label("v2").click_secondary();
    h.run();
    h.get_by_label("Switch to");
    assert!(h.query_by_label("Create new branch").is_none());
    // The tag made last is on top; the card's own v2 is the upper of the two.
    let top = |h: &Harness<'static, App>, label: &str| {
        h.get_all_by_label(label)
            .map(|n| n.rect().top())
            .fold(f32::MIN, f32::max)
    };
    assert!(top(&h, "v1") < top(&h, "v2"));
    assert!(top(&h, "v2") < top(&h, "old"));
    h.get_by_label("old").click();
    h.run();
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    let args = ["switch", "--detach", "old"].map(str::to_owned).to_vec();
    assert_eq!(
        backend.runs.lock().unwrap().last(),
        Some(&(PathBuf::from("/r/repo"), args))
    );
}

#[test]
fn no_tag_has_the_menu_too_and_a_click_on_it_still_marks_the_card() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = tagged_card(&backend, &[]);
    h.get_by_label("no tag").click();
    h.run();
    assert!(h.state().marked.contains(&PathBuf::from("/r/repo")));
    h.get_by_label("no tag").click_secondary();
    h.run();
    h.get_by_label("Switch to");
    h.get_by_label("v1");

    // A repository without any tag has nothing to pick.
    let backend = Arc::new(FakeBackend::default());
    let mut h = tagged_card(&backend, &[]);
    h.state_mut().cards[0].probe = Some(Ok(snapshot(Counts::default(), Upstream::None, &["main"])));
    *backend.snapshot.lock().unwrap() =
        Some(snapshot(Counts::default(), Upstream::None, &["main"]));
    h.run();
    h.get_by_label("no tag").click_secondary();
    h.run();
    h.get_by_label("no tags");
    assert!(
        backend
            .runs
            .lock()
            .unwrap()
            .iter()
            .all(|r| r.1[0] != "switch")
    );
}

/// Whether one of egui's bundled fonts draws `c`. `Fonts::has_glyph` cannot
/// tell: it calls every glyph of the font that holds the replacement glyph
/// missing, and that font holds most emojis.
fn bundled_fonts_draw(c: char) -> bool {
    use epaint_default_fonts::{EMOJI_ICON, HACK_REGULAR, NOTO_EMOJI_REGULAR, UBUNTU_LIGHT};
    [UBUNTU_LIGHT, NOTO_EMOJI_REGULAR, EMOJI_ICON, HACK_REGULAR]
        .into_iter()
        .any(|font| {
            ttf_parser::Face::parse(font, 0)
                .unwrap()
                .glyph_index(c)
                .is_some()
        })
}

#[test]
fn every_favorite_emoji_has_a_glyph() {
    let missing: Vec<&str> = crate::domain::favorites::EMOJIS
        .into_iter()
        .filter(|e| !e.chars().all(bundled_fonts_draw))
        .collect();
    assert!(missing.is_empty(), "no glyph for {missing:?}");
    assert!(!bundled_fonts_draw('\u{10ffff}'));
}

/// The toolbar button of the favorite with this label: the topmost node
/// that carries it (the cards' chips carry it too).
fn favorite_button<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(label)
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap()
}

/// A chip of that favorite on a card: the lowest node with the label.
fn favorite_chip<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(label)
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap()
}

/// Three cards, the two `etl` ones marked.
fn favorites_app() -> Harness<'static, App> {
    let backend = Arc::new(FakeBackend::default());
    *backend.snapshot.lock().unwrap() =
        Some(snapshot(Counts::default(), Upstream::None, &["main"]));
    let mut app = app_with(backend, None);
    app.cards = vec![card("/r/etl-load"), card("/r/etl-store"), card("/r/web")];
    app.marked.insert("/r/etl-load".into());
    app.marked.insert("/r/etl-store".into());
    let mut h = harness(app);
    h.run();
    h
}

#[test]
fn favorite_is_made_from_the_marked_cards_and_its_button_filters_the_board() {
    let mut h = favorites_app();
    // A right click on a marked card is about all marked cards.
    h.get_by_label("etl-load").click_secondary();
    h.run();
    h.get_by_label("2 repositories");
    h.get_by_label("New favorite\u{2026}").click();
    h.run();
    h.get_by_label("New favorite");
    h.get_by_label("with 2 repositories");
    h.ctx
        .memory_mut(|m| m.request_focus(crate::ui::view::favorite_name_id()));
    h.run();
    type_text(&mut h, "ETL");
    h.get_by_label("teal").click();
    h.run();
    let rocket = crate::domain::favorites::EMOJIS[3];
    h.get_by_label(rocket).click();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert!(h.state().favorite_dialog.is_none());
    let favorite = h.state().config.favorites[0].clone();
    assert_eq!(favorite.name, "ETL");
    assert_eq!(favorite.color, "teal");
    assert_eq!(favorite.emoji.as_deref(), Some(rocket));
    assert_eq!(
        favorite.repos,
        vec![PathBuf::from("/r/etl-load"), PathBuf::from("/r/etl-store")]
    );
    // The favorite has its toolbar button, and both cards carry its chip;
    // the emoji stands nowhere on its own.
    let button = format!("{rocket} ETL");
    assert_eq!(h.get_all_by_label(&button).count(), 3);
    assert!(h.query_by_label(rocket).is_none());
    let chip_top = favorite_chip(&h, &button).rect().top();
    let name_bottom = h.get_by_label("etl-store").rect().bottom();
    assert!(chip_top >= name_bottom - 1.0, "the chip is under the name");
    favorite_button(&h, &button).click();
    h.run();
    assert_eq!(h.state().active_favorite, Some(0));
    assert!(h.query_by_label("web").is_none());
    h.get_by_label("etl-load");
    // A chip does what the toolbar button does.
    favorite_chip(&h, &button).click();
    h.run();
    assert_eq!(h.state().active_favorite, None);
    h.get_by_label("web");
    assert!(
        h.state().marked.contains(&PathBuf::from("/r/etl-store")),
        "no mark flipped"
    );

    // A right click on a chip is a right click on its card.
    favorite_chip(&h, &button).click_secondary();
    h.run();
    h.get_by_label("2 repositories");
    h.get_by_label(&format!("Remove from {button}"));
}

#[test]
fn right_click_menus_change_and_delete_a_favorite() {
    let mut h = favorites_app();
    h.state_mut().new_favorite(vec![]);
    h.state_mut().favorite_dialog.as_mut().unwrap().draft.name = "Front".into();
    h.state_mut().save_favorite();
    h.run();

    // An unmarked card: the menu is about that card alone.
    h.get_by_label("web").click_secondary();
    h.run();
    assert!(h.query_by_label("Remove from Front").is_none());
    h.get_by_label("Add to Front").click();
    h.run();
    assert_eq!(
        h.state().config.favorites[0].repos,
        vec![PathBuf::from("/r/web")]
    );
    h.get_by_label("web").click_secondary();
    h.run();
    h.get_by_label("Remove from Front").click();
    h.run();
    assert!(h.state().config.favorites[0].repos.is_empty());

    // The favorite's own menu takes the marked cards and edits it.
    favorite_button(&h, "Front").click_secondary();
    h.run();
    h.get_by_label("Add marked (2)").click();
    h.run();
    assert_eq!(h.state().config.favorites[0].repos.len(), 2);
    favorite_button(&h, "Front").click_secondary();
    h.run();
    h.get_by_label("Remove marked (2)").click();
    h.run();
    assert!(h.state().config.favorites[0].repos.is_empty());
    favorite_button(&h, "Front").click_secondary();
    h.run();
    h.get_by_label("Edit\u{2026}").click();
    h.run();
    h.get_by_label("Edit favorite");
    h.get_by_label("pink").click();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert_eq!(h.state().config.favorites[0].color, "pink");

    favorite_button(&h, "Front").click_secondary();
    h.run();
    h.get_by_label("Delete").click();
    h.run();
    assert!(h.state().config.favorites.is_empty());
    assert!(
        h.query_by_label("Front").is_none(),
        "the favorites line is gone"
    );
    assert_eq!(h.state().cards.len(), 3, "the repositories stay");
}

#[test]
fn right_click_on_the_branch_opens_the_branch_menu_not_the_cards() {
    let mut h = favorites_app();
    h.get_all_by_label("main").next().unwrap().click_secondary();
    h.run();
    h.get_by_label("Switch to");
    assert!(h.query_by_label("New favorite\u{2026}").is_none());
}

/// One marked card whose repository view has two files, a commit and two
/// branches.
fn repo_view_app() -> Harness<'static, App> {
    use crate::domain::details::{BranchEntry, ChangeKind, Details, FileChange, parse_log};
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
                path: "src/old.rs".into(),
                kind: ChangeKind::Deleted,
            },
            FileChange {
                path: "notes.txt".into(),
                kind: ChangeKind::Added,
            },
        ],
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\n",
        ),
        branches: vec![
            BranchEntry {
                name: "main".into(),
                current: true,
            },
            BranchEntry {
                name: "side-branch".into(),
                current: false,
            },
        ],
    });
    // main: tip, two plain commits, base; side-branch: one commit on base.
    use crate::domain::graph::{GraphCommit, GraphData, GraphRef, RefKind};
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
    // Frames close enough together for two clicks to be a double click.
    *backend.branches.lock().unwrap() = Some(crate::app::tests::branches_data());
    *backend.remote_tags.lock().unwrap() = Some(crate::app::tests::remote_tags());
    let mut h = harness_stepping(marked_app(backend, &[]), 0.05);
    h.run();
    h
}

#[test]
fn double_click_opens_the_repository_view_and_leaves_the_mark() {
    let mut h = repo_view_app();
    // The files of a commit by their whole paths.
    h.state_mut().config.file_tree = false;
    let space = card_space(&h);
    h.event(egui::Event::PointerMoved(space));
    // Two clicks, one frame apart: within the time of a double click.
    for click in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: space,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        h.step();
        let marked = h.state().marked.contains(&PathBuf::from("/repo"));
        assert_eq!(marked, click == 1, "each click flips the mark");
    }
    h.run();
    assert_eq!(
        h.state().repo_view.as_ref().unwrap().repo,
        PathBuf::from("/repo")
    );
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.run();
    // A clean repository opens on its branches.
    use crate::domain::details::RepoTab;
    let tab = |h: &Harness<'static, App>| h.state().repo_view.as_ref().unwrap().tab;
    assert_eq!(tab(&h), RepoTab::Branches);
    h.state_mut().switch_repo_tab(RepoTab::Commits);
    h.run();
    h.get_by_label("Pick a commit to see it.");
    assert!(h.query_by_label("Changed files (2)").is_none());
    // A row: initials, short hash, title; the age stands at the right.
    h.get_by_label("AL aaaabbb Fix the thing").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
    h.run();
    // The header of the commit: hash, names on it, author, date, message.
    h.get_by_label("aaaabbbb");
    h.get_by_label(" main ");
    h.get_by_label(" v9 ");
    h.get_by_label("<ada@example.org>");
    h.get_by_label("2026-11-12 20:03");
    h.get_by_label("Fix the thing\n\nBecause it was broken.");
    // A click on a value of the header copies it, as on a card.
    for (label, copy) in [
        ("aaaabbbb", "aaaabbbb"),
        (" main ", "main"),
        (" v9 ", "v9"),
        ("Ada Lovelace", "Ada Lovelace"),
        ("<ada@example.org>", "ada@example.org"),
        ("2026-11-12 20:03", "2026-11-12 20:03"),
    ] {
        h.get_by_label(label).click();
        h.step();
        assert_eq!(copied(&h), vec![copy.to_owned()], "{label}");
        assert!(h.state().gui.copy_flash.is_some(), "{label}");
        // Off the value again: a resting pointer would show its tooltip.
        h.event(egui::Event::PointerGone);
        // Until "Copied" has faded.
        for _ in 0..5 {
            h.step();
        }
    }
    // The message is for marking: a click on it copies nothing.
    h.get_by_label("Fix the thing\n\nBecause it was broken.")
        .click();
    h.step();
    assert!(copied(&h).is_empty());
    h.event(egui::Event::PointerGone);
    h.run();
    // Its parent is one click away, marked in the list, and Back returns
    // from it.
    if let Some(Ok(details)) = &mut h.state_mut().repo_view.as_mut().unwrap().details {
        details.commits.extend(crate::domain::details::parse_log(
            "bbbbcccc\tbbbbccc\tGrace Hopper\t1600000000\t2020-09-13 12:26\t\tBase\t\n",
        ));
    }
    h.run();
    h.get_by_label("parent");
    h.get_by_label("bbbbcccc").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
    h.run();
    assert_eq!(
        h.state().repo_view.as_ref().unwrap().selected,
        Some(crate::domain::details::DiffTarget::Commit(
            "bbbbcccc".into()
        ))
    );
    assert_eq!(tab(&h), RepoTab::Commits);
    assert!(
        h.state().repo_view.as_ref().unwrap().reveal.is_none(),
        "the list took the mark"
    );
    h.get_by_label("committed by Grace Hopper <grace@example.org>");
    h.event(egui::Event::PointerGone);
    h.get_by_label("Back").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
    h.event(egui::Event::PointerGone);
    h.run();
    assert!(h.query_by_label_contains("committed by").is_none());
    // Its files, folded; a click unfolds the diff of one in place.
    h.get_by_label("2 files changed");
    // The lines added and taken away, in all and for each file.
    let minus = crate::ui::repo_view::MINUS;
    h.get_by_label("+15");
    h.get_by_label("+12");
    h.get_by_label("+3");
    assert_eq!(h.get_all_by_label(&format!("{minus}1")).count(), 2);
    h.get_by_label(&format!("{minus}0"));
    assert!(bundled_fonts_draw(minus));
    // The author committed it: no committer is named.
    assert!(h.query_by_label_contains("committed by").is_none());
    h.get_by_label("A docs/new.md");
    assert!(h.query_by_label("+after in src/main.rs").is_none());
    h.get_by_label("M src/main.rs").click();
    h.run();
    settle(&mut h, |a| {
        let view = a.repo_view.as_ref().unwrap();
        matches!(view.unfolded.get("src/main.rs"), Some(Some(_)))
    });
    h.run();
    h.get_by_label("+after in src/main.rs");
    h.get_by_label("-before");
    h.get_by_label("A docs/new.md");
    h.get_by_label("<ada@example.org>");
    h.get_by_label("M src/main.rs").click();
    h.run();
    assert!(h.query_by_label("+after in src/main.rs").is_none());

    // The Files tab has the changed files; a file shows its diff.
    h.get_by_label("Files").click();
    h.run();
    assert_eq!(tab(&h), RepoTab::Files);
    h.get_by_label("Changed files (4)");
    h.get_by_label("Pick a file to see its changes.");
    assert!(h.query_by_label("AL aaaabbb Fix the thing").is_none());
    // The Files tab as a tree again.
    h.state_mut().toggle_file_tree();
    h.run();
    // A tree: folders first, a chain of single folders as one row, every
    // file with the letter of its change.
    h.get_by_label("src/");
    h.get_by_label("ui/deep/");
    h.get_by_label(" A new.rs");
    h.get_by_label(" D old.rs");
    h.get_by_label(" A notes.txt");
    // A click on a folder's name does not fold it; a double click folds
    // away what is in it, and unfolds again.
    h.get_by_label("ui/deep/").click();
    h.run();
    h.get_by_label(" A new.rs");
    double_click(&mut h, "ui/deep/");
    assert!(h.query_by_label(" A new.rs").is_none());
    h.get_by_label(" M main.rs");
    double_click(&mut h, "src/");
    assert!(h.query_by_label(" M main.rs").is_none());
    assert!(h.query_by_label("ui/deep/").is_none());
    h.get_by_label(" A notes.txt");
    double_click(&mut h, "src/");
    double_click(&mut h, "ui/deep/");
    let pick = |h: &mut Harness<'static, App>, label: &str| {
        h.get_by_label(label).click();
        h.run();
        settle(h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
        h.run();
    };
    // Every file shows git's diff, under the section it is in
    // ([mgit-1091](https://github.com/paxel/multigit/issues/176)).
    pick(&mut h, " A new.rs");
    h.get_by_label("added");
    h.get_by_label("src/ui/deep/new.rs");
    h.get_by_label("Unstaged");
    h.get_by_label("+fresh line");
    pick(&mut h, " D old.rs");
    h.get_by_label("deleted");
    h.get_by_label("-gone line");
    pick(&mut h, " M main.rs");
    h.get_by_label("modified");
    h.get_by_label("+++ b/src/main.rs");
    h.get_by_label("+new");

    // The Graph tab has the branches.
    h.get_by_label("Graph").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().graph.is_some());
    h.run();
    h.get_by_label(" side-branch ");

    // Back goes to the file, on through the files picked before it to the
    // Files tab without a pick, then to the commit; Forward returns.
    h.get_by_label("Back").click();
    h.run();
    assert_eq!(tab(&h), RepoTab::Files);
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
    h.run();
    h.get_by_label("+new");
    for _ in 0..3 {
        h.get_by_label("Back").click();
        h.run();
    }
    h.get_by_label("Pick a file to see its changes.");
    h.get_by_label("Back").click();
    h.run();
    assert_eq!(tab(&h), RepoTab::Commits);
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
    h.run();
    h.get_by_label("2 files changed");
    h.get_by_label("Forward").click();
    h.run();
    assert_eq!(tab(&h), RepoTab::Files);

    // The board is out of reach while the view is open; Esc returns to it.
    key(&mut h, Key::Escape);
    assert!(h.state().repo_view.is_none());
    assert!(h.query_by_label("Commits").is_none());
}

/// Hand `events` to the app as the window does, through its input filter,
/// and run a frame.
fn send(h: &mut Harness<'static, App>, events: Vec<egui::Event>) {
    let mut raw = egui::RawInput {
        events,
        ..Default::default()
    };
    let ctx = h.ctx.clone();
    h.state_mut().filter_input(&ctx, &mut raw);
    for event in raw.events {
        h.event(event);
    }
    h.step();
}

fn pointer_button(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A click of `button` at `pos`, through the input filter.
fn filtered_click(h: &mut Harness<'static, App>, pos: egui::Pos2, button: egui::PointerButton) {
    send(h, vec![egui::Event::PointerMoved(pos)]);
    send(h, vec![pointer_button(pos, button, true)]);
    send(h, vec![pointer_button(pos, button, false)]);
}

/// Whether a text is marked.
fn text_is_marked(h: &Harness<'static, App>) -> bool {
    h.ctx
        .plugin::<egui::text_selection::LabelSelectionState>()
        .lock()
        .has_selection()
}

/// Where the open text menu drew `Copy` and `Copy all`.
fn text_menu_entries(h: &Harness<'static, App>) -> (egui::Pos2, egui::Pos2) {
    let menu = h.state().gui.text_menu.as_ref().expect("no menu is open");
    let [_, copy, all] = menu.drawn.expect("the menu was not drawn");
    (copy.center(), all.center())
}

#[test]
fn right_click_on_text_of_the_repository_view_copies_the_marked_text_or_all_of_it() {
    use crate::ui::text_menu::TextOf;
    use egui::PointerButton::{Primary, Secondary};
    let mut h = repo_view_app();
    // The files of a commit by their whole paths.
    h.state_mut().config.file_tree = false;
    h.run();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.state_mut()
        .switch_repo_tab(crate::domain::details::RepoTab::Commits);
    h.run();
    h.get_by_label("AL aaaabbb Fix the thing").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
    h.event(egui::Event::PointerGone);
    h.run();
    let message = "Fix the thing\n\nBecause it was broken.";
    let text = h.get_by_label(message).rect();

    // Mark the first line of the message by dragging over it.
    let from = text.left_top() + egui::vec2(0.5, 6.0);
    let to = egui::pos2(text.right() - 1.0, from.y);
    send(&mut h, vec![egui::Event::PointerMoved(from)]);
    send(&mut h, vec![pointer_button(from, Primary, true)]);
    send(&mut h, vec![egui::Event::PointerMoved(to)]);
    send(&mut h, vec![pointer_button(to, Primary, false)]);
    assert!(text_is_marked(&h));
    assert!(h.state().gui.text_menu.is_none());
    // The release copies what the drag marked, and `y` copies it again
    // ([mgit-1097](https://github.com/paxel/multigit/issues/182)).
    assert_eq!(copied(&h), vec!["Fix the thing".to_owned()]);
    send(&mut h, vec![enter_or_esc(Key::Y)]);
    assert_eq!(copied(&h), vec!["Fix the thing".to_owned()]);
    assert!(text_is_marked(&h));

    // A right click on it opens the menu, and the text stays marked.
    let on_text = text.left_top() + egui::vec2(20.0, 6.0);
    filtered_click(&mut h, on_text, Secondary);
    h.step();
    assert!(text_is_marked(&h), "the right click took the selection");
    assert_eq!(
        h.state().gui.text_menu.as_ref().unwrap().text,
        TextOf::Message
    );
    h.get_by_label("Copy");
    h.get_by_label("Copy all");

    // Copy: what is marked, and it stays marked.
    let (copy, _) = text_menu_entries(&h);
    send(&mut h, vec![egui::Event::PointerMoved(copy)]);
    send(&mut h, vec![pointer_button(copy, Primary, true)]);
    assert_eq!(copied(&h), vec!["Fix the thing".to_owned()]);
    assert!(h.state().gui.text_menu.is_none(), "the menu closed");
    send(&mut h, vec![pointer_button(copy, Primary, false)]);
    assert!(text_is_marked(&h), "the click on Copy took the selection");
    assert!(h.query_by_label("Copy all").is_none());

    // Copy all: the whole message.
    filtered_click(&mut h, on_text, Secondary);
    h.step();
    let (_, all) = text_menu_entries(&h);
    send(&mut h, vec![egui::Event::PointerMoved(all)]);
    send(&mut h, vec![pointer_button(all, Primary, true)]);
    assert_eq!(copied(&h), vec![message.to_owned()]);
    send(&mut h, vec![pointer_button(all, Primary, false)]);
    for _ in 0..5 {
        h.step();
    }

    // Under the header: the files of the commit with what is unfolded.
    let file = h.get_by_label("A docs/new.md").rect().center();
    filtered_click(&mut h, file, Secondary);
    h.step();
    assert_eq!(h.state().gui.text_menu.as_ref().unwrap().text, TextOf::Pane);
    let (_, all) = text_menu_entries(&h);
    send(&mut h, vec![egui::Event::PointerMoved(all)]);
    send(&mut h, vec![pointer_button(all, Primary, true)]);
    assert_eq!(copied(&h), vec!["M src/main.rs\nA docs/new.md".to_owned()]);
    send(&mut h, vec![pointer_button(all, Primary, false)]);

    // Esc closes the menu, not the view; a click elsewhere closes it too.
    filtered_click(&mut h, on_text, Secondary);
    assert!(h.state().gui.text_menu.is_some());
    send(&mut h, vec![enter_or_esc(Key::Escape)]);
    assert!(h.state().gui.text_menu.is_none());
    assert!(h.state().repo_view.is_some());
    filtered_click(&mut h, on_text, Secondary);
    h.step();
    let row = h.get_by_label("AL aaaabbb Fix the thing").rect().center();
    filtered_click(&mut h, row, Primary);
    assert!(h.state().gui.text_menu.is_none());
    // With nothing marked `y` copies the whole pane.
    assert!(!text_is_marked(&h));
    send(&mut h, vec![enter_or_esc(Key::Y)]);
    assert_eq!(copied(&h), vec!["M src/main.rs\nA docs/new.md".to_owned()]);
    // The list on the left is no text to copy: no menu there.
    filtered_click(&mut h, row, Secondary);
    assert!(h.state().gui.text_menu.is_none());
}

fn enter_or_esc(key: Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn right_click_on_the_output_of_a_command_copies_all_of_it() {
    use crate::ui::text_menu::TextOf;
    use egui::PointerButton::{Primary, Secondary};
    let mut h = harness(marked_app(Arc::default(), &[]));
    h.run();
    h.state_mut().start_run("status", vec!["/repo".into()]);
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    h.run();
    let output = h.get_by_label("ran status").rect().center();
    filtered_click(&mut h, output, Secondary);
    h.step();
    assert!(matches!(
        h.state().gui.text_menu.as_ref().unwrap().text,
        TextOf::Output(_, ref repo) if repo == &PathBuf::from("/repo")
    ));
    // Nothing is marked: only Copy all does something.
    let (copy, all) = text_menu_entries(&h);
    send(&mut h, vec![egui::Event::PointerMoved(copy)]);
    send(&mut h, vec![pointer_button(copy, Primary, true)]);
    assert!(copied(&h).is_empty());
    assert!(h.state().gui.text_menu.is_some());
    send(&mut h, vec![pointer_button(copy, Primary, false)]);
    send(&mut h, vec![egui::Event::PointerMoved(all)]);
    send(&mut h, vec![pointer_button(all, Primary, true)]);
    assert_eq!(copied(&h), vec!["ran status".to_owned()]);
    assert!(h.state().gui.text_menu.is_none());
    send(&mut h, vec![pointer_button(all, Primary, false)]);

    // A right click on a card is the card's own menu, as before.
    let card = card_space(&h);
    filtered_click(&mut h, card, Secondary);
    assert!(h.state().gui.text_menu.is_none());
}

#[test]
fn open_in_the_card_menu_and_the_buttons_of_the_view() {
    let mut h = repo_view_app();
    h.get_by_label("repo").click_secondary();
    h.run();
    h.get_by_label("Open").click();
    h.run();
    settle(&mut h, |a| {
        a.repo_view.as_ref().is_some_and(|v| v.details.is_some())
    });
    h.run();
    h.get_by_label("Files").click();
    h.run();
    h.get_by_label(" A notes.txt");
    h.get_by_label("Refresh").click();
    h.run();
    assert!(h.state().repo_view.is_some());
    h.get_by_label("Close").click();
    h.run();
    assert!(h.state().repo_view.is_none());
}

#[test]
fn the_graph_tab_keeps_its_width_while_the_graph_is_still_loading() {
    let mut h = repo_view_app();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.run();
    h.get_by_label("Graph").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().graph.is_some());
    // As on a slow machine: the tab is drawn for the first time before the
    // graph is read, with nothing in it but "loading".
    let graph = h.state_mut().repo_view.as_mut().unwrap().graph.take();
    h.ctx.memory_mut(|memory| *memory = egui::Memory::default());
    // Steps, not `run`: with its memory gone egui repaints for a while.
    h.run_steps(4);
    h.get_by_label("loading");
    let pane = h.get_by_label("Pick a commit to see it.").rect();
    assert!(pane.left() > 650.0 && pane.left() < 800.0, "{pane:?}");
    // Then the graph comes, and the width is what it was.
    h.state_mut().repo_view.as_mut().unwrap().graph = graph;
    h.run_steps(4);
    h.get_by_label("All branches");
    let pane = h.get_by_label("Pick a commit to see it.").rect();
    assert!(pane.left() > 650.0 && pane.left() < 800.0, "{pane:?}");
}

#[test]
fn the_graph_tab_draws_named_commits_folds_plain_runs_and_picks_a_commit() {
    let mut h = repo_view_app();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.run();
    h.get_by_label("Graph").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().graph.is_some());
    h.run();
    h.get_by_label("All branches");
    // The graph has most of the width: the right pane starts past the middle.
    let pane = h.get_by_label("Pick a commit to see it.").rect();
    assert!(pane.left() > 650.0 && pane.left() < 800.0, "{pane:?}");
    // A local branch and its remote branch on one commit share a label.
    h.get_by_label(" main = origin ");
    assert!(h.query_by_label(" origin/main ").is_none());
    h.get_by_label(" side-branch ");
    h.get_by_label(" v1 ");
    h.get_by_label("Tip of main");
    h.get_by_label("Work on the side");
    h.get_by_label("Where they part");
    // The two plain commits between the tip and the fork are one row.
    assert!(h.query_by_label("Plain one").is_none());
    h.get_by_label("2 commits").click();
    h.run();
    h.get_by_label("Plain one");
    h.get_by_label("Plain two");
    assert!(h.query_by_label("2 commits").is_none());

    // A tagged commit's menu offers its tag.
    h.get_by_label("Where they part").click_secondary();
    h.run();
    h.get_by_label("Delete tag v1\u{2026}");

    // A commit of the graph shows on the right like one of the list.
    h.get_by_label("Work on the side").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
    h.run();
    h.get_by_label("2 files changed");
    h.get_by_label("<ada@example.org>");

    // Old remote branches are left out behind a line that shows them.
    assert!(h.query_by_label(" origin/ancient ").is_none());
    h.get_by_label("2 old remote branches hidden").click();
    h.run();
    settle(&mut h, |a| {
        let view = a.repo_view.as_ref().unwrap();
        matches!(&view.graph, Some(Ok(graph)) if graph.refs.len() == 5)
    });
    h.run();
    h.get_by_label(" origin/ancient ");
    assert!(h.query_by_label("2 old remote branches hidden").is_none());
    // The pick is still there, and Back leaves the graph.
    h.get_by_label("2 files changed");
    h.get_by_label("Back").click();
    h.run();
    h.get_by_label("Back").click();
    h.run();
    assert!(h.query_by_label("All branches").is_none());
}

#[test]
fn the_graph_rows_touch_and_are_as_far_apart_as_the_rows_of_the_commit_list() {
    let mut h = repo_view_app();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.run();
    h.get_by_label("Graph").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().graph.is_some());
    h.run();
    h.get_by_label("2 commits").click();
    h.run();
    // A row of the commit list and the space below it.
    let style = h.ctx.global_style();
    let pitch = style.spacing.interact_size.y + style.spacing.item_spacing.y;
    // Each row is that high, which is the height its lines are drawn over,
    // so the lines of a row end where those of the next begin.
    let middles: Vec<f32> = ["Tip of main", "Plain one", "Plain two", "Work on the side"]
        .iter()
        .map(|title| h.get_by_label(title).rect().center().y)
        .collect();
    for pair in middles.windows(2) {
        let apart = pair[1] - pair[0];
        assert!((apart - pitch).abs() < 0.5, "{apart} is not {pitch}");
    }
}

#[test]
fn the_commit_list_reads_its_next_page_when_its_end_comes_into_view() {
    use crate::domain::details::Details;
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details::default());
    // A history of 130 commits: the first page holds 100.
    *backend.log_length.lock().unwrap() = 130;
    let mut h = harness(marked_app(backend, &[]));
    h.run();
    let commits = |h: &Harness<'static, App>| {
        let view = h.state().repo_view.as_ref().unwrap();
        view.details
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .commits
            .len()
    };
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.state_mut()
        .switch_repo_tab(crate::domain::details::RepoTab::Commits);
    h.run();
    assert_eq!(commits(&h), 100);
    assert!(h.state().repo_view.as_ref().unwrap().more_commits);
    // The list is the narrow side.
    let pane = h.get_by_label("Pick a commit to see it.").rect();
    assert!(pane.left() < 500.0, "{pane:?}");
    // A tagged commit carries the name of its tag before its title.
    h.get_by_label("AL 0000007  v7  Commit number 7");
    // Every row is one compact line, the first one too.
    let first = h.get_by_label("AL 0000000 Commit number 0").rect();
    let second = h.get_by_label("AL 0000001 Commit number 1").rect();
    assert!(first.height() < 30.0, "{first:?}");
    let step = second.top() - first.top();
    assert!(step > 0.0 && step < 40.0, "{first:?} {second:?}");
    // The end of the list is far below: nothing more is read.
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(commits(&h), 100);
    // Scrolled to its end, the list reads the rest, once.
    let list = h.get_by_label("AL 0000000 Commit number 0").rect().center();
    h.event(egui::Event::PointerMoved(list));
    for _ in 0..40 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, -40.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    // Off the list again: a pointer resting on a row shows its tooltip.
    h.event(egui::Event::PointerGone);
    settle(&mut h, |a| {
        let view = a.repo_view.as_ref().unwrap();
        view.details
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .commits
            .len()
            == 130
    });
    h.run();
    assert!(!h.state().repo_view.as_ref().unwrap().more_commits);
    assert!(h.query_by_label_contains("more commits are read").is_none());
    // A reload keeps the list as long as it was.
    h.state_mut().refresh_repo_view();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    assert_eq!(commits(&h), 130);
}

#[test]
fn repository_view_shows_why_a_repository_cannot_be_read() {
    let mut h = harness(marked_app(Arc::default(), &[]));
    h.run();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.run();
    h.get_by_label("not a git repository");
}

#[test]
fn card_shows_the_tag() {
    let backend = Arc::new(FakeBackend::default());
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.tags = vec!["v1.2.0".into(), "latest".into()];
    *backend.snapshot.lock().unwrap() = Some(snap);
    let mut app = app_with(backend, None);
    app.cards = vec![card("/r/tagged")];
    let mut h = harness(app);
    h.run();
    settle(&mut h, |a| {
        a.cards[0].snapshot().is_some_and(|s| !s.tags.is_empty())
    });
    h.run();
    h.get_by_label("tag");
    // Every tag is its own text and copies itself.
    h.get_by_label("v1.2.0");
    h.get_by_label("latest").click();
    h.step();
    assert_eq!(copied(&h), vec!["latest".to_owned()]);
}

#[test]
fn tags_that_do_not_fit_the_card_are_cut_with_an_ellipsis() {
    let backend = Arc::new(FakeBackend::default());
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.tags = (0..12).map(|i| format!("release-candidate-{i}")).collect();
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    let mut app = app_with(backend, None);
    app.cards = vec![card("/r/tagged")];
    app.cards[0].probe = Some(Ok(snap));
    let mut h = harness(app);
    h.run();
    let first = h.get_by_label("release-candidate-0").rect();
    let ellipsis = h.get_by_label(", \u{2026}").rect();
    assert!(
        (first.center().y - ellipsis.center().y).abs() < 2.0,
        "one line"
    );
    assert!(h.query_by_label("release-candidate-11").is_none());
    let card_right = h.get_by_label("status").rect().left() + 290.0;
    assert!(ellipsis.right() <= card_right + 1.0, "{ellipsis:?}");
}

#[test]
fn shell_line_asks_with_the_shell_name_and_cancel_runs_nothing() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = ready(backend.clone(), &[]);
    type_text(&mut h, "!ls");
    let shell = crate::ui::view::login_shell_name();
    h.get_by_label(&shell);
    key(&mut h, Key::Enter);
    h.get_by_label("Shell command");
    h.get_by_label(&format!("Run `ls` with {shell} in 1 repository?"));
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().confirm.is_none());
    assert!(backend.shell_runs.lock().unwrap().is_empty());
    assert_eq!(h.state().history.entries(), &["!ls"]);
}

fn enter_event(pressed: bool) -> egui::Event {
    egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn enter_confirms_a_shell_line_but_a_key_repeat_does_not() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = ready(backend.clone(), &[]);
    type_text(&mut h, "!ls");
    // Enter runs the line and stays held: egui marks the next presses as repeats.
    h.event(enter_event(true));
    h.run();
    assert!(h.state().confirm.is_some());
    h.event(enter_event(true));
    h.run();
    assert!(h.state().confirm.is_some(), "a held Enter must not confirm");
    h.event(enter_event(false));
    h.run();
    assert!(h.state().confirm.is_some());
    key(&mut h, Key::Enter);
    assert!(h.state().confirm.is_none());
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    assert_eq!(
        backend.shell_runs.lock().unwrap().clone(),
        vec![(PathBuf::from("/repo"), "ls".to_owned())]
    );
}

fn card(path: &str) -> Card {
    Card {
        path: PathBuf::from(path),
        probe: Some(Ok(snapshot(Counts::default(), Upstream::None, &["main"]))),
        fetch_error: None,
        last_command: None,
        chips: Vec::new(),
        merged: None,
        chips_for: None,
    }
}

#[test]
fn many_cards_wrap_into_rows_within_the_window() {
    let mut app = app_with(Arc::default(), None);
    app.cards = (0..12).map(|i| card(&format!("/r/repo{i:02}"))).collect();
    let mut h = harness(app);
    h.run();
    let mut tops = Vec::new();
    for i in 0..12 {
        let rect = h.get_by_label(&format!("repo{i:02}")).rect();
        assert!(
            rect.right() <= 1200.0,
            "repo{i:02} at {rect:?} is off screen"
        );
        tops.push(rect.top().round() as i64);
    }
    tops.sort_unstable();
    tops.dedup();
    assert!(tops.len() > 1, "all cards in one row");
}

#[test]
fn theme_setting_switches_between_light_and_dark() {
    let mut app = app_with(Arc::default(), None);
    app.settings_open = true;
    let mut h = harness(app);
    h.run();
    h.get_by_label("Dark").click();
    h.run();
    assert_eq!(h.state().config.theme, crate::domain::config::Theme::Dark);
    assert!(h.ctx.global_style().visuals.dark_mode);
    h.get_by_label("Light").click();
    h.run();
    assert!(!h.ctx.global_style().visuals.dark_mode);
    // The roomier buttons hold in every theme.
    assert_eq!(
        h.ctx.global_style().spacing.button_padding,
        crate::ui::style::BUTTON_PADDING
    );
    h.get_by_label("System").click();
    h.run();
    assert_eq!(h.state().config.theme, crate::domain::config::Theme::System);
}

#[test]
fn about_page_opens_from_settings_and_its_rows_open_links() {
    use crate::domain::about;
    let desktop = Arc::new(crate::ui::app::tests::FakeDesktop::default());
    let mut app = crate::ui::app::tests::app_on(Arc::default(), desktop.clone(), None);
    app.settings_open = true;
    let mut h = harness(app);
    h.run();
    h.get_by_label("About multigit").click();
    h.run();
    h.get_by_label("multigit");
    h.get_by_label(&format!("Version {}", about::VERSION));
    h.get_by_label(about::TAGLINE);
    assert!(h.state().gui.icon.is_some(), "the icon was loaded");
    for link in about::LINKS {
        h.get_by_label(link.subtitle);
        h.get_by_label(link.title).click();
        h.run();
    }
    assert_eq!(
        desktop.urls.lock().unwrap().clone(),
        about::LINKS.map(|l| l.url.to_owned())
    );

    h.get_by_label("Open-source licenses").click();
    h.run();
    h.get_by_label_contains("ab_glyph ");
    h.get_by_label("Back").click();
    h.run();
    h.get_by_label(about::TAGLINE);
    h.get_by_label("Back").click();
    h.run();
    h.get_by_label("Card buttons");

    // Closed on the About page, the window opens with the settings again.
    h.get_by_label("About multigit").click();
    h.run();
    h.state_mut().settings_open = false;
    h.run();
    h.state_mut().settings_open = true;
    h.run();
    h.get_by_label("Card buttons");
}

fn repaint_delay(h: &Harness<'static, App>) -> Duration {
    h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

#[test]
fn kawaii_theme_animates_with_focus_and_stands_still_without() {
    let backend = Arc::new(FakeBackend::default());
    *backend.snapshot.lock().unwrap() =
        Some(snapshot(Counts::default(), Upstream::None, &["main"]));
    let mut app = app_with(backend, None);
    app.cards = (0..6).map(|i| card(&format!("/r/repo{i}"))).collect();
    app.settings_open = true;
    let mut h = harness(app);
    // Until the first probes are in and the window has faded in.
    h.run();
    settle(&mut h, |a| {
        a.cards.iter().all(|c| c.snapshot().is_some()) && !a.vocab.subcommands.is_empty()
    });
    h.run();
    h.step();
    // Plain themes ask for a frame only for their timers.
    assert!(repaint_delay(&h) >= Duration::from_millis(200));
    assert_eq!(h.state().kawaii_clock, 0.0);

    h.get_by_label("Kawaii").click();
    // The click, the frame that sets style and fonts, the frames that use them.
    for _ in 0..4 {
        h.step();
    }
    assert!(h.state().is_kawaii());
    let style = h.ctx.global_style();
    assert!(!style.visuals.dark_mode);
    assert!(
        style.visuals.widgets.inactive.corner_radius.nw >= 12,
        "round"
    );
    assert!(
        style.visuals.widgets.hovered.expansion > 0.0,
        "grows on hover"
    );
    assert!(
        h.ctx
            .fonts(|f| f.definitions().font_data.contains_key("Fredoka"))
    );
    h.state_mut().settings_open = false;
    h.step();

    // With focus: about 30 frames a second, the clock runs, cards move.
    let top = |h: &Harness<'static, App>| h.get_by_label("repo1").rect().top();
    let (clock, y) = (h.state().kawaii_clock, top(&h));
    h.step();
    h.step();
    assert!(repaint_delay(&h) <= Duration::from_millis(34));
    assert!(h.state().kawaii_clock > clock);
    assert!((top(&h) - y).abs() > 0.01, "the card bobbed");
    // The click target stays under a card that moves.
    // Empty space right of the name; `click_at` would wait for a still picture.
    // A card of the first row: the output panel can cover the second one.
    let space = h.get_by_label("repo2").rect().right_center() + egui::vec2(40.0, 0.0);
    h.event(egui::Event::PointerMoved(space));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: space,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.step();
    h.step();
    assert!(h.state().marked.contains(&PathBuf::from("/r/repo2")));

    // Without focus: no frame asked for, a frozen clock, a frozen picture.
    h.input_mut().focused = false;
    // Let what the click started (the swing's last frames) run out.
    h.run();
    let (clock, y) = (h.state().kawaii_clock, top(&h));
    for _ in 0..4 {
        h.step();
        assert!(repaint_delay(&h) >= Duration::from_millis(200));
    }
    assert_eq!(h.state().kawaii_clock, clock);
    assert_eq!(top(&h), y);

    // Back in a plain theme the look and the fonts are egui's again.
    h.input_mut().focused = true;
    h.state_mut().config.theme = crate::domain::config::Theme::Light;
    h.run();
    h.step();
    assert!(repaint_delay(&h) >= Duration::from_millis(200));
    assert!(
        !h.ctx
            .fonts(|f| f.definitions().font_data.contains_key("Fredoka"))
    );
    assert_eq!(
        h.ctx.global_style().visuals.widgets,
        egui::Visuals::light().widgets
    );
    assert_eq!(
        h.ctx.global_style().spacing.button_padding,
        crate::ui::style::BUTTON_PADDING
    );
}

#[test]
fn bunnies_and_cats_sit_on_the_cards_and_a_click_pets_one_without_marking() {
    use crate::domain::critters::{Mood, Species};
    let backend = Arc::new(FakeBackend::default());
    *backend.snapshot.lock().unwrap() =
        Some(snapshot(Counts::default(), Upstream::None, &["main"]));
    let mut app = app_with(backend, None);
    app.cards = (0..6).map(|i| card(&format!("/r/repo{i}"))).collect();
    let mut h = harness(app);
    h.run();
    settle(&mut h, |a| a.cards.iter().all(|c| c.snapshot().is_some()));
    h.run();
    // No critters in a plain theme.
    assert!(h.query_by_label("bunny").is_none());
    assert!(h.state().critters.critters.is_empty());

    h.state_mut().config.theme = crate::domain::config::Theme::Kawaii;
    for _ in 0..4 {
        h.step();
    }
    // Six cards: the fewest, a bunny and a cat, each on a card's top edge.
    let species: Vec<_> = h
        .state()
        .critters
        .critters
        .iter()
        .map(|c| c.species)
        .collect();
    assert_eq!(species, [Species::Bunny, Species::Cat]);
    let bunny = h.get_by_label("bunny").rect();
    let home = h.state().critters.critters[0].home.clone();
    let name = home.file_name().unwrap().to_string_lossy().into_owned();
    let card_name = h.get_by_label(name.as_str()).rect();
    assert!(
        bunny.bottom() < card_name.top(),
        "above what the card shows"
    );
    let gap = card_name.top() - bunny.bottom();
    assert!(gap < 60.0, "and on that card: {gap} above its name");
    let aside = bunny.center().x - card_name.left();
    assert!((0.0..300.0).contains(&aside), "{aside}");
    h.get_by_label("cat");

    // A click on the bunny pets it; the card under it keeps its mark off.
    let at = bunny.center();
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.step();
    h.step();
    assert_eq!(h.state().critters.critters[0].mood, Mood::Pet);
    assert!(h.state().marked.is_empty(), "{:?}", h.state().marked);
    // Confetti out of a card flies for a good second and is gone.
    let clock = h.state().kawaii_clock;
    h.state_mut().bursts.push((home.clone(), clock));
    h.step();
    assert_eq!(h.state().bursts.len(), 1);
    for _ in 0..10 {
        h.step();
    }
    assert!(h.state().bursts.is_empty());
    // Without focus and with nothing happening the picture stands still,
    // critters and all.
    h.input_mut().focused = false;
    for _ in 0..200 {
        h.step();
    }
    assert!(repaint_delay(&h) >= Duration::from_millis(200));

    // Back in a plain theme they are gone.
    h.state_mut().config.theme = crate::domain::config::Theme::Light;
    h.input_mut().focused = true;
    h.run();
    assert!(h.query_by_label("bunny").is_none());
    assert!(h.state().critters.critters.is_empty());
}

#[test]
fn kawaii_glyphs_and_font_are_there() {
    for glyph in [crate::ui::view::HEART, crate::ui::view::STAR] {
        assert!(glyph.chars().all(bundled_fonts_draw), "{glyph}");
    }
    let font = include_bytes!("../../assets/fonts/Fredoka.ttf");
    let face = ttf_parser::Face::parse(font, 0).unwrap();
    assert!(face.is_variable());
    for c in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
        assert!(face.glyph_index(c).is_some(), "{c}");
    }
    let license = include_str!("../../assets/fonts/Fredoka-OFL.txt");
    assert!(license.contains("SIL Open Font License"));
}

#[test]
fn every_music_theme_has_a_checkbox_and_the_last_one_stays_on() {
    use crate::domain::songs::STYLES;
    let desktop = Arc::new(crate::ui::app::tests::FakeDesktop::default());
    let mut app = crate::ui::app::tests::app_on(Arc::default(), desktop, None);
    app.settings_open = true;
    let mut h = harness(app);
    h.step();
    let labels: Vec<&str> = STYLES.iter().map(|s| s.label).collect();
    assert!(h.state().config.music_off.is_empty(), "all on at first");
    // Switch off all but the last theme, one by one.
    for (i, label) in labels.iter().enumerate().take(labels.len() - 1) {
        h.get_by_label(label).click();
        h.step();
        h.step();
        assert_eq!(h.state().config.music_off, labels[..=i], "{label}");
    }
    // The last one cannot be switched off.
    let last = labels[labels.len() - 1];
    h.get_by_label(last).click();
    h.step();
    h.step();
    assert_eq!(h.state().config.music_off.len(), labels.len() - 1);
    assert!(!h.state().config.music_off.iter().any(|l| l == last));
    // A theme switched on again leaves the list.
    h.get_by_label(labels[0]).click();
    h.step();
    h.step();
    assert_eq!(h.state().config.music_off, labels[1..labels.len() - 1]);
}

#[test]
fn kawaii_music_setting_starts_and_stops_the_music() {
    let desktop = Arc::new(crate::ui::app::tests::FakeDesktop::default());
    let mut app = crate::ui::app::tests::app_on(Arc::default(), desktop.clone(), None);
    app.settings_open = true;
    app.config.theme = crate::domain::config::Theme::Kawaii;
    let mut h = harness(app);
    h.step();
    h.step();
    assert!(!h.state().music_plays(), "off until switched on");
    h.get_by_label("Kawaii music").click();
    h.step();
    h.step();
    assert!(h.state().config.music && h.state().music_plays());
    h.get_by_label("Kawaii music").click();
    h.step();
    h.step();
    assert!(!h.state().music_plays());
}

#[test]
fn sound_settings_switch_play_and_reset() {
    let desktop = Arc::new(crate::ui::app::tests::FakeDesktop::default());
    let mut app = crate::ui::app::tests::app_on(Arc::default(), desktop.clone(), None);
    app.settings_open = true;
    app.config.boop_file = Some("/sounds/My Boop.ogg".into());
    let mut h = harness(app);
    h.run();
    assert!(!h.state().config.sounds);
    h.get_by_label("Sounds").click();
    h.run();
    assert!(h.state().config.sounds);
    h.get_by_label("built-in tone");
    h.get_by_label("My Boop.ogg");

    // Play works whether sounds are on or off: it is for trying them out.
    let plays: Vec<_> = h.get_all_by_label("Play").collect();
    assert_eq!(plays.len(), 2);
    plays[0].click();
    h.run();
    let played = desktop.played.lock().unwrap().len();
    assert_eq!(played, 1);

    // "Default" takes the user's file away; the beep has none to take.
    let defaults: Vec<_> = h.get_all_by_label("Default").collect();
    defaults[1].click();
    h.run();
    assert_eq!(h.state().config.boop_file, None);
    assert_eq!(h.get_all_by_label("built-in tone").count(), 2);
    assert_eq!(h.get_all_by_label("Choose file\u{2026}").count(), 2);
}

#[test]
fn settings_button_editor() {
    let mut app = app_with(Arc::default(), None);
    app.settings_open = true;
    let mut h = harness(app);
    h.run();
    let args = |h: &Harness<'static, App>| {
        h.state()
            .config
            .buttons
            .iter()
            .map(|b| b.args.clone())
            .collect::<Vec<_>>()
    };
    // Remove the first default button ("pull --ff-only").
    h.get_all_by_label("Remove").next().unwrap().click();
    h.run();
    assert_eq!(
        args(&h),
        vec!["pull --rebase", "push", "fetch --all --prune"]
    );
    // Move "push" up (second row's Up button; the first row's is disabled).
    h.get_all_by_label("Up").nth(1).unwrap().click();
    h.run();
    assert_eq!(
        args(&h),
        vec!["push", "pull --rebase", "fetch --all --prune"]
    );
    // Below the fold of the test window: clicked the way a screen reader
    // does.
    h.get_by_label("Add button").click_accesskit();
    h.run();
    assert_eq!(args(&h).len(), 4);
    h.get_by_value("Add preset").click_accesskit();
    h.run();
    h.get_by_label("stash pop  (git stash pop)")
        .click_accesskit();
    h.run();
    assert_eq!(args(&h).last().map(String::as_str), Some("stash pop"));
}

#[test]
fn glyphs_used_in_labels_exist_in_default_fonts() {
    let mut h = harness(app_with(Arc::default(), None));
    h.run();
    let font = egui::FontId::proportional(14.0);
    for c in ['+', '~', '?', '!', '@', '…', crate::ui::view::OUTPUT_MARK] {
        assert!(
            h.ctx.fonts_mut(|f| f.has_glyph(&font, c)),
            "missing glyph {c}"
        );
    }
}

#[test]
fn buttons_have_room_around_their_text() {
    let mut h = harness(app_with(Arc::default(), None));
    h.run();
    let rect = h.get_by_label("Settings").rect();
    let text_height = h.ctx.global_style().text_styles[&egui::TextStyle::Button].size;
    assert!(
        rect.height() >= text_height + 2.0 * crate::ui::style::BUTTON_PADDING.y,
        "button {rect:?} too tight"
    );
    assert!(rect.height() >= 28.0);
}

#[test]
fn the_fold_triangle_has_three_equal_sides_and_points_right_or_down() {
    use crate::ui::repo_view::fold_triangle;
    let center = egui::pos2(10.0, 10.0);
    for open in [false, true] {
        let [a, b, c] = fold_triangle(center, open);
        let sides = [a.distance(b), b.distance(c), c.distance(a)];
        for side in sides {
            assert!((side - sides[0]).abs() < 0.01, "{sides:?}");
        }
        // The tip is the corner farthest right (folded) or lowest (open).
        if open {
            assert!(c.y > a.y && c.y > b.y);
        } else {
            assert!(b.x > a.x && b.x > c.x);
        }
    }
}

#[test]
fn a_discard_from_the_files_menu_asks_over_the_repository_view() {
    let mut h = repo_view_app();
    h.run();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.state_mut()
        .switch_repo_tab(crate::domain::details::RepoTab::Files);
    h.run();
    h.get_by_label(" M main.rs").click_secondary();
    h.run();
    h.get_by_label("Discard unstaged changes").click();
    h.run();
    assert!(h.state().confirm.is_some(), "{:?}", h.state().toasts);
    h.get_by_label_contains("Discard the unstaged changes of src/main.rs (1 file)");
    // Esc answers the question and leaves the view open.
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().confirm.is_none());
    assert!(h.state().repo_view.is_some());
}

#[test]
fn a_card_shows_its_pr_and_ci_chips_and_a_click_opens_the_page() {
    let backend = Arc::new(FakeBackend::default());
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.remotes = vec![crate::domain::remote::Remote {
        name: "origin".into(),
        url: "git@github.com:o/r.git".into(),
    }];
    *backend.snapshot.lock().unwrap() = Some(snap);
    let desktop = Arc::new(crate::ui::app::tests::FakeDesktop::default());
    let mut app = crate::ui::app::tests::app_on(backend.clone(), desktop.clone(), None);
    app.cards = vec![card("/r/alpha")];
    let mut h = harness(app);
    // The probe of the card reads its chips; the fake has a PR for the branch.
    for _ in 0..200 {
        h.run();
        if !h.state().cards[0].chips.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.run();
    assert_eq!(backend.chip_reads.lock().unwrap()[0].branch, "main");
    h.get_by_label("PR main").click();
    h.run();
    assert_eq!(
        desktop.urls.lock().unwrap().clone(),
        ["https://example.org/pr"]
    );
    assert!(h.state().marked.is_empty(), "a chip click does not mark");
}

/// Two clicks on the widget named `label`, one frame apart: a double
/// click. The harness has to step time on.
fn double_click(h: &mut Harness<'static, App>, label: &str) {
    // Clicks just before would make these a third and fourth.
    for _ in 0..10 {
        h.step();
    }
    let at = h.get_by_label(label).rect().center();
    h.event(egui::Event::PointerMoved(at));
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        h.step();
    }
    h.run();
}

fn view_open(h: &mut Harness<'static, App>) {
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.run();
}

/// Open the view of a clean repository, which opens on Branches, and go
/// to its Commits tab.
fn commits_open(h: &mut Harness<'static, App>) {
    view_open(h);
    h.state_mut()
        .switch_repo_tab(crate::domain::details::RepoTab::Commits);
    h.run();
}

fn button<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
}

#[test]
fn shift_up_and_down_step_through_earlier_commit_messages_in_the_window() {
    let mut h = repo_view_app();
    view_open(&mut h);
    let mut history = crate::domain::commit_message::MessageHistory::default();
    history.messages = vec!["Earlier".into(), "First".into()];
    h.state_mut().commit_dialog = Some(crate::app::CommitDialog {
        text: "typed".into(),
        history,
        ..Default::default()
    });
    h.run();
    let text = |h: &Harness<'static, App>| h.state().commit_dialog.as_ref().unwrap().text.clone();
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    h.run();
    assert_eq!(text(&h), "Earlier");
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.run();
    assert_eq!(text(&h), "typed");
}

#[test]
fn the_commit_dialog_commits_with_ctrl_enter_and_says_when_the_message_is_empty() {
    let mut h = repo_view_app();
    view_open(&mut h);
    h.state_mut().commit_dialog = Some(crate::app::CommitDialog {
        text: "[mgit-1] ".into(),
        ..Default::default()
    });
    h.run();
    type_text(
        &mut h,
        "Add a subject that runs on well past the length a subject line should have",
    );
    assert!(
        h.state()
            .commit_dialog
            .as_ref()
            .unwrap()
            .text
            .ends_with("should have")
    );
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    settle(&mut h, |a| a.commit_dialog.is_none());

    // Empty, the Commit button says what is missing; Cancel closes.
    h.state_mut().commit_dialog = Some(crate::app::CommitDialog::default());
    h.run();
    button(&h, "Commit").click();
    h.run();
    h.get_by_label("Write a message first.");
    button(&h, "Cancel").click();
    h.run();
    assert!(h.state().commit_dialog.is_none());

    // Esc closes it too.
    h.state_mut().commit_dialog = Some(crate::app::CommitDialog::default());
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().commit_dialog.is_none());
}

#[test]
fn the_newest_commit_is_amended_from_its_menu_and_a_pushed_one_warns() {
    let mut h = repo_view_app();
    commits_open(&mut h);
    h.get_by_label("AL aaaabbb Fix the thing").click_secondary();
    h.run();
    h.get_by_label("Amend\u{2026}").click();
    h.run();
    // The commit is picked and read first: the box holds its whole message.
    settle(&mut h, |a| a.commit_dialog.is_some());
    h.run();
    h.get_by_label("Amend the last commit");
    let dialog = h.state().commit_dialog.clone().unwrap();
    assert_eq!(dialog.text, "Fix the thing\n\nBecause it was broken.");
    assert!(dialog.amend);
    assert_eq!(dialog.warning, None, "the branch has no upstream");
    h.state_mut().cancel_commit();
    h.run();

    // Nothing is unpushed: the commit is on the upstream, and the box says so.
    let mut snap = snapshot(
        Counts::default(),
        Upstream::Tracking {
            ahead: 0,
            behind: 0,
        },
        &["main"],
    );
    snap.status.tracking = Some("origin/main".into());
    h.state_mut().cards[0].probe = Some(Ok(snap));
    h.state_mut().start_amend();
    assert!(
        h.state().commit_dialog.is_some(),
        "the picked commit is read already"
    );
    h.run();
    h.get_by_label("This commit is already on origin/main; amending it needs a force push.");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    settle(&mut h, |a| a.commit_dialog.is_none());
}

#[test]
fn the_stash_prompt_stashes_with_its_message_or_closes() {
    let mut h = repo_view_app();
    view_open(&mut h);
    h.state_mut().start_stash("src/main.rs");
    h.run();
    h.get_by_label_contains("Stash the changes of src/main.rs");
    type_text(&mut h, " wip");
    assert_eq!(
        h.state().stash_prompt.as_ref().unwrap().message,
        "src/main.rs wip"
    );
    // Enter in the field stashes; the view has a Stash tab of that name.
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().stash_prompt.is_none());

    h.state_mut().start_stash("src/main.rs");
    h.run();
    button(&h, "Cancel").click();
    h.run();
    assert!(h.state().stash_prompt.is_none());

    h.state_mut().start_stash("src/main.rs");
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().stash_prompt.is_none());
}

#[test]
fn a_stopped_rebase_has_its_buttons_on_the_head_line_and_a_conflicted_file_its_sides() {
    use crate::domain::details::{ChangeKind, Details, FileChange, RepoTab};
    use crate::domain::staging::FileState;
    use crate::domain::status::RepoState;
    // Nothing is in progress: nothing is offered.
    let mut h = repo_view_app();
    view_open(&mut h);
    assert!(h.query_by_label("rebase stopped").is_none());
    assert!(h.query_by_label("Continue").is_none());

    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details {
        files: vec![
            FileChange {
                path: "clash.rs".into(),
                kind: ChangeKind::Conflict,
            },
            FileChange {
                path: "fine.rs".into(),
                kind: ChangeKind::Modified,
            },
        ],
        states: [
            (
                "clash.rs".to_string(),
                FileState {
                    index: 'U',
                    worktree: 'U',
                },
            ),
            (
                "fine.rs".to_string(),
                FileState {
                    index: '.',
                    worktree: 'M',
                },
            ),
        ]
        .into_iter()
        .collect(),
        ..Details::default()
    });
    let mut app = marked_app(backend.clone(), &[]);
    let mut rebasing = snapshot(
        Counts {
            conflicts: 1,
            ..Counts::default()
        },
        Upstream::None,
        &["main"],
    );
    rebasing.state = RepoState::Rebasing;
    // The card is read again after every command.
    *backend.snapshot.lock().unwrap() = Some(rebasing.clone());
    app.cards[0].probe = Some(Ok(rebasing));
    let mut h = harness(app);
    h.run();
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Files);
    h.run();
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };
    let ran = |at: usize| clicked()[at].clone();
    let wait = |h: &mut Harness<'static, App>, count: usize| {
        settle(h, |_| clicked().len() >= count);
        h.run();
    };

    h.get_by_label("rebase stopped");
    button(&h, "Continue").click();
    h.run();
    wait(&mut h, 1);
    assert_eq!(ran(0), "-c core.editor=true rebase --continue");
    button(&h, "Skip").click();
    h.run();
    wait(&mut h, 2);
    assert_eq!(ran(1), "rebase --skip");

    // An abort asks first, over the view.
    button(&h, "Abort").click();
    h.run();
    assert!(h.state().confirm.is_some());
    h.get_by_label("Abort the rebase? The branch goes back to where it was.");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().confirm.is_none());
    assert!(h.state().repo_view.is_some());
    assert_eq!(clicked().len(), 2);

    // The menu of the conflicted file names the two versions by what is
    // kept; the other file has no such entries.
    h.get_by_label("UU clash.rs").click_secondary();
    h.run();
    h.get_by_label("Take the branch's version");
    h.get_by_label("Take the commit's version").click();
    h.run();
    wait(&mut h, 4);
    assert_eq!(ran(2), "--literal-pathspecs checkout --theirs -- clash.rs");
    assert_eq!(ran(3), "--literal-pathspecs add -- clash.rs");
    h.get_by_label(" M fine.rs").click_secondary();
    h.run();
    h.get_by_label("Discard unstaged changes");
    assert!(h.query_by_label("Take the branch's version").is_none());
}

#[test]
fn reset_to_here_in_the_menu_of_a_commit_resets_three_ways_and_hard_asks_first() {
    use crate::domain::details::{
        ChangeKind, Details, FileChange, RepoTab, parse_log, parse_reflog,
    };
    use crate::domain::graph::{GraphCommit, GraphData, GraphRef, RefKind};
    use crate::domain::status::RepoState;
    let backend = Arc::new(FakeBackend::default());
    let file = |path: &str| FileChange {
        path: path.into(),
        kind: ChangeKind::Modified,
    };
    *backend.details.lock().unwrap() = Some(Details {
        files: vec![file("one.rs"), file("two.rs")],
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\n",
        ),
        reflog: parse_reflog("ccccdddd\tccccddd\tHEAD@{0}\tcommit (amend): Fix the thing\n"),
        ..Details::default()
    });
    *backend.graph.lock().unwrap() = Some(GraphData {
        commits: vec![GraphCommit {
            hash: "aa01".into(),
            parents: vec!["0000".into()],
            author: "Ada Lovelace".into(),
            subject: "Tip of main".into(),
        }],
        refs: vec![GraphRef {
            name: "main".into(),
            kind: RefKind::Local,
            hash: "aa01".into(),
            time: 0,
        }],
        hidden: 0,
        cut: false,
    });
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Commits);
    h.run();
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };
    let wait = |h: &mut Harness<'static, App>, count: usize| {
        settle(h, |_| clicked().len() >= count);
        h.run();
    };
    let (soft, mixed, hard) = (
        "Soft: keep the changes since, staged",
        "Mixed: keep the changes since, unstaged",
        "Hard: throw the changes since away",
    );

    // A commit of the Commits tab: soft runs without a question.
    h.get_by_label("AL aaaabbb Fix the thing").click_secondary();
    h.run();
    h.get_by_label("Reset to here");
    h.get_by_label(mixed);
    h.get_by_label(hard);
    h.get_by_label(soft).click();
    h.run();
    assert!(h.state().confirm.is_none());
    wait(&mut h, 1);
    assert_eq!(clicked()[0], "reset --soft aaaabbbb");

    // A step of the Reflog: mixed does not ask either.
    h.state_mut().switch_repo_tab(RepoTab::Reflog);
    h.run();
    h.get_by_label("ccccddd commit (amend) Fix the thing")
        .click_secondary();
    h.run();
    h.get_by_label(mixed).click();
    h.run();
    assert!(h.state().confirm.is_none());
    wait(&mut h, 2);
    assert_eq!(clicked()[1], "reset --mixed ccccdddd");

    // A commit of the Graph: hard asks first, over the view, and names the
    // files that lose their changes.
    h.state_mut().switch_repo_tab(RepoTab::Graph);
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().graph.is_some());
    h.run();
    h.get_by_label("Tip of main").click_secondary();
    h.run();
    h.get_by_label(hard).click();
    h.run();
    assert!(h.state().confirm.is_some());
    h.get_by_label("Reset hard to aa01? 2 files with uncommitted changes are thrown away.");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().confirm.is_none());
    assert!(h.state().repo_view.is_some());
    assert_eq!(clicked().len(), 2);
    // The card is read again after the command: by then a rebase is going on.
    let mut rebasing = snapshot(Counts::default(), Upstream::None, &["main"]);
    rebasing.state = RepoState::Rebasing;
    *backend.snapshot.lock().unwrap() = Some(rebasing.clone());
    h.state_mut()
        .reset_to(crate::domain::rewrite::ResetMode::Hard, "aa01");
    h.state_mut().confirm_run();
    wait(&mut h, 3);
    assert_eq!(clicked()[2], "reset --hard aa01");

    // In a rebase the menu of a commit does not offer it.
    h.state_mut().cards[0].probe = Some(Ok(rebasing));
    h.run();
    h.get_by_label("Tip of main").click_secondary();
    h.run();
    h.get_by_label("Apply to repositories\u{2026}");
    assert!(h.query_by_label("Reset to here").is_none());
    assert!(h.query_by_label(hard).is_none());
}

#[test]
fn revert_in_the_menu_of_a_commit_runs_at_once_and_a_merge_does_not_offer_it() {
    use crate::domain::details::{Details, RepoTab, parse_log};
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details {
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n",
        ),
        ..Details::default()
    });
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Commits);
    h.run();
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };

    // It does not ask: it only adds a commit.
    h.get_by_label("AL aaaabbb Fix the thing").click_secondary();
    h.run();
    h.get_by_label("Revert").click();
    h.run();
    assert!(h.state().confirm.is_none());
    settle(&mut h, |_| !clicked().is_empty());
    h.run();
    assert_eq!(clicked(), ["revert --no-edit aaaabbbb"]);

    // A merge has the rest of the menu, and no Revert.
    h.get_by_label("AL ccccddd Merge side").click_secondary();
    h.run();
    h.get_by_label("Apply to repositories\u{2026}");
    h.get_by_label("Reset to here");
    assert!(h.query_by_label("Revert").is_none());
}

#[test]
fn the_hover_of_a_commit_row_names_its_menu() {
    use crate::domain::details::{Details, RepoTab, parse_log};
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details {
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\n",
        ),
        ..Details::default()
    });
    let mut h = harness(marked_app(backend, &[]));
    h.run();
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Commits);
    h.run();
    h.get_by_label("AL aaaabbb Fix the thing").hover();
    // Tooltips come up after the pointer has rested.
    for _ in 0..8 {
        h.step();
    }
    h.get_by_label(
        "Ada Lovelace, 2023-11-14 22:13\nFix the thing\n\
         Right-click: reword, drop, amend, meld, reset, revert, tags",
    );
}

#[test]
fn reword_and_drop_in_the_menu_of_a_commit_open_the_box_and_ask_first() {
    use crate::domain::details::{Details, RepoTab, parse_log};
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details {
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n\
             eeee0000\teeee000\tAda Lovelace\t1500000000\t2017-07-14 02:40\t\tOlder one\t99990000\n\
             99990000\t9999000\tAda Lovelace\t1400000000\t2014-05-13 16:53\t\tFirst\t\n",
        ),
        ..Details::default()
    });
    // What git says is on the upstream branch.
    *backend.pushed.lock().unwrap() = vec!["eeee0000".into(), "99990000".into()];
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Commits);
    h.run();
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };

    // The first commit of the repository is reworded, not dropped: the
    // commit box opens on it and says that it is pushed.
    h.get_by_label("AL 9999000 First").click_secondary();
    h.run();
    assert!(h.query_by_label("Drop\u{2026}").is_none());
    h.get_by_label("Reword\u{2026}").click();
    h.run();
    settle(&mut h, |a| a.commit_dialog.is_some());
    h.run();
    h.get_by_label("Reword 9999000");
    h.get_by_label(
        "This commit is already on the upstream branch; rewording it needs a force push.",
    );
    let dialog = h.state().commit_dialog.clone().unwrap();
    assert_eq!(dialog.text, "Fix the thing\n\nBecause it was broken.");
    assert_eq!(dialog.reword.as_deref(), Some("99990000"));
    h.state_mut().commit_dialog.as_mut().unwrap().text = "First, better".into();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    settle(&mut h, |a| a.commit_dialog.is_none());
    h.run();
    let ran = clicked();
    assert_eq!(ran.len(), 2, "{ran:?}");
    assert!(ran[0].starts_with("commit --only --allow-empty --file "));
    assert_eq!(
        ran[1],
        "-c sequence.editor=true rebase -i --autosquash --autostash --rebase-merges --root"
    );

    // Drop asks first, over the view, and warns for a pushed commit.
    h.get_by_label("AL eeee000 Older one").click_secondary();
    h.run();
    h.get_by_label("Reword\u{2026}");
    h.get_by_label("Drop\u{2026}").click();
    h.run();
    settle(&mut h, |a| a.confirm.is_some());
    h.run();
    h.get_by_label("Drop commit");
    h.get_by_label(
        "Drop eeee000 \"Older one\"? The commit is removed from the branch. \
         This commit is already on the upstream branch; dropping it needs a force push.",
    );
    assert_eq!(clicked().len(), 2, "nothing ran yet");
    button(&h, "Run").click();
    h.run();
    settle(&mut h, |_| clicked().len() >= 3);
    h.run();
    assert_eq!(
        clicked()[2],
        "rebase --autostash --rebase-merges --onto eeee0000^ eeee0000"
    );
    assert!(h.state().repo_view.is_some());

    // A merge has the rest of the menu, and neither of the two.
    h.get_by_label("AL ccccddd Merge side").click_secondary();
    h.run();
    h.get_by_label("Apply to repositories\u{2026}");
    h.get_by_label("Reset to here");
    assert!(h.query_by_label("Reword\u{2026}").is_none());
    assert!(h.query_by_label("Drop\u{2026}").is_none());
}

#[test]
fn picked_lines_and_files_are_removed_from_a_commit_by_their_buttons() {
    use crate::domain::details::{Details, DiffTarget, RepoTab, parse_log};
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details {
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tFirst\t\n",
        ),
        ..Details::default()
    });
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    view_open(&mut h);
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };
    let pick = |h: &mut Harness<'static, App>| {
        h.state_mut()
            .select_in_repo_view(DiffTarget::Commit("aaaabbbb".into()));
        settle(h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
        h.run();
    };
    // In the Commits tab each file and folder of the commit has its
    // button.
    h.state_mut().switch_repo_tab(RepoTab::Commits);
    pick(&mut h);
    let removes = |h: &Harness<'static, App>| {
        h.get_all_by_role_and_label(egui::accesskit::Role::Button, "remove")
            .count()
    };
    assert_eq!(removes(&h), 4);
    h.get_by_label("M main.rs").click();
    h.run();
    settle(&mut h, |a| {
        let view = a.repo_view.as_ref().unwrap();
        matches!(view.unfolded.get("src/main.rs"), Some(Some(_)))
    });
    h.run();
    // A click picks a line; then the file can lose it.
    assert!(h.query_by_label("Remove from commit").is_none());
    h.get_by_label("+after in src/main.rs").click();
    h.run();
    let picked = h.state().repo_view.as_ref().unwrap().picked_lines.clone();
    assert_eq!(picked.map(|p| p.lines.len()), Some(1));
    button(&h, "Remove from commit").click();
    h.run();
    settle(&mut h, |_| clicked().len() == 3);
    let ran = clicked();
    assert!(
        ran[0].starts_with("apply --whitespace=nowarn --index -R "),
        "{ran:?}"
    );
    assert!(
        ran[1].starts_with("--literal-pathspecs commit --amend --no-edit --only -- src/main.rs"),
        "{ran:?}"
    );

    // The button of a folder takes its files out, whole.
    pick(&mut h);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "remove")
        .next()
        .unwrap()
        .click();
    h.run();
    settle(&mut h, |_| clicked().len() == 7);
    let ran = clicked();
    assert!(
        ran[3].starts_with("-c log.showRoot=true --literal-pathspecs show "),
        "{ran:?}"
    );
    assert!(ran[3].ends_with(" aaaabbbb -- docs/new.md"), "{ran:?}");
}

#[test]
fn amend_with_staged_in_the_menu_of_a_commit_runs_and_asks_for_a_pushed_one() {
    use crate::domain::details::{Details, RepoTab, parse_log};
    use crate::domain::staging::FileState;
    let backend = Arc::new(FakeBackend::default());
    let staged = FileState {
        index: 'M',
        worktree: '.',
    };
    *backend.details.lock().unwrap() = Some(Details {
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n\
             eeee0000\teeee000\tAda Lovelace\t1500000000\t2017-07-14 02:40\t\tOlder one\t99990000\n\
             99990000\t9999000\tAda Lovelace\t1400000000\t2014-05-13 16:53\t\tFirst\t\n",
        ),
        states: [("src/a.rs".to_owned(), staged)].into(),
        ..Details::default()
    });
    // What git says is on the upstream branch.
    *backend.pushed.lock().unwrap() = vec!["eeee0000".into(), "99990000".into()];
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Commits);
    h.run();
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };

    // The newest commit is amended at once: no question, no commit box.
    h.get_by_label("AL aaaabbb Fix the thing").click_secondary();
    h.run();
    h.get_by_label("Amend\u{2026}");
    h.get_by_label("Amend with staged").click();
    h.run();
    settle(&mut h, |_| !clicked().is_empty());
    h.run();
    assert_eq!(clicked(), ["commit --amend --no-edit"]);
    assert!(h.state().confirm.is_none() && h.state().commit_dialog.is_none());

    // An older commit that is pushed asks first, with the warning; then a
    // commit that names it is made and a rebase folds it in.
    h.get_by_label("AL eeee000 Older one").click_secondary();
    h.run();
    h.get_by_label("Amend with staged").click();
    h.run();
    settle(&mut h, |a| a.confirm.is_some());
    h.run();
    h.get_by_label(
        "Amend eeee000 with what is staged? \
         This commit is already on the upstream branch; amending it needs a force push.",
    );
    let heading = h.state().confirm.clone().unwrap().ask.unwrap().0;
    assert_eq!(heading, "Amend with staged");
    assert_eq!(clicked().len(), 1, "nothing ran yet");
    button(&h, "Run").click();
    h.run();
    settle(&mut h, |_| clicked().len() >= 3);
    h.run();
    let ran = clicked();
    assert_eq!(ran[1], "commit --message fixup! eeee0000");
    assert_eq!(
        ran[2],
        "-c sequence.editor=true rebase -i --autosquash --autostash --rebase-merges eeee0000^"
    );
    assert!(h.state().repo_view.is_some());

    // A merge has the rest of the menu, and not this.
    h.get_by_label("AL ccccddd Merge side").click_secondary();
    h.run();
    h.get_by_label("Apply to repositories\u{2026}");
    h.get_by_label("Reset to here");
    assert!(h.query_by_label("Amend with staged").is_none());
    assert_eq!(clicked().len(), 3);

    // With nothing staged it is left out.
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details {
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tOlder one\t\n",
        ),
        ..Details::default()
    });
    let mut h = harness(marked_app(backend, &[]));
    h.run();
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Commits);
    h.run();
    h.get_by_label("AL aaaabbb Fix the thing").click_secondary();
    h.run();
    h.get_by_label("Reword\u{2026}");
    assert!(h.query_by_label("Amend with staged").is_none());
}

#[test]
fn amend_into_picks_the_commit_in_the_commits_tab_and_esc_cancels() {
    use crate::domain::details::{Details, RepoTab, parse_log};
    use crate::domain::staging::FileState;
    let backend = Arc::new(FakeBackend::default());
    let staged = FileState {
        index: 'M',
        worktree: '.',
    };
    *backend.details.lock().unwrap() = Some(Details {
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n\
             eeee0000\teeee000\tAda Lovelace\t1500000000\t2017-07-14 02:40\t\tOlder one\t99990000\n\
             99990000\t9999000\tAda Lovelace\t1400000000\t2014-05-13 16:53\t\tFirst\t\n",
        ),
        states: [("src/a.rs".to_owned(), staged)].into(),
        ..Details::default()
    });
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Files);
    h.run();
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };
    let banner = "Pick the commit to amend into \u{2014} Esc cancels";

    // The button next to Commit switches to the Commits tab, which waits.
    button(&h, "Amend into\u{2026}").click();
    h.run();
    assert!(h.state().amend_picking());
    assert_eq!(h.state().repo_view.as_ref().unwrap().tab, RepoTab::Commits);
    h.get_by_label(banner);

    // A merge cannot be picked.
    h.get_by_label("AL ccccddd Merge side").click();
    h.run();
    assert!(h.state().amend_picking());

    // Esc cancels, and leaves the view open.
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().amend_picking());
    assert!(h.state().repo_view.is_some());
    assert!(h.query_by_label(banner).is_none());

    // A click on the first commit of the repository amends it.
    h.state_mut().switch_repo_tab(RepoTab::Files);
    h.run();
    button(&h, "Amend into\u{2026}").click();
    h.run();
    h.get_by_label("AL 9999000 First").click();
    h.run();
    assert!(!h.state().amend_picking());
    settle(&mut h, |_| clicked().len() >= 2);
    h.run();
    let ran = clicked();
    assert_eq!(ran[0], "commit --message fixup! 99990000");
    assert_eq!(
        ran[1],
        "-c sequence.editor=true rebase -i --autosquash --autostash --rebase-merges --root"
    );
}

#[test]
fn fixup_into_parent_in_the_menu_of_a_commit_asks_for_the_message_and_melds() {
    use crate::domain::details::{Details, RepoTab, parse_log};
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details {
        commits: parse_log(
            "aaaabbbb\taaaabbb\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tFix a typo\tbbbb1111\n\
             bbbb1111\tbbbb111\tAda Lovelace\t1650000000\t2022-04-15 05:20\t\tFix the thing\tccccdddd\n\
             ccccdddd\tccccddd\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tMerge side\teeee0000 ffff1111\n\
             eeee0000\teeee000\tAda Lovelace\t1500000000\t2017-07-14 02:40\t\tOlder one\t99990000\n\
             99990000\t9999000\tAda Lovelace\t1400000000\t2014-05-13 16:53\t\tFirst\t\n",
        ),
        ..Details::default()
    });
    // What git says is on the upstream branch.
    *backend.pushed.lock().unwrap() = vec!["99990000".into()];
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Commits);
    h.run();
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<Vec<String>> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.clone())
            .filter(|args| args.first().is_some_and(|a| a != "fetch"))
            .collect()
    };
    let fixup = "Fixup into parent\u{2026}";
    let warning = "This commit is already on the upstream branch; melding it needs a force push.";
    // The question of the row with this label, once git answered.
    let ask = |h: &mut Harness<'static, App>, row: &str| {
        h.get_by_label(row).click_secondary();
        h.run();
        h.get_by_label(fixup).click();
        h.run();
        settle(h, |a| a.meld.is_some());
        h.run();
    };

    // The question shows both subjects, the parent's first; the parent is
    // not pushed, so nothing warns. The parent's message makes a fixup.
    ask(&mut h, "AL aaaabbb Fix a typo");
    h.get_by_label("Meld aaaabbb into bbbb111");
    h.get_by_label(crate::ui::commit::MELD_HEADING);
    button(&h, "Keep \"Fix a typo\"");
    button(&h, "Both, edit\u{2026}");
    assert!(h.query_by_label_contains("force push").is_none());
    assert!(clicked().is_empty(), "nothing ran yet");
    button(&h, "Keep \"Fix the thing\"").click();
    h.run();
    assert!(h.state().meld.is_none());
    settle(&mut h, |_| !clicked().is_empty());
    h.run();
    let ran = clicked();
    assert_eq!(ran[0][..2], ["meld", "aaaabbbb"]);
    assert_eq!(
        std::fs::read_to_string(&ran[0][2]).unwrap(),
        "Subject of bbbb1111\n\nBody of bbbb1111.\n"
    );

    // A parent on the upstream branch warns, in the question and in the
    // commit box that "Both, edit…" opens with both messages.
    ask(&mut h, "AL eeee000 Older one");
    h.get_by_label("Meld eeee000 into 9999000");
    h.get_by_label(warning);
    button(&h, "Both, edit\u{2026}").click();
    h.run();
    assert!(h.state().meld.is_none());
    h.get_by_label("Meld eeee000 into 9999000");
    h.get_by_label(warning);
    let dialog = h.state().commit_dialog.clone().unwrap();
    assert_eq!(
        dialog.text,
        "Subject of 99990000\n\nBody of 99990000.\n\n\
         Subject of eeee0000\n\nBody of eeee0000."
    );
    assert_eq!(clicked().len(), 1, "nothing ran yet");
    h.state_mut().commit_dialog.as_mut().unwrap().text = "First, with more".into();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run();
    settle(&mut h, |a| a.commit_dialog.is_none());
    h.run();
    let ran = clicked();
    assert_eq!(ran.len(), 2, "{ran:?}");
    assert_eq!(ran[1][..2], ["meld", "eeee0000"]);
    assert_eq!(
        std::fs::read_to_string(&ran[1][2]).unwrap(),
        "First, with more\n"
    );

    // Cancel and Esc meld nothing, and Esc leaves the view open.
    ask(&mut h, "AL eeee000 Older one");
    button(&h, "Cancel").click();
    h.run();
    assert!(h.state().meld.is_none());
    ask(&mut h, "AL eeee000 Older one");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().meld.is_none());
    assert!(h.state().repo_view.is_some());
    assert_eq!(clicked().len(), 2);

    // A merge has the rest of the menu, and is not melded.
    h.get_by_label("AL ccccddd Merge side").click_secondary();
    h.run();
    h.get_by_label("Apply to repositories\u{2026}");
    h.get_by_label("Reset to here");
    assert!(h.query_by_label(fixup).is_none());
}

/// A harness whose board shows these repositories, all read, as compact rows.
fn rows_harness(paths: &[&str], change: impl Fn(&mut App)) -> Harness<'static, App> {
    let backend = Arc::new(FakeBackend::default());
    *backend.snapshot.lock().unwrap() =
        Some(snapshot(Counts::default(), Upstream::None, &["main"]));
    let mut app = app_with(backend, None);
    app.cards = paths.iter().map(|path| card(path)).collect();
    app.config.compact = true;
    change(&mut app);
    let mut h = harness(app);
    h.run();
    settle(&mut h, |a| a.cards.iter().all(|c| c.snapshot().is_some()));
    h.run();
    h
}

#[test]
fn the_autofetch_button_switches_the_automatic_fetch_off_and_on() {
    let mut h = rows_harness(&["/r/alpha"], |app| app.config.compact = false);
    h.get_by_label("Autofetch: on").click();
    h.run();
    assert!(!h.state().config.autofetch, "the choice is a setting");
    h.get_by_label("Autofetch: off").click();
    h.run();
    assert!(h.state().config.autofetch);
    h.get_by_label("Autofetch: on");
}

#[test]
fn the_rows_button_switches_the_board_to_compact_rows_and_back() {
    let mut h = rows_harness(&["/r/alpha", "/r/beta-with-a-long-name"], |app| {
        app.config.compact = false;
    });
    let place = |h: &Harness<'static, App>, label: &str| h.get_by_label(label).rect();
    // Cards sit next to each other.
    assert!(place(&h, "alpha").right() < place(&h, "beta-with-a-long-name").left());
    assert!(h.state().gui.rows.is_empty());
    assert!(h.query_by_label("Cards").is_none());

    h.get_by_label("Rows").click();
    h.run();
    assert!(h.state().config.compact, "the choice is a setting");
    assert!(h.query_by_label("Rows").is_none());
    // One repository per row, under each other.
    let (alpha, beta) = (place(&h, "alpha"), place(&h, "beta-with-a-long-name"));
    assert!(
        (alpha.left() - beta.left()).abs() < 1.0,
        "{alpha:?} {beta:?}"
    );
    assert!(alpha.bottom() <= beta.top(), "{alpha:?} {beta:?}");
    assert_eq!(h.state().gui.rows.len(), 2);

    h.get_by_label("Cards").click();
    h.run();
    assert!(!h.state().config.compact);
    h.get_by_label("Rows");
    assert!(h.state().gui.rows.is_empty());
    assert!(place(&h, "alpha").right() < place(&h, "beta-with-a-long-name").left());
}

/// The cells of each of the three lines of a compact row.
fn row_lines(row: &crate::ui::app::RowPlace) -> [&[egui::Rect]; 3] {
    [&row.cells[0..1], &row.cells[1..6], &row.cells[6..11]]
}

#[test]
fn the_columns_of_compact_rows_line_up_and_a_row_is_as_wide_as_the_page() {
    let h = rows_harness(&["/r/alpha", "/r/beta-with-a-long-name"], |_| {});
    let rows = &h.state().gui.rows;
    assert_eq!(rows[0].path, PathBuf::from("/r/alpha"));
    assert_eq!(rows[1].path, PathBuf::from("/r/beta-with-a-long-name"));
    // The first line, then two lines of five columns.
    assert_eq!(rows[0].cells.len(), 11);
    for (upper, lower) in rows[0].cells.iter().zip(&rows[1].cells) {
        assert!(
            (upper.left() - lower.left()).abs() < 1.0,
            "{upper:?} {lower:?}"
        );
        assert!(
            (upper.width() - lower.width()).abs() < 1.0,
            "{upper:?} {lower:?}"
        );
    }
    for row in rows {
        let [first, second, third] = row_lines(row);
        // The first line is free text across the whole row.
        assert!((first[0].left() - row.rect.left()).abs() < 10.0);
        assert!((first[0].right() - row.rect.right()).abs() < 10.0);
        // Three lines under each other, each column right of the one
        // before it; the second and third line share their columns.
        assert!(first[0].bottom() <= second[0].top());
        assert!(second[0].bottom() <= third[0].top());
        for line in [second, third] {
            for pair in line.windows(2) {
                assert!(pair[0].right() <= pair[1].left() + 1.0, "{pair:?}");
                assert!((pair[0].top() - pair[1].top()).abs() < 0.5, "{pair:?}");
            }
        }
        for (upper, lower) in second.iter().zip(third) {
            assert!((upper.left() - lower.left()).abs() < 0.5);
        }
        assert!(row.rect.width() > 1100.0, "{:?}", row.rect);
        assert!(row.rect.right() <= 1200.0, "{:?}", row.rect);
    }
    // Rows sit closer together than cards do.
    assert!(rows[1].rect.top() - rows[0].rect.bottom() < 10.0);
    assert!(rows[0].rect.bottom() <= rows[1].rect.top());
    // The name, path and branch are on the first line.
    let line = row_lines(&rows[0])[0][0];
    for label in ["alpha", "main"] {
        let text = h.get_all_by_label(label).next().unwrap().rect();
        assert!(line.contains_rect(text), "{label}: {text:?} in {line:?}");
    }
}

#[test]
fn a_compact_row_splits_its_buttons_over_two_lines_and_its_favorites_over_two_rows() {
    use crate::domain::config::ButtonDef;
    use crate::domain::favorites::Favorite;
    let backend = Arc::new(FakeBackend::default());
    *backend.snapshot.lock().unwrap() =
        Some(snapshot(Counts::default(), Upstream::None, &["main"]));
    let mut app = app_with(backend.clone(), None);
    app.cards = vec![card("/r/alpha"), card("/r/beta")];
    app.config.compact = true;
    app.config.buttons = ["one", "two", "three"]
        .map(|name| ButtonDef::new(name, name))
        .to_vec();
    // Five favorites of alpha, none of beta.
    app.config.favorites = (1..=5)
        .map(|n| Favorite {
            name: format!("fav{n}"),
            color: "pink".into(),
            emoji: None,
            repos: vec![PathBuf::from("/r/alpha")],
        })
        .collect();
    let mut h = harness(app);
    h.run();
    settle(&mut h, |a| a.cards.iter().all(|c| c.snapshot().is_some()));
    h.run();

    // A button of the third line runs its own command; the toolbar has
    // one of that name too. (Before the Kawaii theme: a critter may stand
    // on it.)
    let alpha = h.state().gui.rows[0].rect;
    let three = h
        .get_all_by_role_and_label(egui::accesskit::Role::Button, "three")
        .map(|node| node.rect())
        .find(|rect| alpha.contains_rect(*rect))
        .unwrap();
    click_at(&mut h, three.center());
    h.run();
    let ran = |command: &str| {
        let runs = backend.runs.lock().unwrap();
        runs.contains(&(PathBuf::from("/r/alpha"), vec![command.to_owned()]))
    };
    settle(&mut h, |_| ran("three"));
    assert!(!ran("one") && !ran("two"));
    // A Kawaii button under the pointer grows.
    h.event(egui::Event::PointerGone);
    h.run();

    for kawaii in [false, true] {
        if kawaii {
            h.state_mut().config.theme = crate::domain::config::Theme::Kawaii;
            for _ in 0..4 {
                h.step();
            }
        }
        let rows = h.state().gui.rows.clone();
        let [_, second, third] = row_lines(&rows[0]);
        let inside = |cell: &egui::Rect, label: &str| {
            let found = h
                .get_all_by_role_and_label(egui::accesskit::Role::Button, label)
                .map(|node| node.rect())
                .find(|rect| rect.intersects(rows[0].rect))
                .unwrap_or_else(|| panic!("no {label} in the row"));
            assert!(
                cell.expand(0.5).contains_rect(found),
                "{label}: {found:?} in {cell:?}"
            );
            found
        };
        // Two buttons (half of three, rounded up) on the second line, the
        // third and the terminal button on the third.
        let one = inside(&second[0], "one");
        let two = inside(&second[0], "two");
        let three = inside(&third[0], "three");
        let terminal = inside(&third[0], ">_");
        assert!(one.right() < two.left() && three.right() < terminal.left());
        // Three favorites on top, two under them, all in the second line.
        let chips: Vec<egui::Rect> = (1..=5)
            .map(|n| inside(&second[1], &format!("fav{n}")))
            .collect();
        for top in &chips[..3] {
            for bottom in &chips[3..] {
                assert!(top.bottom() <= bottom.top(), "{top:?} {bottom:?}");
            }
        }
        assert!((chips[0].left() - chips[3].left()).abs() < 0.5);
        // The chips take no more height than the buttons: every line of
        // every row is as high as the others.
        assert!(
            (second[0].height() - third[0].height()).abs() < 0.5,
            "kawaii {kawaii}: {second:?} {third:?}"
        );
        assert!((rows[0].rect.height() - rows[1].rect.height()).abs() < 0.5);
    }
}

#[test]
fn long_texts_of_a_compact_row_are_cut_and_the_row_stays_inside_the_window() {
    use crate::domain::status::Head;
    let commit = crate::domain::repo::Commit {
        hash: "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d".into(),
        short: "1a2b3c4".into(),
        subject: "A subject that goes on and on ".repeat(6),
    };
    let branch = "feature/a-branch-name-that-goes-on-".repeat(6);
    let backend = Arc::new(FakeBackend::default());
    let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
    snap.commit = Some(commit);
    snap.status.head = Head::Branch(branch.clone());
    *backend.snapshot.lock().unwrap() = Some(snap.clone());
    let mut app = app_with(backend, None);
    app.cards = vec![card("/r/alpha"), card("/r/beta")];
    for card in &mut app.cards {
        card.probe = Some(Ok(snap.clone()));
    }
    app.config.compact = true;
    app.config.buttons = vec![crate::domain::config::ButtonDef::new("push", "push")];
    let mut h = harness(app);
    h.run();
    settle(&mut h, |a| a.cards.iter().all(|c| c.snapshot().is_some()));
    h.run();

    let rows = h.state().gui.rows.clone();
    for row in &rows {
        assert!(row.rect.right() <= 1200.0, "{:?}", row.rect);
        // Still three lines, the buttons where they are on any row.
        let [first, second, third] = row_lines(row);
        assert!(first[0].bottom() <= second[0].top());
        assert!(second[0].bottom() <= third[0].top());
        assert!(third[0].bottom() <= row.rect.bottom());
    }
    for button in h.get_all_by_role_and_label(egui::accesskit::Role::Button, "push") {
        let rect = button.rect();
        assert!(rect.right() < 600.0, "{rect:?}");
    }
    // The long texts end at the row's edge.
    for node in h.get_all_by_label_contains("1a2b3c4 A subject") {
        let rect = node.rect();
        assert!(rect.right() <= rows[0].rect.right(), "{rect:?}");
    }
    for node in h.get_all_by_label_contains("feature/a-branch") {
        let rect = node.rect();
        assert!(rect.right() <= rows[0].rect.right(), "{rect:?}");
    }
    // A click still copies the whole value.
    h.get_all_by_label_contains("feature/a-branch")
        .next()
        .unwrap()
        .click();
    h.step();
    assert_eq!(copied(&h), vec![branch]);
    h.run();
    h.get_all_by_label_contains("1a2b3c4 A subject")
        .next()
        .unwrap()
        .click();
    h.step();
    assert_eq!(
        copied(&h),
        vec!["1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d".to_owned()]
    );
}

#[test]
fn a_compact_row_does_what_its_card_does() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = marked_app(backend.clone(), &[]);
    app.config.compact = true;
    app.config.buttons = vec![crate::domain::config::ButtonDef::new("push", "push")];
    let mut h = harness(app);
    h.run();
    h.get_by_label("clean");
    h.get_by_label("no upstream");
    h.get_by_label("no tag");
    h.get_by_label("no remote");

    // A value copies itself and leaves the mark alone.
    for (label, copy) in [("repo", "repo"), ("main", "main"), ("/", "/repo")] {
        h.get_by_label(label).click();
        h.step();
        assert_eq!(copied(&h), vec![copy.to_owned()], "{label}");
        h.run();
    }
    assert!(h.state().marked.contains(&PathBuf::from("/repo")));

    // Empty room of the row takes the mark off and puts it back.
    let space = h.state().gui.rows[0].rect.right_center() - egui::vec2(12.0, 0.0);
    click_at(&mut h, space);
    assert!(h.state().marked.is_empty());
    click_at(&mut h, space);
    assert!(h.state().marked.contains(&PathBuf::from("/repo")));

    // The row's button runs in its repository, and the row says how it went.
    h.get_all_by_label("push").last().unwrap().click();
    h.run();
    settle(&mut h, |a| a.cards[0].last_command == Some(true));
    h.run();
    assert!(
        backend
            .runs
            .lock()
            .unwrap()
            .contains(&(PathBuf::from("/repo"), vec!["push".to_owned()]))
    );
    h.get_by_label("last command: ok");
    assert!(h.state().marked.contains(&PathBuf::from("/repo")));
}

#[test]
fn right_click_on_a_compact_row_opens_the_menu_of_its_card() {
    let mut app = marked_app(Arc::default(), &[]);
    app.config.compact = true;
    let mut h = harness(app);
    h.run();
    h.get_by_label("repo").click_secondary();
    h.run();
    h.get_by_label("Remove from board").click();
    h.run();
    assert!(h.state().cards.is_empty());
}

#[test]
fn compact_rows_of_the_kawaii_theme_stand_still_and_carry_critters_in_free_room() {
    use crate::domain::critters::Mood;
    // The long name is the last row: the names above it leave room in
    // their column.
    let mut paths: Vec<String> = (0..5).map(|i| format!("/r/repo{i}")).collect();
    paths.push("/r/zz-a-repository-with-a-long-name".to_owned());
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut h = rows_harness(&paths, |_| {});
    assert!(h.query_by_label("bunny").is_none());
    h.state_mut().config.theme = crate::domain::config::Theme::Kawaii;
    for _ in 0..4 {
        h.step();
    }
    let rows = h.state().gui.rows.clone();
    assert_eq!(rows.len(), 6);
    for row in &rows {
        assert_eq!(row.used.len(), row.cells.len());
        for (cell, used) in row.cells.iter().zip(&row.used) {
            assert!(*used <= cell.width() + 0.01, "{used} in {cell:?}");
        }
    }
    for pair in rows.windows(2) {
        assert!((pair[0].rect.left() - pair[1].rect.left()).abs() < 0.01);
        assert!(pair[0].rect.bottom() <= pair[1].rect.top());
    }

    // The bunny stands inside its row, and on no name, branch, state or
    // sync of any row.
    let bunny = h.get_by_label("bunny").rect();
    h.get_by_label("cat");
    let home = h.state().critters.critters[0].home.clone();
    let row = rows.iter().find(|row| row.path == home).unwrap();
    assert!(
        bunny.bottom() > row.rect.top() && bunny.bottom() <= row.rect.bottom() + 0.5,
        "{bunny:?} in {:?}",
        row.rect
    );
    assert!(
        row.rect.left() <= bunny.left() && bunny.right() <= row.rect.right(),
        "{bunny:?} in {:?}",
        row.rect
    );
    let body = bunny.shrink(0.5);
    let mut kept = vec!["main", "clean", "no upstream"];
    let names: Vec<String> = paths
        .iter()
        .map(|path| path.trim_start_matches("/r/").to_owned())
        .collect();
    kept.extend(names.iter().map(String::as_str));
    for label in kept {
        for text in h.query_all_by_label(label) {
            let text = text.rect();
            assert!(!body.intersects(text), "{label}: {bunny:?} on {text:?}");
        }
    }

    // A click on the bunny pets it; the row under it keeps its mark off.
    let at = bunny.center();
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.step();
    h.step();
    assert_eq!(h.state().critters.critters[0].mood, Mood::Pet);
    assert!(h.state().marked.is_empty(), "{:?}", h.state().marked);

    // A frame later every row is where it was.
    let rows = h.state().gui.rows.clone();
    h.step();
    for (before, after) in rows.iter().zip(&h.state().gui.rows) {
        assert!((before.rect.min - after.rect.min).length() < 0.01);
    }
}

#[test]
fn the_repository_view_has_the_card_buttons_on_its_head_line() {
    use crate::domain::config::ButtonDef;
    use crate::domain::details::Details;
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details::default());
    let mut app = marked_app(backend.clone(), &[]);
    app.config.buttons = vec![
        ButtonDef::new("oneline", "log -5 --oneline"),
        ButtonDef::new("tidy", "gc --quiet"),
    ];
    // The card under the view has the buttons too: it is filtered away.
    app.filter = "no card fits this".to_owned();
    let mut h = harness(app);
    h.run();
    view_open(&mut h);
    // The toolbar repeats the labels, under the view and two pixels off its
    // head line; the view's are on the line of Fetch, right of it.
    let in_view = |h: &Harness<'static, App>, label: &str| {
        let fetch = button(h, "Fetch").rect();
        h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
            .map(|node| node.rect())
            .find(|rect| {
                (rect.center().y - fetch.center().y).abs() < 1.0 && rect.left() > fetch.right()
            })
            .unwrap_or_else(|| panic!("no {label} on the head line"))
    };
    let first = in_view(&h, "oneline");
    let second = in_view(&h, "tidy");
    assert!(first.right() < second.left(), "in the order of the card");
    assert!(second.right() < button(&h, "Refresh").rect().left());

    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };
    let read = *backend.details_read.lock().unwrap();
    click_at(&mut h, second.center());
    settle(&mut h, |_| clicked().len() == 1);
    assert_eq!(clicked(), ["gc --quiet"]);
    assert!(!h.state().log.is_empty(), "the run is in the output panel");
    // The view is read again when the command is done.
    settle(&mut h, |_| *backend.details_read.lock().unwrap() > read);
    assert!(h.state().repo_view.is_some());
}

#[test]
fn the_repository_view_fetches_pulls_and_pushes_from_its_head_line() {
    use crate::domain::details::Details;
    use crate::domain::repo::Snapshot;
    use egui_kittest::kittest::NodeT;
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details::default());
    let mut app = marked_app(backend.clone(), &[]);
    app.config.buttons.clear();
    let mut h = harness(app);
    h.run();
    view_open(&mut h);
    // What git says first, then what the card knows: a probe in between
    // reads the same.
    let state = |h: &mut Harness<'static, App>, snap: Snapshot| {
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        settle(h, |a| !a.is_busy(std::path::Path::new("/repo")));
        h.run();
        h.state_mut().cards[0].probe = Some(Ok(snap));
        h.run();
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
    let off =
        |h: &Harness<'static, App>, label: &str| button(h, label).accesskit_node().is_disabled();
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };

    // The three are on the line of Refresh, in this order. A branch
    // without upstream in a repository without remote: only Fetch.
    let line = button(&h, "Refresh").rect().center().y;
    let rects = ["Fetch", "Pull", "Push"].map(|label| button(&h, label).rect());
    for rect in rects {
        assert!((rect.center().y - line).abs() < 6.0, "{rect:?}");
    }
    assert!(rects[0].right() < rects[1].left());
    assert!(rects[1].right() < rects[2].left());
    assert!(!off(&h, "Fetch"));
    assert!(off(&h, "Pull"));
    assert!(off(&h, "Push"));
    assert!(h.state().log.is_empty());
    button(&h, "Fetch").click();
    h.run();
    assert_eq!(h.state().log.len(), 1, "the fetch is in the output panel");

    // Behind: Pull fast-forwards, and there is nothing to push.
    state(&mut h, tracking(0, 2));
    assert!(off(&h, "Push"));
    let read = *backend.details_read.lock().unwrap();
    button(&h, "Pull").click();
    h.run();
    settle(&mut h, |_| clicked().len() == 1);
    assert_eq!(clicked()[0], "pull --ff-only");
    // The view is read again when the command is done.
    settle(&mut h, |_| *backend.details_read.lock().unwrap() > read);

    // Ahead: Push pushes.
    state(&mut h, tracking(1, 0));
    button(&h, "Push").click();
    h.run();
    settle(&mut h, |_| clicked().len() == 2);
    assert_eq!(clicked()[1], "push");

    // Both moved: Pull asks how. Esc runs nothing and leaves the view open.
    state(&mut h, tracking(2, 3));
    button(&h, "Pull").click();
    h.run();
    h.get_by_label("The branch and its upstream both moved");
    button(&h, "Rebase onto upstream");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().run_ask.is_none());
    assert!(h.state().repo_view.is_some());
    assert_eq!(clicked().len(), 2);
    button(&h, "Pull").click();
    h.run();
    button(&h, "Merge upstream").click();
    h.run();
    assert!(h.state().run_ask.is_none());
    settle(&mut h, |_| clicked().len() == 3);
    assert_eq!(clicked()[2], "pull --no-rebase --no-edit --autostash");

    // Parted: Push reads Force push, and asks first.
    state(&mut h, tracking(2, 3));
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "Push")
            .is_none()
    );
    button(&h, "Force push").click();
    h.run();
    assert!(h.state().confirm.is_some());
    h.get_by_label_contains("3 commits on origin/main are replaced.");
    assert_eq!(clicked().len(), 3, "nothing ran yet");
    button(&h, "Run").click();
    h.run();
    settle(&mut h, |_| clicked().len() == 4);
    assert_eq!(clicked()[3], "push --force-with-lease --force-if-includes");

    // A stopped operation leaves Fetch only.
    let mut stopped = tracking(1, 1);
    stopped.state = crate::domain::status::RepoState::Merging;
    state(&mut h, stopped);
    assert!(!off(&h, "Fetch"));
    assert!(off(&h, "Pull"));
    assert!(off(&h, "Push"));
}

#[test]
fn a_click_on_no_upstream_publishes_the_branch_of_that_card() {
    use crate::domain::repo::Snapshot;
    let backend = Arc::new(FakeBackend::default());
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    let repo = PathBuf::from("/repo");
    // What git says first, then what the card knows: a probe in between
    // reads the same.
    let state = |h: &mut Harness<'static, App>, snap: Snapshot| {
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        settle(h, |a| !a.is_busy(std::path::Path::new("/repo")));
        h.run();
        h.state_mut().cards[0].probe = Some(Ok(snap));
        h.run();
    };
    let new = |remotes: &[&str]| {
        let mut snap = snapshot(Counts::default(), Upstream::None, &["main"]);
        snap.remotes = remotes.iter().map(|name| remote(name, "")).collect();
        snap
    };
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };

    // On origin, at once; the click is the text's and leaves the mark.
    state(&mut h, new(&["fork", "origin"]));
    assert!(h.state().log.is_empty());
    h.get_by_label("no upstream").click();
    h.run();
    settle(&mut h, |_| clicked().len() == 1);
    assert_eq!(clicked()[0], "push -u origin HEAD");
    assert!(h.state().confirm.is_none(), "no question first");
    assert!(h.state().marked.contains(&repo));
    assert_eq!(h.state().log.len(), 1, "the run is in the output panel");

    // Several remotes and no origin: the question, over the board. Esc
    // runs nothing.
    state(&mut h, new(&["fork", "mirror"]));
    h.get_by_label("no upstream").click();
    h.run();
    assert!(h.state().run_ask.is_some());
    assert!(h.state().repo_view.is_none());
    h.get_by_label("Publish main to");
    button(&h, "fork");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().run_ask.is_none());
    assert_eq!(clicked().len(), 1);
    h.get_by_label("no upstream").click();
    h.run();
    button(&h, "mirror").click();
    h.run();
    assert!(h.state().run_ask.is_none());
    settle(&mut h, |_| clicked().len() == 2);
    assert_eq!(clicked()[1], "push -u mirror HEAD");
    assert!(h.state().marked.contains(&repo));

    // The compact row has the same text.
    state(&mut h, new(&["origin"]));
    h.state_mut().config.compact = true;
    h.run();
    h.get_by_label("no upstream").click();
    h.run();
    settle(&mut h, |_| clicked().len() == 3);
    assert_eq!(clicked()[2], "push -u origin HEAD");
    h.state_mut().config.compact = false;
    h.run();

    // No branch checked out: the text is plain, and its click marks the
    // card as any other.
    let mut detached = new(&["origin"]);
    detached.status.head = crate::domain::status::Head::Detached("abc1234".into());
    state(&mut h, detached);
    h.get_by_label("no upstream").click();
    h.run();
    assert!(!h.state().marked.contains(&repo));
    assert!(h.state().run_ask.is_none());
    assert_eq!(clicked().len(), 3);
}

#[test]
fn a_click_on_upstream_gone_takes_that_card_back_to_main() {
    use crate::domain::repo::Snapshot;
    use crate::domain::status::Head;
    let backend = Arc::new(FakeBackend::default());
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();
    let repo = PathBuf::from("/repo");
    // What git says first, then what the card knows: a probe in between
    // reads the same.
    let state = |h: &mut Harness<'static, App>, snap: Snapshot| {
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        settle(h, |a| !a.is_busy(std::path::Path::new("/repo")));
        h.run();
        h.state_mut().cards[0].probe = Some(Ok(snap));
        h.run();
    };
    // On the branch topic, whose upstream is gone.
    let gone = |heads: &[&str]| {
        let mut snap = snapshot(Counts::default(), Upstream::Gone, &["main", "topic"]);
        snap.status.head = Head::Branch("topic".into());
        snap.status.tracking = Some("origin/topic".into());
        snap.remotes = vec![remote("origin", "")];
        snap.remote_heads = heads.iter().map(|head| (*head).to_owned()).collect();
        snap
    };
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<String> {
        let runs = backend.runs.lock().unwrap();
        runs.iter()
            .map(|run| run.1.join(" "))
            .filter(|line| !line.starts_with("fetch"))
            .collect()
    };

    // At once, with no question; the click is the text's and leaves the
    // mark. The run is in the output panel, named by its commands.
    state(&mut h, gone(&["origin/main"]));
    assert!(h.state().log.is_empty());
    h.get_by_label("upstream gone").click();
    h.run();
    settle(&mut h, |_| clicked().len() == 1);
    assert_eq!(clicked()[0], "back origin topic Stop");
    assert!(h.state().confirm.is_none(), "no question first");
    assert!(h.state().marked.contains(&repo));
    assert_eq!(h.state().log.len(), 1);
    assert_eq!(
        h.state().log.last().map(|run| run.command.as_str()),
        Some("switch main && git pull --ff-only && git branch -d topic")
    );

    // The compact row has the same text; a clone that does not know the
    // main branch goes back too.
    state(&mut h, gone(&[]));
    h.state_mut().config.compact = true;
    h.run();
    h.get_by_label("upstream gone").click();
    h.run();
    settle(&mut h, |_| clicked().len() == 2);
    assert_eq!(clicked()[1], "back origin topic Stop");
    h.state_mut().config.compact = false;
    h.run();

    // The main branch itself lost its upstream: the text is plain, and
    // its click marks the card as any other.
    let mut main = gone(&["origin/main"]);
    main.status.head = Head::Branch("main".into());
    state(&mut h, main);
    h.get_by_label("upstream gone").click();
    h.run();
    assert!(!h.state().marked.contains(&repo));
    assert_eq!(clicked().len(), 2);
    assert_eq!(h.state().log.len(), 2);
}

#[test]
fn the_toolbar_marks_filters_publishes_and_goes_back_for_new_and_gone_branches() {
    use crate::domain::repo::Snapshot;
    use crate::domain::status::Head;
    use crate::ui::app::MarkBy;
    use egui_kittest::kittest::NodeT;
    let backend = Arc::new(FakeBackend::default());
    let mut app = marked_app(backend.clone(), &[]);
    app.cards.push(card("/other"));
    app.marked.clear();
    let mut h = harness(app);
    h.run();
    let repo = PathBuf::from("/repo");
    let other = PathBuf::from("/other");
    // What git says first, then what the cards know: a probe in between
    // reads the same, so both cards are in the same state.
    let state = |h: &mut Harness<'static, App>, snap: Snapshot| {
        *backend.snapshot.lock().unwrap() = Some(snap.clone());
        settle(h, |a| a.cards.iter().all(|card| !a.is_busy(&card.path)));
        h.run();
        for card in &mut h.state_mut().cards {
            card.probe = Some(Ok(snap.clone()));
        }
        h.run();
    };
    let mut new = snapshot(Counts::default(), Upstream::None, &["main"]);
    new.remotes = vec![remote("origin", "")];
    let mut gone = snapshot(Counts::default(), Upstream::Gone, &["main", "topic"]);
    gone.status.head = Head::Branch("topic".into());
    gone.status.tracking = Some("origin/topic".into());
    gone.remotes = vec![remote("origin", "")];
    gone.remote_heads = vec!["origin/main".to_owned()];
    let off =
        |h: &Harness<'static, App>, label: &str| button(h, label).accesskit_node().is_disabled();
    // The window fetches in the background too: that is not what was
    // clicked.
    let clicked = || -> Vec<(PathBuf, String)> {
        let runs = backend.runs.lock().unwrap();
        let mut clicked: Vec<_> = runs
            .iter()
            .map(|run| (run.0.clone(), run.1.join(" ")))
            .filter(|run| !run.1.starts_with("fetch"))
            .collect();
        clicked.sort();
        clicked
    };
    let toast = |h: &Harness<'static, App>| h.state().toasts.last().map(|t| t.text.clone());

    // No remote: neither new nor gone. Nothing is marked: nothing to run.
    h.get_by_label("new (0)");
    h.get_by_label("gone (0)");
    assert!(off(&h, "Publish"));
    assert!(off(&h, "Back to main"));

    // New branches: the mark button, the filter button with its count.
    state(&mut h, new);
    h.get_by_label("gone (0)");
    h.get_by_label("new").click_accesskit();
    h.run();
    assert_eq!(h.state().marked.len(), 2);
    h.get_by_label("new").click_secondary();
    h.run();
    assert!(
        h.state().marked.is_empty(),
        "a right click marks the others"
    );
    h.get_by_label("new (2)").click_accesskit();
    h.run();
    assert_eq!(h.state().status_filter, Some(MarkBy::New));
    assert_eq!(h.state().marked.len(), 2, "the filter marks what it shows");
    h.get_by_label("gone (0)").click_accesskit();
    h.run();
    assert_eq!(h.state().status_filter, Some(MarkBy::Gone));
    assert!(h.state().marked.is_empty());
    h.get_by_label("all (2)").click_accesskit();
    h.run();
    h.get_by_label("gone").click_secondary();
    h.run();
    assert_eq!(h.state().marked.len(), 2);

    // Back to main fits none of them; Publish runs in both, each as a
    // click on its `no upstream`.
    assert!(!off(&h, "Publish"));
    button(&h, "Back to main").click_accesskit();
    h.run();
    assert_eq!(
        toast(&h).as_deref(),
        Some("No marked repository has a gone upstream")
    );
    assert!(h.state().log.is_empty());
    button(&h, "Publish").click_accesskit();
    h.run();
    assert!(h.state().confirm.is_none() && h.state().run_ask.is_none());
    assert_eq!(h.state().log.len(), 2);
    settle(&mut h, |_| clicked().len() == 2);
    assert_eq!(
        clicked(),
        [
            (other.clone(), "push -u origin HEAD".to_owned()),
            (repo.clone(), "push -u origin HEAD".to_owned()),
        ]
    );

    // Gone upstreams: Publish fits none, Back to main runs in both and
    // asks nothing.
    state(&mut h, gone);
    h.get_by_label("gone (2)");
    h.get_by_label("new (0)");
    button(&h, "Publish").click_accesskit();
    h.run();
    assert_eq!(
        toast(&h).as_deref(),
        Some("No marked repository has a new branch")
    );
    assert_eq!(h.state().log.len(), 2);
    button(&h, "Back to main").click_accesskit();
    h.run();
    assert!(h.state().confirm.is_none() && h.state().run_ask.is_none());
    assert_eq!(h.state().log.len(), 4);
    assert_eq!(
        h.state().log.last().map(|run| run.command.as_str()),
        Some("switch main && git pull --ff-only && git branch -d topic")
    );
    settle(&mut h, |_| clicked().len() == 4);
    let back: Vec<_> = clicked()
        .into_iter()
        .filter(|run| run.1.starts_with("back"))
        .collect();
    assert_eq!(
        back,
        [
            (other, "back origin topic Skip".to_owned()),
            (repo, "back origin topic Skip".to_owned()),
        ]
    );
}

#[test]
fn the_teach_box_shows_what_runs_and_settings_switch_it_on_and_show_all_again() {
    let backend = Arc::new(FakeBackend::default());
    let mut h = harness(marked_app(backend.clone(), &[]));
    h.run();

    // Settings switch teach mode on; nothing is seen yet.
    h.state_mut().settings_open = true;
    h.run();
    h.get_by_label("Teach mode").click_accesskit();
    h.run();
    assert!(h.state().config.teach);
    h.state_mut().settings_open = false;
    h.run();

    // The teach box of a switch; Cancel runs nothing.
    h.state_mut()
        .run_entry("switch feature-a", PathBuf::from("/repo"));
    h.run();
    h.get_by_label("Switch to a branch");
    h.get_by_label("git switch feature-a");
    h.get_by_label("Switches to the branch and updates the working tree to it.");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(h.state().teach.is_none());
    assert!(backend.runs.lock().unwrap().is_empty());

    // Run runs it, and the action is seen.
    h.state_mut()
        .run_entry("switch feature-a", PathBuf::from("/repo"));
    h.run();
    h.get_by_label("Run").click();
    h.run();
    assert!(h.state().teach.is_none());
    settle(&mut h, |_| !backend.runs.lock().unwrap().is_empty());
    assert!(h.state().config.taught.contains("switch"));

    // Show all again in Settings.
    h.state_mut().settings_open = true;
    h.run();
    h.get_by_label("Show all again").click_accesskit();
    h.run();
    assert!(h.state().config.taught.is_empty());
}

#[test]
fn the_teach_box_over_the_commit_dialog_has_the_keys() {
    use crate::domain::details::{ChangeKind, Details, FileChange};
    use crate::domain::staging::FileState;
    let backend = Arc::new(FakeBackend::default());
    *backend.details.lock().unwrap() = Some(Details {
        files: vec![FileChange {
            path: "a.rs".into(),
            kind: ChangeKind::Modified,
        }],
        states: [(
            "a.rs".to_string(),
            FileState {
                index: 'M',
                worktree: '.',
            },
        )]
        .into_iter()
        .collect(),
        ..Details::default()
    });
    let mut app = marked_app(backend.clone(), &[]);
    app.config.teach = true;
    let mut h = harness(app);
    h.run();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| {
        a.repo_view.as_ref().is_some_and(|v| v.details.is_some())
    });
    h.state_mut().start_commit();
    h.run();
    h.state_mut().commit_dialog.as_mut().unwrap().text = "Fix it".into();
    h.state_mut().send_commit();
    h.run();
    assert!(h.state().teach.is_some());

    // Typing and Esc go to the teach box, not to the message.
    type_text(&mut h, "x");
    key(&mut h, Key::Escape);
    assert!(h.state().teach.is_none());
    let dialog = h.state().commit_dialog.clone().expect("the dialog stays");
    assert_eq!((dialog.text.as_str(), dialog.running), ("Fix it", None));
    assert!(backend.runs.lock().unwrap().is_empty());

    // Enter runs the commit.
    h.state_mut().send_commit();
    h.run();
    key(&mut h, Key::Enter);
    assert!(h.state().teach.is_none());
    settle(&mut h, |a| a.commit_dialog.is_none());
    assert_eq!(backend.runs.lock().unwrap().len(), 1);
}

#[test]
fn one_enter_answers_the_question_and_the_teach_box_waits_for_its_own() {
    let backend = Arc::new(FakeBackend::default());
    let mut app = marked_app(backend.clone(), &[]);
    app.config.teach = true;
    let step: Vec<String> = ["stash", "drop", "stash@{0}"].map(str::to_owned).to_vec();
    // The question of a built-in action: a stash drop asks first.
    app.confirm = Some(crate::app::PendingRun {
        command: step.join(" "),
        job: crate::domain::command::Job::Steps(vec![step]),
        repos: vec![PathBuf::from("/repo")],
        ask: Some(("Drop stash".into(), "Drop stash@{0}?".into())),
        commit_after: false,
        pick_after: false,
        lesson: Some(crate::domain::teach::Lesson::StashDrop),
    });
    let mut h = harness(app);
    h.run();
    h.get_by_label("Drop stash@{0}?");
    h.run();
    key(&mut h, Key::Enter);
    assert!(h.state().confirm.is_none());
    assert!(h.state().teach.is_some(), "the teach box waits");
    assert!(backend.runs.lock().unwrap().is_empty());
    key(&mut h, Key::Enter);
    assert!(h.state().teach.is_none());
    settle(&mut h, |_| !backend.runs.lock().unwrap().is_empty());
}

#[test]
fn a_click_on_dirty_in_the_branches_tab_goes_to_the_files_tab() {
    use crate::domain::details::RepoTab;
    let mut h = repo_view_app();
    let dirty = Counts {
        modified: 1,
        ..Counts::default()
    };
    h.state_mut().cards[0].probe = Some(Ok(snapshot(dirty, Upstream::None, &["main"])));
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Branches);
    h.run();
    settle(&mut h, |a| {
        matches!(a.repo_view.as_ref().unwrap().branches.log, Some(Ok(_)))
    });
    h.run();
    h.get_by_label("(dirty)").click();
    h.run();
    assert_eq!(h.state().repo_view.as_ref().unwrap().tab, RepoTab::Files);
}

#[test]
fn the_branches_tab_shows_local_branches_commits_and_remote_branches() {
    let mut h = repo_view_app();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.run();
    h.state_mut()
        .switch_repo_tab(crate::domain::details::RepoTab::Branches);
    h.run();
    settle(&mut h, |a| {
        matches!(a.repo_view.as_ref().unwrap().branches.log, Some(Ok(_)))
    });
    h.run();
    h.get_by_label("Local branches");
    h.get_by_label("Commits of main");
    // The main branch is there twice: here and on origin.
    assert_eq!(h.get_all_by_label("\u{26a0} main").count(), 2);
    h.get_by_label("topic \u{2b07}2");
    h.get_by_label("tip of main");
    h.get_by_label("Remote: origin");
    // The columns lie side by side: local, commits, remote.
    let local = h.get_by_label("Local branches").rect();
    let commits = h.get_by_label("Commits of main").rect();
    let remote = h.get_by_label("Remote: origin").rect();
    assert!(local.left() < commits.left() && commits.left() < remote.left());

    // A remote branch shows its commits in the middle.
    h.get_by_label("\u{267b} done").click();
    h.run();
    settle(&mut h, |a| {
        matches!(a.repo_view.as_ref().unwrap().branches.log, Some(Ok(_)))
    });
    h.run();
    h.get_by_label("Commits of origin/done");
    // The right column is split: the remote branches over the picked
    // commit, which says what to do while none is picked.
    h.get_by_label("Pick a commit to see it.");
    h.get_by_label("tip of origin/done").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
    h.run();
    assert!(h.query_by_label("Pick a commit to see it.").is_none());
    h.get_by_label("\u{267b} done");
    assert!(h.query_by_label("Back to origin").is_none());
    let remote = h.get_by_label("Remote: origin").rect();
    let pane = h.get_by_label("2 files changed").rect();
    assert!(remote.bottom() < pane.top() && (remote.left() - pane.left()).abs() < 20.0);

    // A right click on a branch opens its menu.
    h.get_by_label("topic \u{2b07}2").click_secondary();
    h.run();
    h.get_by_label("Fast-forward");
    h.get_by_label("Merge topic into current");
    h.get_by_label("Set tag\u{2026}");
    h.get_by_label("Rename\u{2026}").click();
    h.run();
    h.get_by_label("Rename topic");
    h.get_by_label("The remote branch origin/topic keeps its old name.");
}

/// The repository view on its Branches tab, its lists read.
fn branches_tab() -> Harness<'static, App> {
    let mut h = repo_view_app();
    h.state_mut().config.teach = false;
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.run();
    h.state_mut()
        .switch_repo_tab(crate::domain::details::RepoTab::Branches);
    h.run();
    settle(&mut h, |a| {
        matches!(a.repo_view.as_ref().unwrap().branches.log, Some(Ok(_)))
    });
    h.run();
    h
}

fn last_command(h: &Harness<'static, App>) -> Option<String> {
    h.state().log.last().map(|run| run.command.clone())
}

#[test]
fn f_fast_forwards_the_picked_local_branch_in_the_window() {
    let mut h = branches_tab();
    // The checked-out branch pulls.
    key(&mut h, Key::F);
    assert_eq!(last_command(&h).as_deref(), Some("pull --ff-only"));
    h.get_by_label("topic \u{2b07}2").click();
    h.run();
    key(&mut h, Key::F);
    assert_eq!(
        last_command(&h).as_deref(),
        Some("fetch origin topic:topic")
    );
}

#[test]
fn shift_r_renames_the_picked_local_branch_in_the_window() {
    let mut h = branches_tab();
    h.get_by_label("topic \u{2b07}2").click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::R);
    h.run();
    h.get_by_label("Rename topic");
}

#[test]
fn d_deletes_the_picked_branch_in_the_window() {
    let mut h = branches_tab();
    h.get_by_label("topic \u{2b07}2").click();
    h.run();
    key(&mut h, Key::D);
    assert_eq!(last_command(&h).as_deref(), Some("branch -d topic"));
    h.get_by_label("\u{267b} done").click();
    h.run();
    key(&mut h, Key::D);
    let (_, question) = h.state().confirm.clone().unwrap().ask.unwrap();
    assert!(question.contains("done on origin"), "{question}");
}

#[test]
fn the_keys_leave_a_picked_branch_be_while_its_column_shows_tags() {
    let mut h = branches_tab();
    h.get_by_label("topic \u{2b07}2").click();
    h.run();
    h.get_all_by_label("Tags").next().unwrap().click();
    h.run();
    let runs = h.state().log.len();
    key(&mut h, Key::D);
    key(&mut h, Key::F);
    assert_eq!(h.state().log.len(), runs, "nothing ran");
    assert!(h.state().confirm.is_none());
}

#[test]
fn the_branches_tab_switches_its_columns_to_tags_in_the_window() {
    let mut h = branches_tab();
    // The left column's switch.
    h.get_all_by_label("Tags").next().unwrap().click();
    h.run();
    h.get_by_label("Local tags");
    h.get_by_label("v1").click_secondary();
    h.run();
    h.get_by_label("Checkout (detached)");
    h.get_by_label("Copy name");
    // `t` flips the column of the picked tag back.
    h.get_all_by_label("v1").next().unwrap().click();
    h.run();
    key(&mut h, Key::T);
    h.get_by_label("Local branches");
    // The right column asks its remote.
    h.get_all_by_label("Tags").nth(1).unwrap().click();
    h.run();
    settle(&mut h, |a| {
        a.repo_view
            .as_ref()
            .is_some_and(|v| v.branches.remote_tag_list.is_some())
    });
    h.run();
    // `d` deletes the picked tag on the remote, after asking.
    h.get_by_label("v2").click();
    h.run();
    key(&mut h, Key::D);
    assert_eq!(
        h.state().confirm.clone().unwrap().command,
        "push origin --delete refs/tags/v2"
    );
    h.state_mut().cancel_run();
    h.run();
    h.get_by_label("v2").click_secondary();
    h.run();
    h.get_by_label("Delete on origin\u{2026}");
}

#[test]
fn a_commit_in_the_branches_tab_has_the_commit_menu_of_the_commits_tab() {
    use crate::domain::details::{RepoTab, parse_log};
    let mut h = repo_view_app();
    h.state_mut().config.teach = false;
    h.state_mut().cards[0].probe = Some(Ok(snapshot(Counts::default(), Upstream::None, &["main"])));
    view_open(&mut h);
    h.state_mut().switch_repo_tab(RepoTab::Branches);
    h.run();
    settle(&mut h, |a| {
        matches!(a.repo_view.as_ref().unwrap().branches.log, Some(Ok(_)))
    });
    // The fake history of a branch is one commit named as the branch: the
    // tip of main is the newest commit of the Commits tab too.
    if let Some(Ok(details)) = &mut h.state_mut().repo_view.as_mut().unwrap().details {
        details.commits = parse_log(
            "main\tmain\tAda Lovelace\t1700000000\t2023-11-14 22:13\t\tTip\tbbbb\n\
             bbbb\tbbbb\tAda Lovelace\t1600000000\t2020-09-13 12:26\t\tBase\t\n",
        );
    }
    h.run();
    h.get_by_label("tip of main").click_secondary();
    h.run();
    for entry in [
        "Apply to repositories\u{2026}",
        "Amend\u{2026}",
        "Revert",
        "Reword\u{2026}",
        "Drop\u{2026}",
        "Reset to here",
        "Set tag\u{2026}",
    ] {
        h.get_by_label(entry);
    }
    h.get_by_label("Revert").click();
    h.run();
    settle(&mut h, |a| !a.log.is_empty());
    assert_eq!(
        h.state().log.last().map(|run| run.command.as_str()),
        Some("revert --no-edit main")
    );
}

#[test]
fn a_parent_the_commit_list_does_not_hold_is_marked_in_the_graph() {
    use crate::domain::details::{DiffTarget, RepoTab};
    let mut h = repo_view_app();
    commits_open(&mut h);
    // aa03 is in the folded run of plain commits under the tip of main.
    h.state_mut().go_to_parent("aa03");
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().graph.is_some());
    h.run();
    let view = h.state().repo_view.as_ref().unwrap();
    assert_eq!(view.tab, RepoTab::Graph);
    assert_eq!(view.selected, Some(DiffTarget::Commit("aa03".into())));
    assert!(view.graph_open.contains("aa02"), "its run is unfolded");
    assert!(view.reveal.is_none(), "the graph took the mark");
    h.get_by_label("Plain two");
}

#[test]
fn a_commit_s_menu_sets_a_tag_lightweight_without_a_message() {
    let mut h = repo_view_app();
    commits_open(&mut h);
    h.get_by_label("AL aaaabbb Fix the thing").click_secondary();
    h.run();
    h.get_by_label("Set tag\u{2026}").click();
    h.run();
    h.get_by_label("Set tag on aaaabbb");
    // No remote: nothing to push to.
    assert!(h.query_by_label_contains("Also push to").is_none());
    h.state_mut().tag_prompt.as_mut().unwrap().name = "v1".into();
    h.run();
    h.get_by_label("Set tag").click();
    h.run();
    assert!(h.state().tag_prompt.is_none());
    settle(&mut h, |a| !a.log.is_empty());
    assert_eq!(
        h.state().log.last().map(|run| run.command.as_str()),
        Some("tag v1 aaaabbbb")
    );
}

#[test]
fn a_drag_over_the_branches_commit_pane_copies_on_release() {
    use egui::PointerButton::Primary;
    let mut h = repo_view_app();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.run();
    h.state_mut()
        .switch_repo_tab(crate::domain::details::RepoTab::Branches);
    h.run();
    settle(&mut h, |a| {
        matches!(a.repo_view.as_ref().unwrap().branches.log, Some(Ok(_)))
    });
    h.run();
    h.get_by_label("tip of main").click();
    h.run();
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().diff.is_some());
    h.event(egui::Event::PointerGone);
    h.run();
    let text = h
        .get_by_label("Fix the thing\n\nBecause it was broken.")
        .rect();
    // As in Commits ([mgit-1096](https://github.com/paxel/multigit/issues/181)).
    let from = text.left_top() + egui::vec2(0.5, 6.0);
    let to = egui::pos2(text.right() - 1.0, from.y);
    send(&mut h, vec![egui::Event::PointerMoved(from)]);
    send(&mut h, vec![pointer_button(from, Primary, true)]);
    send(&mut h, vec![egui::Event::PointerMoved(to)]);
    send(&mut h, vec![pointer_button(to, Primary, false)]);
    assert!(text_is_marked(&h));
    assert_eq!(copied(&h), vec!["Fix the thing".to_owned()]);
}

#[test]
fn lines_of_the_files_pane_are_picked_staged_and_offered_on_a_right_click() {
    use crate::domain::details::{ChangeKind, DiffTarget, FileChange, RepoTab};
    use crate::domain::staging::{Section, join_sections};
    use egui::PointerButton::Secondary;
    let mut h = repo_view_app();
    h.state_mut().open_repo_view(std::path::Path::new("/repo"));
    settle(&mut h, |a| a.repo_view.as_ref().unwrap().details.is_some());
    h.state_mut().switch_repo_tab(RepoTab::Files);
    let show = |h: &mut Harness<'static, App>| {
        let view = h.state_mut().repo_view.as_mut().unwrap();
        view.selected = Some(DiffTarget::File(FileChange {
            path: "src/main.rs".into(),
            kind: ChangeKind::Modified,
        }));
        view.diff = Some(Ok(join_sections(
            "@@ -1 +1,3 @@\n one\n+two\n+three\n",
            "@@ -1 +1,2 @@\n one\n+zero\n",
        )));
        h.run();
    };
    show(&mut h);
    h.get_by_label("Unstaged");
    h.get_by_label("Staged");
    // A click picks a changed line, Shift+click the lines up to it.
    h.get_by_label("+two").click();
    h.run();
    let picked = |h: &Harness<'static, App>| {
        h.state()
            .repo_view
            .as_ref()
            .unwrap()
            .picked_lines
            .clone()
            .map(|p| (p.section, p.lines.into_iter().collect::<Vec<_>>()))
    };
    assert_eq!(picked(&h), Some((Some(Section::Unstaged), vec![2])));
    // A right click past the text menu: the lines' menu.
    let at = h.get_by_label("+three").rect().center();
    filtered_click(&mut h, at, Secondary);
    h.run();
    assert!(h.state().gui.text_menu.is_none());
    for label in [
        "Stage lines",
        "Stage hunk",
        "Discard lines",
        "Discard hunk",
        "Copy lines",
        "Edit",
    ] {
        h.get_by_label(label);
    }
    assert!(h.query_by_label("Unstage hunk").is_none());
    // Discarding asks first.
    h.get_by_label("Discard lines").click();
    h.run();
    let (heading, question) = h.state().confirm.clone().unwrap().ask.unwrap();
    assert_eq!(heading, "Discard lines");
    assert!(
        question.contains("1 changed line of src/main.rs"),
        "{question}"
    );
    assert_eq!(picked(&h), None);
    // Under the question Space and `d` are not the pane's.
    show(&mut h);
    h.state_mut().pick_section_line(Section::Unstaged, 3, false);
    h.run();
    h.key_press(Key::Space);
    h.run();
    assert_eq!(picked(&h), Some((Some(Section::Unstaged), vec![3])));
    assert_eq!(h.state().confirm.clone().unwrap().ask.unwrap().1, question);
    h.state_mut().confirm = None;
    // Without it Space stages the picked line.
    h.run();
    h.key_press(Key::Space);
    h.run();
    assert_eq!(picked(&h), None);
    assert!(h.state().confirm.is_none());
}
