//! What the terminal's menus can ask for, and doing it.

use super::App;
use super::favorites;
use super::folders;
use super::state::Mode;
use super::widgets::{Input, Item, Menu};
use crate::domain::back::LocalChanges;
use crate::domain::board::SortKey;
use crate::domain::remote::remote_of;
use crate::domain::status::Head;
use crate::domain::switch::{branch_choices, new_branch_command, remote_choices, tag_choices};
use std::path::{Path, PathBuf};

/// An entry's deed.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// A heading or a greyed entry.
    Nothing,
    Sort(SortKey),
    /// Card button `n` on every marked row.
    ButtonOnMarked(usize),
    /// Publish the branch of every marked row that has a new one.
    PublishMarked,
    /// Take every marked row whose upstream is gone back to main.
    BackMarked,
    /// Card button `n` in the repository of the open view.
    Button(usize),
    /// Leave the repository view for the board.
    LeaveView,
    /// Put this text on the clipboard.
    Copy(String),
    /// Copy the whole fetch error of this row and take it off the row.
    CopyFetchError(PathBuf),
    /// Run these git arguments in this one repository.
    Run(PathBuf, String),
    /// The list of branches to switch this repository to.
    Branches(PathBuf),
    /// Ask for the name of a new branch in this repository.
    NewBranch(PathBuf),
    /// The list of tags to switch this repository to.
    Tags(PathBuf),
    /// The remotes this repository's branch can track.
    Remotes(PathBuf),
    /// Publish the branch of this repository: push it and set its upstream.
    Publish(PathBuf),
    /// Take this repository back to main from a branch whose upstream is
    /// gone: switch, pull, delete the merged branch.
    BackToMain(PathBuf),
    /// What can be done with this favorite.
    Favorite(usize),
    /// Show only this favorite's rows, or all again.
    ToggleFavorite(usize),
    /// The form for this favorite.
    EditFavorite(usize),
    /// The form for a new favorite of these repositories.
    NewFavorite(Vec<PathBuf>),
    AddToFavorite(usize, Vec<PathBuf>),
    RemoveFromFavorite(usize, Vec<PathBuf>),
    DeleteFavorite(usize),
    /// The read-only view of this repository.
    Open(PathBuf),
    /// Go to this parent of the shown commit.
    GoToCommit(String),
    /// A card button with this label and these arguments at the end.
    AddButton(String, String),
    /// Off the board; nothing on disk is touched.
    Remove(Vec<PathBuf>),
    /// Off the board and remembered, so a scan leaves them out.
    Hide(Vec<PathBuf>),
    /// Stage, unstage or discard the file or folder at this path in the
    /// repository view.
    File(crate::domain::staging::FileAct, String),
    /// Solve the conflicted file at this path of the repository view with
    /// one side's version.
    Take(crate::domain::stopped::Side, String),
    /// Ask for the message of a stash of the file or folder at this path.
    StartStash(String),
    /// Edit the file at this path of the repository view.
    Edit(String),
    /// Stage, unstage or discard these lines (places in the diff of the
    /// act's section) of the file picked in the Files tab.
    Lines(
        crate::domain::staging::LinesAct,
        std::collections::BTreeSet<usize>,
    ),
    /// Check out a branch or a commit of the Graph tab.
    Checkout(crate::domain::checkout::Checkout),
    /// Apply, pop or drop the stash git names so.
    Stash(crate::domain::staging::StashAct, String),
    /// Apply this commit of the repository view to other repositories.
    Apply(String),
    /// Reset the branch of the repository view to this commit.
    Reset(crate::domain::rewrite::ResetMode, String),
    /// What this key does in the repository view.
    Key(ratatui::crossterm::event::KeyCode),
    /// Give the keys to the repository view's right pane and pick this row
    /// of it.
    PaneRow(usize),
    /// What a branch's menu entry in the Branches tab says.
    Branch(crate::domain::branches::BranchAct),
    /// Show the branches of this remote in the Branches tab.
    PickRemote(String),
    /// Ask for the name and URL of a new remote.
    StartAddRemote,
    /// Remove this remote, after asking.
    RemoveRemote(String),
    /// Rename the local branch to the new name; with `true` its remote
    /// branch too.
    RenameBranch(String, String, bool),
    /// What a tag entry says.
    Tag(crate::domain::tags::TagAct),
    /// Set the tag on the commit, with its message; with `true` push it too.
    SetTag(String, String, String, bool),
}

