//! The Branches tab in the window
//! ([mgit-1069](https://github.com/paxel/multigit/issues/153)): local
//! branches on the left, the commits of the picked branch in the middle,
//! the remote branches of one remote on the right over the picked commit
//! ([mgit-1094](https://github.com/paxel/multigit/issues/179)).

use super::{Act, LANE, MenuCommit, commit_menu, graph_lines, lane_color, reveal_offset, row};
use crate::app::{BranchColumn, BranchPick, NamePrompt, RepoView};
use crate::domain::branches::{BranchAct, BranchEntry, BranchKey, BranchesData, Tint, sign};
use crate::domain::details::DiffTarget;
use crate::domain::graph::{GraphRow, LabelKind, RowKind, labels, unfolded_rows};
use crate::domain::tags::{TagAct, TagEntry};
use crate::ui::app::App;
use crate::ui::view::ok_color;
use egui::{Color32, RichText, Ui};

fn tint_color(ui: &Ui, tint: Tint) -> Color32 {
    match tint {
        Tint::Green => ok_color(ui),
        Tint::Blue => {
            if ui.visuals().dark_mode {
                Color32::from_rgb(0x6c, 0x9c, 0xf0)
            } else {
                Color32::from_rgb(0x1f, 0x55, 0xc0)
            }
        }
        Tint::Red => ui.visuals().error_fg_color,
    }
}

/// The entries of a branch's menu. "Set upstream…" opens the remote
/// branches to pick from; "Copy name" copies.
fn menu_entries(
    ui: &mut Ui,
    entries: Vec<BranchEntry>,
    upstreams: &[String],
    act: &mut Option<Act>,
) {
    for entry in entries {
        match entry.act {
            BranchAct::PickUpstream(local) => {
                ui.menu_button(&entry.label, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for upstream in upstreams {
                                if ui.button(upstream).clicked() {
                                    *act = Some(Act::Branch(BranchAct::SetUpstream(
                                        local.clone(),
                                        upstream.clone(),
                                    )));
                                }
                            }
                        });
                });
            }
            BranchAct::CopyName(name) => {
                if ui.button(&entry.label).clicked() {
                    let at = ui.ctx().pointer_latest_pos().unwrap_or_default();
                    *act = Some(Act::Copy(name, at));
                }
            }
            other => {
                if ui.button(&entry.label).clicked() {
                    *act = Some(Act::Branch(other));
                }
            }
        }
    }
}

/// A branch's row: its sign, its name in its color, and what follows it.
fn branch_text(
    ui: &Ui,
    sign: Option<&str>,
    name: &str,
    tint: Tint,
    after: &str,
) -> egui::text::LayoutJob {
    let mut text = egui::text::LayoutJob::default();
    let body = egui::TextStyle::Body.resolve(ui.style());
    if let Some(sign) = sign {
        text.append(
            &format!("{sign} "),
            0.0,
            egui::TextFormat::simple(body.clone(), ui.visuals().warn_fg_color),
        );
    }
    text.append(
        name,
        0.0,
        egui::TextFormat::simple(body.clone(), tint_color(ui, tint)),
    );
    if !after.is_empty() {
        text.append(
            &format!(" {after}"),
            0.0,
            egui::TextFormat::simple(body, ui.visuals().weak_text_color()),
        );
    }
    text
}

/// A row that picks a branch for the middle column.
fn branch_row(
    ui: &mut Ui,
    view: &RepoView,
    pick: BranchPick,
    text: egui::text::LayoutJob,
    hover: &str,
    act: &mut Option<Act>,
) -> egui::Response {
    let picked = view.branches.pick.as_ref() == Some(&pick);
    let response = ui
        .add(egui::Button::selectable(picked, text).truncate())
        .on_hover_text(hover);
    if response.clicked() {
        *act = Some(Act::PickBranch(pick));
    }
    response
}

