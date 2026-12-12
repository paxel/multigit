//! What the egui window keeps beside the board's [`crate::app::App`].

use crate::domain::details::RepoTab;
use crate::ui::cli::CliState;
use crate::ui::text_menu::{self, Picked, TextMenu};
use std::path::PathBuf;

pub use crate::app::{
    Card, FavoriteDialog, MarkBy, PendingRun, RepoView, SettingsPage, TextOf, Toast,
};

/// The board as the egui window drives it.
pub type App = crate::app::App<Gui>;

/// The window's own state: widgets, animations and textures.
#[derive(Default)]
pub struct Gui {
    pub cli: CliState,
    pub copy_flash: Option<CopyFlash>,
    /// The open right-click menu on a text.
    pub text_menu: Option<TextMenu>,
    /// What was picked in it, until the next frame does it.
    pub text_picked: Option<Picked>,
    /// A press on the right pane's text that copies on release.
    pub pane_drag: Option<text_menu::Drag>,
    /// The app icon for the About page, once it was drawn.
    pub icon: Option<egui::TextureHandle>,
    /// Widths of the columns of the compact board, as the last frame
    /// measured them: the widest value of each among the shown rows.
    pub columns: Vec<f32>,
    /// Where the last frame drew the rows of the compact board; none while
    /// the board shows cards.
    pub rows: Vec<RowPlace>,
}

/// A row of the compact board on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct RowPlace {
    pub path: PathBuf,
    pub rect: egui::Rect,
    /// Its cells line by line from left to right, each as wide as its
    /// column is.
    pub cells: Vec<egui::Rect>,
    /// How wide the value of each cell is in this row.
    pub used: Vec<f32>,
}

/// The "Copied" animation after a click on a card text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CopyFlash {
    /// Pointer position of the click.
    pub at: egui::Pos2,
    /// `egui` input time when the copy happened, in seconds.
    pub started: f64,
}

impl App {
    /// Before egui reads the input of a frame: the clicks that belong to
    /// the right-click menu on a text are taken out of it.
    pub fn filter_input(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let areas = text_menu::take_areas(ctx);
        // A right click on the Files tab's pane is its lines' menu
        // ([mgit-1091](https://github.com/paxel/multigit/issues/176)).
        let files = self
            .repo_view
            .as_ref()
            .is_some_and(|view| view.tab == RepoTab::Files);
        let picked = text_menu::filter(&mut self.gui.text_menu, input, |pos| {
            // Only what lies on top at that point is meant.
            let layer = ctx.layer_id_at(pos)?;
            let hit = |area: &&text_menu::Area| area.layer == layer && area.rect.contains(pos);
            areas
                .iter()
                .rev()
                .find(hit)
                .map(|area| area.text.clone())
                .filter(|text| !(files && *text == TextOf::Pane))
        });
        if picked.is_some() {
            self.gui.text_picked = picked;
            return;
        }
        // The right pane of Commits and Files and the commit pane of
        // Branches copy a drag on release and have `y`
        // ([mgit-1097](https://github.com/paxel/multigit/issues/182),
        // [mgit-1096](https://github.com/paxel/multigit/issues/181),
        // [mgit-1091](https://github.com/paxel/multigit/issues/176)).
        let offered = self.repo_view.as_ref().is_some_and(|view| {
            matches!(
                view.tab,
                RepoTab::Commits | RepoTab::Branches | RepoTab::Files
            )
        });
        let marked = ctx
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .has_selection();
        let in_pane = |pos: egui::Pos2| {
            let layer = ctx.layer_id_at(pos);
            areas.iter().rev().any(|area| {
                Some(area.layer) == layer
                    && area.rect.contains(pos)
                    && matches!(area.text, TextOf::Pane | TextOf::Message)
            })
        };
        let dragged = text_menu::copy_on_release(&mut self.gui.pane_drag, input, marked, |pos| {
            offered && in_pane(pos)
        });
        let pane = areas.iter().find(|area| area.text == TextOf::Pane);
        let at = ctx
            .input(|i| i.pointer.latest_pos())
            .or_else(|| pane.map(|area| area.rect.center()))
            .unwrap_or_default();
        // Not under a question or dialog over the view, as its Esc.
        let over = self.confirm.is_some()
            || self.teach.is_some()
            || self.meld.is_some()
            || self.run_ask.is_some()
            || self.commit_dialog.is_some()
            || self.stash_prompt.is_some()
            || self.name_prompt.is_some()
            || self.tag_prompt.is_some();
        let free = self.gui.text_menu.is_none() && !over && !ctx.text_edit_focused();
        let keyed = text_menu::copy_key(input, marked, offered && free, TextOf::Pane, at);
        if let Some(picked) = dragged.or(keyed) {
            self.gui.text_picked = Some(picked);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::App;
    use crate::infrastructure::store::Paths;
    use std::sync::Arc;

    pub use crate::app::tests::{FakeBackend, FakeDesktop, snapshot};

    pub fn app_with(backend: Arc<FakeBackend>, paths: Option<Paths>) -> App {
        app_on(backend, Arc::default(), paths)
    }

    pub fn app_on(
        backend: Arc<FakeBackend>,
        desktop: Arc<FakeDesktop>,
        paths: Option<Paths>,
    ) -> App {
        crate::app::tests::app_on_front(backend, desktop, paths)
    }
}