/// What a line typed into a [`Prompt`] is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptFor {
    /// The name of a new branch in this repository.
    NewBranch(PathBuf),
    /// A folder to add: a repository, or one to scan for repositories.
    AddFolder,
    /// The label of card button `n`.
    ButtonLabel(usize),
    /// The git arguments of card button `n`.
    ButtonArgs(usize),
    /// The message of a stash of the file or folder at this path.
    Stash(String),
    /// The editor command.
    Editor,
    /// The expression that finds the commit ID in the branch name.
    CommitIdPattern,
    /// The commit message template.
    CommitTemplate,
    /// The new name of this local branch.
    RenameBranch(String),
    /// A new remote: its name and URL, a space between.
    AddRemote,
    /// A new tag on this commit: its name, then its message.
    SetTag(String),
}

/// A question that wants a line of text.
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub title: String,
    pub input: Input,
    pub purpose: PromptFor,
}

/// The answer to a prompt.
pub fn answer(app: &mut App, purpose: PromptFor, text: &str) {
    match purpose {
        PromptFor::NewBranch(path) => {
            if let Some(command) = new_branch_command(text) {
                app.run_entry(&command, path);
            }
        }
        PromptFor::ButtonLabel(index) => {
            if let Some(button) = app.config.buttons.get_mut(index) {
                button.label = text.to_owned();
            }
        }
        PromptFor::ButtonArgs(index) => {
            if let Some(button) = app.config.buttons.get_mut(index) {
                button.args = text.to_owned();
            }
        }
        PromptFor::Stash(path) => app.stash_files(&path, text),
        PromptFor::RenameBranch(old) => renamed(app, &old, text),
        PromptFor::SetTag(hash) => tag_named(app, &hash, text),
        PromptFor::AddRemote => {
            let mut parts = text.split_whitespace();
            let (name, url) = (
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
            );
            app.add_remote(name, url);
        }
        PromptFor::Editor => app.config.editor = text.trim().to_owned(),
        PromptFor::CommitIdPattern => app.config.commit_id_pattern = text.trim().to_owned(),
        // The template keeps its blanks: `[{id}] ` ends in one.
        PromptFor::CommitTemplate => app.config.commit_template = text.to_owned(),
        PromptFor::AddFolder => {
            if text.trim().is_empty() {
                return;
            }
            let (home, cwd) = places();
            let folder = folders::expand(text, home.as_deref(), &cwd);
            match folder.canonicalize() {
                Ok(folder) if folder.is_dir() => app.add_folder(&folder),
                _ => app.toast(format!("No folder {}", folder.display())),
            }
        }
    }
}

/// The home folder and the folder multigit was started in.
pub fn places() -> (Option<PathBuf>, PathBuf) {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from);
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    (home, cwd)
}