/// The switch of a column between its branches and its tags.
fn tags_switch(ui: &mut Ui, column: BranchColumn, tags: bool, act: &mut Option<Act>) {
    if ui
        .add(egui::Button::selectable(!tags, "Branches"))
        .clicked()
        && tags
    {
        *act = Some(Act::ShowTags(column, false));
    }
    if ui.add(egui::Button::selectable(tags, "Tags")).clicked() && !tags {
        *act = Some(Act::ShowTags(column, true));
    }
}

/// The entries of a tag's menu; "Copy name" copies.
fn tag_menu(ui: &mut Ui, entries: Vec<TagEntry>, act: &mut Option<Act>) {
    for entry in entries {
        if !ui.button(&entry.label).clicked() {
            continue;
        }
        *act = Some(match entry.act {
            TagAct::CopyName(name) => {
                let at = ui.ctx().pointer_latest_pos().unwrap_or_default();
                Act::Copy(name, at)
            }
            other => Act::Tag(other),
        });
    }
}

/// A tag's row: its name in the tags' color; a click picks it for the
/// middle column.
fn tag_row(
    ui: &mut Ui,
    view: &RepoView,
    pick: BranchPick,
    entries: Vec<TagEntry>,
    act: &mut Option<Act>,
) {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let mut text = egui::text::LayoutJob::default();
    text.append(
        pick.name(),
        0.0,
        egui::TextFormat::simple(body, ui.visuals().warn_fg_color),
    );
    let hover = format!("Tag {}", pick.name());
    let shown = branch_row(ui, view, pick, text, &hover, act);
    shown.context_menu(|ui| tag_menu(ui, entries, act));
}

/// The left column as tags.
fn local_tag_list(ui: &mut Ui, app: &App, view: &RepoView, act: &mut Option<Act>) {
    let tags = app.local_tags();
    egui::ScrollArea::vertical()
        .id_salt("tags-local")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if tags.is_empty() {
                ui.weak("no tags");
            }
            for tag in tags {
                let entries = app.local_tag_menu(&tag);
                tag_row(ui, view, BranchPick::Tag(tag), entries, act);
            }
        });
}

/// The right column as the tags of its remote.
fn remote_tag_list(ui: &mut Ui, app: &App, view: &RepoView, act: &mut Option<Act>) {
    egui::ScrollArea::vertical()
        .id_salt("tags-remote")
        .auto_shrink([false, false])
        .show(ui, |ui| match &view.branches.remote_tag_list {
            None => {
                ui.weak("asking the remote");
            }
            Some(Err(error)) => {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            Some(Ok(tags)) if tags.is_empty() => {
                ui.weak("no tags");
            }
            Some(Ok(tags)) => {
                for tag in tags {
                    let pick = BranchPick::RemoteTag {
                        name: tag.name.clone(),
                        hash: tag.hash.clone(),
                    };
                    tag_row(ui, view, pick, app.remote_tag_menu(tag), act);
                }
            }
        });
}

/// The tag entries of a branch's tip commit.
fn tip_tags(ui: &mut Ui, app: &App, hash: &str, act: &mut Option<Act>) {
    ui.separator();
    for entry in app.tag_entries_of(hash) {
        if ui.button(&entry.label).clicked() {
            *act = Some(Act::Tag(entry.act));
        }
    }
}

const SIGN_HOVER: &str = "\u{26a0} the main branch, \u{267b} merged into it";

/// The left column: the local branches.
fn local_list(ui: &mut Ui, app: &App, view: &RepoView, data: &BranchesData, act: &mut Option<Act>) {
    let tags = view.branches.local_tags;
    ui.horizontal(|ui| {
        ui.strong(if tags { "Local tags" } else { "Local branches" });
        tags_switch(ui, BranchColumn::Local, tags, act);
    });
    if tags {
        local_tag_list(ui, app, view, act);
        return;
    }
    let upstreams = app.upstream_choices();
    let detached = app.view_detached();
    egui::ScrollArea::vertical()
        .id_salt("branches-local")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(detached) = detached {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    detached.replace("detached at", "detached @"),
                );
            }
            if data.locals.is_empty() {
                ui.weak("no branches yet");
            }
            for branch in &data.locals {
                // The window's font has no \u{2191} and \u{2193}.
                let after = branch.arrows_with('\u{2b06}', '\u{2b07}');
                let dirty = branch.current && app.view_dirty();
                let text = branch_text(
                    ui,
                    sign(branch.main, branch.merged),
                    &branch.name,
                    branch.tint(),
                    &after,
                );
                let hover = match (&branch.upstream, branch.current) {
                    (Some(up), true) => {
                        format!("The checked-out branch, tracks {up}\n{SIGN_HOVER}")
                    }
                    (Some(up), false) => format!("Tracks {up}\n{SIGN_HOVER}"),
                    (None, true) => format!("The checked-out branch, no upstream\n{SIGN_HOVER}"),
                    (None, false) => format!("No upstream\n{SIGN_HOVER}"),
                };
                let mut text = text;
                if branch.current {
                    for section in &mut text.sections {
                        section.format.underline = egui::Stroke::new(1.0, section.format.color);
                    }
                }
                let shown = ui
                    .horizontal(|ui| {
                        let shown = branch_row(
                            ui,
                            view,
                            BranchPick::Local(branch.name.clone()),
                            text,
                            &hover,
                            act,
                        );
                        if dirty {
                            dirty_link(ui, act);
                        }
                        shown
                    })
                    .inner;
                shown.context_menu(|ui| {
                    menu_entries(ui, app.local_branch_entries(&branch.name), &upstreams, act);
                    tip_tags(ui, app, &branch.hash, act);
                });
            }
        });
}

