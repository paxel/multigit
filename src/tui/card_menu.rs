//! The card's menu in the terminal: what a right click on a card offers in
//! the window, and the card's texts to copy.

use super::App;
use super::actions::Action;
use super::board::repositories;
use super::widgets::{Item, Menu};
use crate::domain::back::can_go_back;
use crate::domain::naming::title;
use crate::domain::status::Head;
use crate::domain::sync::can_publish;
use std::path::Path;

/// The menu of the row of `path`. It acts on that row, or on all marked
/// rows when it is marked; copying is about that row alone.
pub fn card_menu(app: &App, path: &Path) -> Menu {
    let targets = app.menu_targets(path);
    let heading = if targets.len() == 1 {
        title(path)
    } else {
        repositories(targets.len())
    };
    let mut items = Vec::new();
    let own = path.to_path_buf();
    let ready = app
        .cards
        .iter()
        .any(|c| c.path == path && c.snapshot().is_some());
    if ready {
        // These act on this one repository, marked or not, as on its card.
        items.push(Item::new(
            "Switch to\u{2026}",
            Action::Branches(own.clone()),
        ));
        items.push(Item::new(
            "Create new branch\u{2026}",
            Action::NewBranch(own.clone()),
        ));
        items.push(Item::new(
            "Switch to tag\u{2026}",
            Action::Tags(own.clone()),
        ));
        items.push(Item::new(
            "Track remote\u{2026}",
            Action::Remotes(own.clone()),
        ));
    }
    let card = app.cards.iter().find(|c| c.path == path);
    let snapshot = card.and_then(|c| c.snapshot());
    let merged = card.and_then(|c| c.merged.as_ref());
    if snapshot.is_some_and(can_publish) {
        // The click on the row's `no upstream`, for the keys.
        items.push(Item::new("Publish", Action::Publish(own)));
    } else if snapshot.is_some_and(|snap| can_go_back(snap, merged)) {
        // The click on the row's `upstream gone` or `merged #12`, for the keys.
        items.push(Item::new("Back to main", Action::BackToMain(own)));
    }
    for (i, favorite) in app.config.favorites.iter().enumerate() {
        items.push(Item::new(
            format!("Add to {}", favorite.label()),
            Action::AddToFavorite(i, targets.clone()),
        ));
    }
    items.push(Item::new(
        "New favorite\u{2026}",
        Action::NewFavorite(targets.clone()),
    ));
    for (i, favorite) in app.config.favorites.iter().enumerate() {
        if targets.iter().any(|t| favorite.contains(t)) {
            items.push(Item::new(
                format!("Remove from {}", favorite.label()),
                Action::RemoveFromFavorite(i, targets.clone()),
            ));
        }
    }
    items.push(Item::new("Open", Action::Open(path.to_path_buf())));
    items.push(Item::new("Hide", Action::Hide(targets.clone())));
    items.push(Item::new("Remove from board", Action::Remove(targets)));
    items.extend(copy_items(app, path));
    Menu::new(heading, items)
}

fn copy(label: impl Into<String>, text: impl Into<String>) -> Item {
    Item::new(label, Action::Copy(text.into()))
}

/// The texts a click copies on the card in the window.
fn copy_items(app: &App, path: &Path) -> Vec<Item> {
    let Some(card) = app.cards.iter().find(|c| c.path == path) else {
        return Vec::new();
    };
    let mut items = vec![
        copy("Copy name", title(path)),
        copy("Copy path", path.display().to_string()),
    ];
    if let Some(snap) = card.snapshot() {
        match &snap.status.head {
            Head::Branch(b) | Head::Unborn(b) => items.push(copy("Copy branch", b.clone())),
            Head::Detached(sha) => {
                items.push(copy("Copy commit of the detached HEAD", sha.clone()))
            }
        }
        for tag in &snap.tags {
            items.push(copy(format!("Copy tag {tag}"), tag.clone()));
        }
        if let Some(commit) = &snap.commit {
            items.push(copy("Copy commit hash", commit.hash.clone()));
        }
        if let Some(remote) = snap.remote() {
            items.push(copy("Copy remote URL", remote.url.clone()));
        }
    }
    for chip in &card.chips {
        if let Some(url) = &chip.url {
            items.push(copy(format!("Copy the link of {}", chip.text), url.clone()));
        }
    }
    if card.fetch_error.is_some() {
        items.push(Item::new(
            "Copy the fetch error and take it off",
            Action::CopyFetchError(path.to_path_buf()),
        ));
    }
    items
}
