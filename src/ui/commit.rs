//! The commit dialog over the repository view: one box whose first line is
//! the subject.

use crate::domain::commit_message::{sends, subject_parts};
use crate::domain::rewrite::MeldKeep;
use crate::ui::app::App;
use egui::{Key, Modifiers, Ui};

/// What stands over the three messages a meld can keep.
pub const MELD_HEADING: &str = "Fixup into parent, keep";

/// What the hint in the box says.
pub const SEND_HINT: &str = "Ctrl+Enter commits";

/// The message as the box shows it: the subject in the strong color, the
/// part of it past the limit in the warning color, the body as text.
fn message_job(ui: &Ui, text: &str, wrap: f32) -> egui::text::LayoutJob {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let part = |color| egui::TextFormat {
        font_id: font.clone(),
        color,
        ..Default::default()
    };
    let (subject, rest) = text
        .split_once('\n')
        .map_or((text, None), |(s, r)| (s, Some(r)));
    let (shown, past) = subject_parts(subject);
    let mut job = egui::text::LayoutJob::default();
    job.append(shown, 0.0, part(ui.visuals().strong_text_color()));
    job.append(past, 0.0, part(ui.visuals().warn_fg_color));
    if let Some(rest) = rest {
        job.append("\n", 0.0, part(ui.visuals().text_color()));
        job.append(rest, 0.0, part(ui.visuals().text_color()));
    }
    job.wrap.max_width = wrap;
    job.keep_trailing_whitespace = true;
    job
}

impl App {
    /// The commit dialog, when it is open.
    pub(super) fn commit_dialog_window(&mut self, ui: &Ui) {
        let Some(dialog) = &mut self.commit_dialog else {
            return;
        };
        let (mut send, mut cancel) = (false, false);
        // The teach box over the dialog has the keys.
        let teaching = self.teach.is_some();
        egui::Modal::new(egui::Id::unique("commit-dialog")).show(ui.ctx(), |ui| {
            ui.set_width(600.0);
            ui.heading(dialog.title());
            if let Some(warning) = &dialog.warning {
                ui.colored_label(ui.visuals().warn_fg_color, warning);
            }
            // Taken before the box sees the Enter, which would be a line.
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)) {
                send = true;
            }
            // Shift+Up and Shift+Down step through the earlier messages,
            // taken before the box selects lines with them.
            let step = ui.input_mut(|i| {
                if i.consume_key(Modifiers::SHIFT, Key::ArrowUp) {
                    Some(true)
                } else if i.consume_key(Modifiers::SHIFT, Key::ArrowDown) {
                    Some(false)
                } else {
                    None
                }
            });
            let stepped = dialog.running.is_none()
                && step.is_some_and(|back| {
                    let next = if back {
                        dialog.history.back(&dialog.text)
                    } else {
                        dialog.history.forward()
                    };
                    next.map(|text| dialog.text = text).is_some()
                });
            let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                let job = message_job(ui, text.as_str(), wrap);
                ui.fonts_mut(|f| f.layout_job(job))
            };
            let output = egui::TextEdit::multiline(&mut dialog.text)
                .id(egui::Id::unique("commit-text"))
                .desired_rows(10)
                .desired_width(f32::INFINITY)
                .layouter(&mut layouter)
                .show(ui);
            if stepped
                || (dialog.running.is_none() && !teaching && !output.response.has_focus() && !send)
            {
                output.response.request_focus();
                // The cursor after what was written in, the ticket key.
                let id = egui::Id::unique("commit-text");
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                    let end = egui::text::CCursor::new(dialog.text.chars().count());
                    let range = egui::text::CCursorRange::one(end);
                    state.cursor.set_char_range(Some(range));
                    state.store(ui.ctx(), id);
                }
            }
            let corner = output.response.rect.right_bottom();
            let hint_at = egui::pos2(corner.x - 6.0, corner.y - 4.0);
            ui.painter().text(
                hint_at,
                egui::Align2::RIGHT_BOTTOM,
                SEND_HINT,
                egui::TextStyle::Small.resolve(ui.style()),
                ui.visuals().weak_text_color(),
            );
            if output.response.changed() {
                let chars = output.cursor_range.map(|c| c.primary.index.0);
                let cursor = chars.map_or(dialog.text.len(), |at| {
                    dialog
                        .text
                        .char_indices()
                        .nth(at)
                        .map_or(dialog.text.len(), |(byte, _)| byte)
                });
                send |= sends(&dialog.text, cursor);
            }
            if let Some(error) = &dialog.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.horizontal(|ui| {
                let idle = dialog.running.is_none();
                if ui.add_enabled(idle, egui::Button::new("Commit")).clicked() {
                    send = true;
                }
                if ui.add_enabled(idle, egui::Button::new("Cancel")).clicked() {
                    cancel = true;
                }
                if !idle {
                    ui.spinner();
                }
            });
            if !teaching && ui.input(|i| i.key_pressed(Key::Escape)) {
                cancel = true;
            }
        });
        if teaching {
            return;
        }
        if send {
            self.send_commit();
        } else if cancel {
            self.cancel_commit();
        }
    }

    /// The question which message a meld keeps, when it is open: the
    /// warning when the parent is on the upstream branch, and the three
    /// entries.
    pub(super) fn meld_window(&mut self, ui: &Ui) {
        let Some(ask) = &self.meld else {
            return;
        };
        let (mut picked, mut cancel) = (None, false);
        egui::Modal::new(egui::Id::unique("meld-question")).show(ui.ctx(), |ui| {
            ui.set_width(420.0);
            ui.heading(ask.title());
            if let Some(warning) = &ask.warning {
                ui.colored_label(ui.visuals().warn_fg_color, warning);
            }
            ui.weak(MELD_HEADING);
            for (keep, label) in MeldKeep::ALL.into_iter().zip(ask.labels()) {
                if ui.button(label).clicked() {
                    picked = Some(keep);
                }
            }
            ui.separator();
            cancel |= ui.button("Cancel").clicked();
            cancel |= ui.input(|i| i.key_pressed(Key::Escape));
        });
        if let Some(keep) = picked {
            self.meld_with(keep);
        } else if cancel {
            self.cancel_meld();
        }
    }

    /// The question for the message of a stash, when it is open.
    pub(super) fn stash_prompt_window(&mut self, ui: &Ui) {
        let Some(prompt) = &mut self.stash_prompt else {
            return;
        };
        let (mut send, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("stash-prompt")).show(ui.ctx(), |ui| {
            ui.set_width(420.0);
            ui.heading("Stash");
            ui.label(format!(
                "Stash the changes of {}, untracked files too.",
                prompt.path
            ));
            let field = ui.add(
                egui::TextEdit::singleline(&mut prompt.message)
                    .hint_text("message (empty: git's own)")
                    .desired_width(f32::INFINITY),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                send = true;
            }
            ui.horizontal(|ui| {
                send |= ui.button("Stash").clicked();
                cancel |= ui.button("Cancel").clicked();
            });
            cancel |= ui.input(|i| i.key_pressed(Key::Escape));
        });
        if send {
            let (path, message) = (prompt.path.clone(), prompt.message.clone());
            self.stash_files(&path, &message);
        } else if cancel {
            self.stash_prompt = None;
        }
    }
}