/// Do what a picked entry asks for.
pub fn perform(app: &mut App, action: Action) {
    match action {
        Action::Nothing => {}
        Action::Sort(key) => app.sort = key,
        Action::ButtonOnMarked(index) => app.run_button_on_marked(index),
        Action::PublishMarked => app.publish_marked(),
        Action::BackMarked => app.back_marked(),
        Action::Button(index) => app.run_button_in_view(index),
        Action::LeaveView => super::repo::leave(app),
        Action::Copy(text) => copy(app, text),
        Action::CopyFetchError(path) => {
            if let Some(text) = app.take_fetch_error(&path) {
                copy(app, text);
            }
        }
        Action::Run(path, command) => app.run_entry(&command, path),
        Action::Branches(path) => {
            let menu = switch_menu(app, &path, true);
            app.gui.mode = Mode::Menu(menu);
        }
        Action::Tags(path) => {
            let menu = switch_menu(app, &path, false);
            app.gui.mode = Mode::Menu(menu);
        }
        Action::NewBranch(path) => {
            app.gui.mode = Mode::Prompt(Prompt {
                title: "new branch from the checked-out commit".to_owned(),
                input: Input::default(),
                purpose: PromptFor::NewBranch(path),
            });
        }
        Action::Remotes(path) => {
            let menu = remote_menu(app, &path);
            app.gui.mode = Mode::Menu(menu);
        }
        Action::Publish(path) => app.publish(&path),
        Action::BackToMain(path) => {
            app.back_to_main(&path, LocalChanges::Stop);
        }
        Action::Favorite(index) => {
            let menu = favorites::of(app, index);
            app.gui.mode = Mode::Menu(menu);
        }
        Action::ToggleFavorite(index) => app.toggle_favorite(index),
        Action::EditFavorite(index) => {
            app.edit_favorite(index);
            open_form(app);
        }
        Action::NewFavorite(repos) => {
            app.new_favorite(repos);
            open_form(app);
        }
        Action::AddToFavorite(index, repos) => app.add_to_favorite(index, &repos),
        Action::RemoveFromFavorite(index, repos) => app.remove_from_favorite(index, &repos),
        Action::DeleteFavorite(index) => app.delete_favorite(index),
        Action::Open(path) => app.open_repo_view(&path),
        Action::AddButton(label, args) => app
            .config
            .buttons
            .push(crate::domain::config::ButtonDef::new(&label, &args)),
        Action::GoToCommit(hash) => app.go_to_parent(&hash),
        Action::Remove(repos) => app.remove_cards(&repos),
        Action::Hide(repos) => app.hide_cards(&repos),
        Action::File(act, path) => app.file_act(act, &path),
        Action::Take(side, path) => app.take_side(side, &path),
        Action::StartStash(path) => {
            app.gui.mode = Mode::Prompt(Prompt {
                title: format!("stash {path}: message (empty: git's own)"),
                input: Input::new(path.clone()),
                purpose: PromptFor::Stash(path),
            });
        }
        Action::Stash(act, name) => app.stash_act(act, &name),
        Action::Edit(path) => app.edit_file(&path),
        Action::Lines(act, lines) => {
            // The rows change with the act, and may keep their count.
            super::selection::clear(app);
            app.lines_act(act, &lines);
        }
        Action::Checkout(way) => app.check_out(way),
        Action::Apply(hash) => {
            app.start_apply(&hash);
            app.gui.view_cursor.clear();
            app.gui.pane_focus = false;
        }
        Action::Reset(mode, hash) => app.reset_to(mode, &hash),
        Action::Key(code) => super::repo::key(app, super::widgets::plain(code)),
        Action::PaneRow(index) => super::repo::pick_pane_row(app, index),
        Action::Branch(act) => super::branches::act(app, act),
        Action::PickRemote(remote) => app.pick_remote(&remote),
        Action::StartAddRemote => {
            app.gui.mode = Mode::Prompt(Prompt {
                title: "add remote: name and URL, like upstream https://host/repo.git".to_owned(),
                input: Input::default(),
                purpose: PromptFor::AddRemote,
            });
        }
        Action::RemoveRemote(remote) => app.remove_remote(&remote),
        Action::RenameBranch(old, new, remote_too) => app.rename_branch(&old, &new, remote_too),
        Action::Tag(crate::domain::tags::TagAct::Set(hash)) => {
            let short: String = hash.chars().take(7).collect();
            app.gui.mode = Mode::Prompt(Prompt {
                title: format!("tag {short}: name, then the message (none: a lightweight tag)"),
                input: Input::default(),
                purpose: PromptFor::SetTag(hash),
            });
        }
        Action::Tag(crate::domain::tags::TagAct::CopyName(name)) => copy(app, name),
        Action::Tag(tag_act) => app.tag_act(tag_act),
        Action::SetTag(hash, name, message, push) => app.set_tag(&hash, &name, &message, push),
    }
}

/// The tag entries of the commit `hash`, as menu items.
pub fn tag_items(app: &App, hash: &str) -> Vec<Item> {
    app.tag_entries_of(hash)
        .into_iter()
        .map(|e| Item::new(e.label, Action::Tag(e.act)))
        .collect()
}

/// The name and message of a new tag were typed: with a remote, a menu
/// asks whether it goes there too.
fn tag_named(app: &mut App, hash: &str, text: &str) {
    let text = text.trim();
    let (name, message) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let (hash, name, message) = (hash.to_owned(), name.to_owned(), message.trim().to_owned());
    match app.view_tag_remote() {
        Some(remote) if crate::domain::tags::bad_tag(&name).is_none() => {
            let items = vec![
                Item::new(
                    format!("Set tag {name} here only"),
                    Action::SetTag(hash.clone(), name.clone(), message.clone(), false),
                ),
                Item::new(
                    format!("Set tag {name} and push it to {remote}"),
                    Action::SetTag(hash, name.clone(), message, true),
                ),
            ];
            app.gui.mode = Mode::Menu(Menu::new(format!("tag {name}"), items));
        }
        _ => app.set_tag(&hash, &name, &message, false),
    }
}