/// `(dirty)` after the checked-out branch while the working tree has
/// changes; a click on it goes to the Files tab
/// ([mgit-1092](https://github.com/paxel/multigit/issues/177)).
fn dirty_link(ui: &mut Ui, act: &mut Option<Act>) {
    let text = RichText::new("(dirty)").color(ui.visuals().weak_text_color());
    let link = ui
        .add(egui::Button::new(text).frame(false))
        .on_hover_text("Show the local changes in the Files tab");
    if link.clicked() {
        *act = Some(Act::Tab(crate::domain::details::RepoTab::Files));
    }
}

/// The middle column: the commits of the picked branch with their lanes.
/// A commit's menu is the commit menu of the Commits tab
/// ([mgit-1093](https://github.com/paxel/multigit/issues/178)): the rewrites
/// for a commit that tab lists, with `amendable` and `reset` as there.
fn commit_list(
    ui: &mut Ui,
    view: &RepoView,
    data: &BranchesData,
    (amendable, reset): (Option<&str>, bool),
    tag_remote: Option<&str>,
    act: &mut Option<Act>,
) {
    let name = view
        .branches
        .pick
        .as_ref()
        .map(BranchPick::name)
        .unwrap_or_default();
    ui.strong(format!("Commits of {name}"));
    let log = match &view.branches.log {
        None => {
            ui.weak("loading");
            return;
        }
        Some(Err(error)) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
            return;
        }
        Some(Ok(log)) => log,
    };
    let head = data.current().map(|b| b.name.as_str());
    let names = labels(&data.refs, head);
    let rows = unfolded_rows(log, &names);
    if rows.is_empty() {
        ui.weak("no commits yet");
        return;
    }
    let lanes = rows.iter().map(GraphRow::width).max().unwrap_or(1);
    let pitch = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let offset = reveal_offset(ui, view, &rows, pitch, act);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = egui::ScrollArea::both()
            .id_salt(("branches-commits", name.to_owned()))
            .auto_shrink([false, false]);
        if let Some(offset) = offset {
            area = area.vertical_scroll_offset(offset);
        }
        area.show_rows(ui, pitch, rows.len(), |ui, shown| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for entry in rows.get(shown).unwrap_or_default() {
                ui.horizontal(|ui| {
                    ui.set_height(pitch);
                    let size = egui::vec2(lanes as f32 * LANE, pitch);
                    let (gutter, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    graph_lines(ui, gutter, entry);
                    let RowKind::Commit {
                        hash,
                        author,
                        subject,
                        labels,
                        ..
                    } = &entry.kind
                    else {
                        return;
                    };
                    for label in labels {
                        let fill = match label.kind {
                            LabelKind::Local | LabelKind::Both => lane_color(ui, entry.lane),
                            LabelKind::Remote => ui.visuals().weak_text_color(),
                            LabelKind::Tag => ui.visuals().warn_fg_color,
                        };
                        let text = RichText::new(format!(" {} ", label.text))
                            .monospace()
                            .background_color(fill.gamma_multiply(0.3))
                            .color(ui.visuals().strong_text_color());
                        ui.label(text);
                    }
                    let target = DiffTarget::Commit(hash.clone());
                    let hover = format!("{author}\n{subject}");
                    let shown = row(ui, view, target, RichText::new(subject), &hover, act);
                    let tags: Vec<String> = labels
                        .iter()
                        .filter(|l| l.kind == LabelKind::Tag)
                        .map(|l| l.text.clone())
                        .collect();
                    shown.context_menu(|ui| {
                        let listed = match &view.details {
                            Some(Ok(details)) => details.commits.iter().find(|c| &c.hash == hash),
                            _ => None,
                        };
                        let offer = MenuCommit {
                            hash,
                            tags: &tags,
                            amend: amendable == Some(hash.as_str()),
                            listed,
                        };
                        commit_menu(ui, view, &offer, reset, tag_remote, act);
                    });
                });
            }
        });
    });
}