/// "Rename…" on a local branch: the question for its new name.
pub fn start_rename(app: &mut App, old: &str) {
    app.gui.mode = Mode::Prompt(Prompt {
        title: format!("rename {old} to"),
        input: Input::new(old.to_owned()),
        purpose: PromptFor::RenameBranch(old.to_owned()),
    });
}

/// The new name of `old` was typed: a branch with an upstream asks
/// whether the remote branch is renamed too.
fn renamed(app: &mut App, old: &str, new: &str) {
    let upstream = app
        .branches_data()
        .and_then(|d| d.local(old))
        .and_then(|b| b.upstream.clone());
    match upstream {
        Some(upstream) => {
            let (old, new) = (old.to_owned(), new.trim().to_owned());
            let items = vec![
                Item::new(
                    format!("Rename here only ({upstream} keeps its name)"),
                    Action::RenameBranch(old.clone(), new.clone(), false),
                ),
                Item::new(
                    format!("Rename {upstream} too"),
                    Action::RenameBranch(old, new, true),
                ),
            ];
            app.gui.mode = Mode::Menu(Menu::new("the remote branch keeps its old name", items));
        }
        None => app.rename_branch(old, new, false),
    }
}

/// Open the favorite form on what `app.favorite_dialog` holds.
fn open_form(app: &mut App) {
    if let Some(dialog) = &app.favorite_dialog {
        app.gui.mode = Mode::Favorite(favorites::Form {
            field: favorites::Field::Name,
            name: Input::new(dialog.draft.name.clone()),
        });
    }
}

/// The branches (`branches`) or tags to switch `path` to, newest first,
/// with a filter field.
fn switch_menu(app: &App, path: &Path, branches: bool) -> Menu {
    let snap = app
        .cards
        .iter()
        .find(|c| c.path == path)
        .and_then(|c| c.snapshot());
    let choices = match snap {
        Some(snap) if branches => branch_choices(&snap.dated, &snap.refs.remotes),
        Some(snap) => tag_choices(&snap.dated),
        None => Vec::new(),
    };
    let items = choices
        .into_iter()
        .map(|c| Item::new(c.label, Action::Run(path.to_path_buf(), c.command)))
        .collect();
    let (title, none) = if branches {
        ("switch to", "no other branch")
    } else {
        ("switch to tag", "no tags")
    };
    Menu::new(title, items).filtered(none)
}

/// The remotes the branch of `path` can be made to track.
fn remote_menu(app: &App, path: &Path) -> Menu {
    let Some(snap) = app
        .cards
        .iter()
        .find(|c| c.path == path)
        .and_then(|c| c.snapshot())
    else {
        return Menu::new("remotes", vec![Item::disabled("no status yet")]);
    };
    let branch = match &snap.status.head {
        Head::Branch(branch) => Some(branch.as_str()),
        Head::Unborn(_) | Head::Detached(_) => None,
    };
    let tracked = snap
        .status
        .tracking
        .as_deref()
        .and_then(|upstream| remote_of(&snap.remotes, upstream))
        .map(|remote| remote.name.as_str());
    let items: Vec<Item> = remote_choices(branch, tracked, &snap.remotes, &snap.dated)
        .into_iter()
        .map(|choice| {
            let label = if choice.current {
                format!("{} (tracked)", choice.label)
            } else {
                choice.label
            };
            match choice.command {
                Some(command) => Item::new(label, Action::Run(path.to_path_buf(), command)),
                None => Item::disabled(label),
            }
        })
        .collect();
    let title = branch.map_or("remotes".to_owned(), |b| format!("remote of {b}"));
    if items.is_empty() {
        return Menu::new(title, vec![Item::disabled("no remote")]);
    }
    Menu::new(title, items)
}

/// Send `text` to the terminal's clipboard with the next frame.
pub fn copy(app: &mut App, text: String) {
    let shown: String = text
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(40)
        .collect();
    let more = if shown.len() < text.len() {
        "\u{2026}"
    } else {
        ""
    };
    app.toast(format!("Copied {shown}{more}"));
    app.gui.copies.push(text);
}