/// The right column's heading: the remote's name, a click on which picks
/// another one, adds one or removes one.
fn remote_heading(ui: &mut Ui, data: &BranchesData, remote: Option<&str>, act: &mut Option<Act>) {
    let title = remote.unwrap_or("no remote");
    let button = egui::Button::new(RichText::new(format!("Remote: {title}")).strong());
    let response = ui
        .add(button)
        .on_hover_text("Pick another remote, add one or remove one");
    egui::Popup::menu(&response).show(|ui| {
        for other in &data.remotes {
            if ui
                .add(egui::Button::selectable(
                    Some(other.as_str()) == remote,
                    other,
                ))
                .clicked()
            {
                *act = Some(Act::PickRemote(other.clone()));
            }
        }
        ui.separator();
        if ui.button("Add remote\u{2026}").clicked() {
            *act = Some(Act::AddRemote);
        }
        if let Some(remote) = remote
            && ui.button(format!("Remove {remote}\u{2026}")).clicked()
        {
            *act = Some(Act::RemoveRemote(remote.to_owned()));
        }
    });
}

/// The right column: the remote branches of the picked remote.
fn remote_list(
    ui: &mut Ui,
    app: &App,
    view: &RepoView,
    data: &BranchesData,
    act: &mut Option<Act>,
) {
    let remote = view.branches.remote.as_deref();
    let tags = view.branches.remote_tags;
    ui.horizontal(|ui| {
        remote_heading(ui, data, remote, act);
        tags_switch(ui, BranchColumn::Remote, tags, act);
    });
    if tags {
        remote_tag_list(ui, app, view, act);
        return;
    }
    let upstreams = app.upstream_choices();
    egui::ScrollArea::vertical()
        .id_salt(("branches-remote", remote.unwrap_or_default().to_owned()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let Some(remote) = remote else {
                ui.weak("This repository has no remote.");
                return;
            };
            let mut any = false;
            for branch in data.of_remote(remote) {
                any = true;
                let text = branch_text(
                    ui,
                    sign(branch.main, branch.merged),
                    &branch.branch,
                    branch.tint(),
                    "",
                );
                let hover = match &branch.tracked_by {
                    Some(local) => format!("{}: tracked by {local}\n{SIGN_HOVER}", branch.name),
                    None => format!("{}: no local branch tracks it\n{SIGN_HOVER}", branch.name),
                };
                let shown = branch_row(
                    ui,
                    view,
                    BranchPick::Remote(branch.name.clone()),
                    text,
                    &hover,
                    act,
                );
                shown.context_menu(|ui| {
                    menu_entries(ui, app.remote_branch_entries(&branch.name), &upstreams, act);
                    tip_tags(ui, app, &branch.hash, act);
                });
            }
            if !any {
                ui.weak("no branches: fetch the remote");
            }
        });
}

impl App {
    /// The Branches tab: its three columns, the right one split: the remote
    /// branches on its top third, the picked commit below them.
    pub(super) fn branches_tab(&self, ui: &mut Ui, view: &RepoView, act: &mut Option<Act>) {
        let data = match &view.branches.data {
            None => {
                ui.weak("loading");
                return;
            }
            Some(Err(error)) => {
                ui.colored_label(ui.visuals().error_fg_color, error);
                return;
            }
            Some(Ok(data)) => data,
        };
        let width = ui.available_width();
        egui::Panel::left(egui::Id::unique("branches-left"))
            .resizable(true)
            .default_size((width * 0.25).max(200.0))
            .show(ui, |ui| {
                ui.take_available_width();
                local_list(ui, self, view, data, act);
            });
        egui::Panel::right(egui::Id::unique("branches-right"))
            .resizable(true)
            .default_size((width * 0.35).max(240.0))
            .show(ui, |ui| {
                ui.take_available_width();
                let height = ui.available_height();
                egui::Panel::top(egui::Id::unique("branches-remote"))
                    .resizable(true)
                    .default_size(height / 3.0)
                    .show(ui, |ui| {
                        ui.take_available_width();
                        remote_list(ui, self, view, data, act);
                    });
                egui::CentralPanel::default().show(ui, |ui| {
                    super::diff_pane(ui, view, false, false, false, act)
                });
            });
        let tag_remote = self.view_tag_remote();
        let can = (self.amendable(), self.can_reset());
        egui::CentralPanel::default().show(ui, |ui| {
            commit_list(ui, view, data, can, tag_remote.as_deref(), act)
        });
        self.branch_keys(ui, view, act);
    }

    /// The keys of the picked branch, as in the terminal, while no text
    /// field, question or dialog has the keys.
    fn branch_keys(&self, ui: &Ui, view: &RepoView, act: &mut Option<Act>) {
        if act.is_some() || self.over_view() || ui.ctx().text_edit_focused() {
            return;
        }
        let Some(pick) = &view.branches.pick else {
            return;
        };
        let key = ui.input(|i| {
            let plain = i.modifiers.is_none();
            let shift = i.modifiers.matches_exact(egui::Modifiers::SHIFT);
            if plain && i.key_pressed(egui::Key::F) {
                Some(BranchKey::FastForward)
            } else if plain && i.key_pressed(egui::Key::D) {
                Some(BranchKey::Delete)
            } else if shift && i.key_pressed(egui::Key::R) {
                Some(BranchKey::Rename)
            } else {
                None
            }
        });
        // `t` flips the column of the picked row between branches and tags.
        if ui.input(|i| i.modifiers.is_none() && i.key_pressed(egui::Key::T)) {
            let column = match pick {
                BranchPick::Local(_) | BranchPick::Tag(_) => BranchColumn::Local,
                BranchPick::Remote(_) | BranchPick::RemoteTag { .. } => BranchColumn::Remote,
            };
            *act = Some(Act::ShowTags(column, !self.shows_tags(column)));
            return;
        }
        // The picked row may be one its column no longer shows: then the
        // keys leave it be.
        let shown = match pick {
            BranchPick::Local(_) => !view.branches.local_tags,
            BranchPick::Tag(_) => view.branches.local_tags,
            BranchPick::Remote(_) => !view.branches.remote_tags,
            BranchPick::RemoteTag { .. } => view.branches.remote_tags,
        };
        if !shown {
            return;
        }
        if key == Some(BranchKey::Delete)
            && let Some(tag) = self.tag_delete(pick)
        {
            *act = Some(Act::Tag(tag));
            return;
        }
        if let Some(entry) = key.and_then(|key| self.branch_key(pick, key)) {
            *act = Some(Act::Branch(entry));
        }
    }

    /// The question for a new tag, when it is open.
    pub(super) fn tag_prompt_window(&mut self, ui: &Ui) {
        let Some(prompt) = &mut self.tag_prompt else {
            return;
        };
        let (mut send, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("tag-prompt")).show(ui.ctx(), |ui| {
            ui.set_width(440.0);
            let short: String = prompt.hash.chars().take(7).collect();
            ui.heading(format!("Set tag on {short}"));
            let field = ui.add(
                egui::TextEdit::singleline(&mut prompt.name)
                    .hint_text("name, like v1.2.0")
                    .desired_width(f32::INFINITY),
            );
            if !field.has_focus() && !field.lost_focus() && prompt.name.is_empty() {
                field.request_focus();
            }
            ui.add(
                egui::TextEdit::multiline(&mut prompt.message)
                    .hint_text("message (empty: a lightweight tag)")
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            if let Some(remote) = &prompt.remote {
                ui.checkbox(&mut prompt.push, format!("Also push to {remote}"));
            }
            send |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                send |= ui.button("Set tag").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
            cancel |= ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
        if send {
            let prompt = prompt.clone();
            self.set_tag(&prompt.hash, &prompt.name, &prompt.message, prompt.push);
        } else if cancel {
            self.cancel_tag_prompt();
        }
    }

    /// The question for a branch's new name or a new remote, when it is
    /// open.
    pub(super) fn name_prompt_window(&mut self, ui: &Ui) {
        let Some(prompt) = &mut self.name_prompt else {
            return;
        };
        let (mut send, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("name-prompt")).show(ui.ctx(), |ui| {
            ui.set_width(440.0);
            match prompt {
                NamePrompt::Rename {
                    old,
                    name,
                    upstream,
                    remote_too,
                } => {
                    ui.heading(format!("Rename {old}"));
                    let field = ui.add(
                        egui::TextEdit::singleline(name)
                            .hint_text("new name")
                            .desired_width(f32::INFINITY),
                    );
                    if !field.has_focus() && !field.lost_focus() {
                        field.request_focus();
                    }
                    send |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if let Some(upstream) = upstream {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("The remote branch {upstream} keeps its old name."),
                        );
                        ui.checkbox(
                            remote_too,
                            "Rename it there too: push the new name, then delete the old one",
                        );
                    }
                }
                NamePrompt::AddRemote { name, url } => {
                    ui.heading("Add remote");
                    let field = ui.add(
                        egui::TextEdit::singleline(name)
                            .hint_text("name, like upstream")
                            .desired_width(f32::INFINITY),
                    );
                    if !field.has_focus()
                        && !field.lost_focus()
                        && name.is_empty()
                        && url.is_empty()
                    {
                        field.request_focus();
                    }
                    let url_field = ui.add(
                        egui::TextEdit::singleline(url)
                            .hint_text("URL")
                            .desired_width(f32::INFINITY),
                    );
                    send |= url_field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                }
            }
            ui.horizontal(|ui| {
                send |= ui.button("OK").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
            cancel |= ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
        if send {
            match prompt.clone() {
                NamePrompt::Rename {
                    old,
                    name,
                    remote_too,
                    ..
                } => self.rename_branch(&old, &name, remote_too),
                NamePrompt::AddRemote { name, url } => self.add_remote(&name, &url),
            }
        } else if cancel {
            self.cancel_name_prompt();
        }
    }
}
