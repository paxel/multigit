//! Going to a parent of the shown commit
//! ([mgit-1095](https://github.com/paxel/multigit/issues/180)): in the
//! Branches and Commits tabs the mark moves to it in the list; a parent the
//! list does not hold is marked in the Graph tab.

use super::App;
use crate::domain::details::{DiffTarget, RepoTab};
use crate::domain::graph::{RowKind, graph_rows, labels};

/// How many more pages the Commits tab reads for a parent it does not list
/// yet before the parent is shown in the Graph tab.
pub const SEEK_PAGES: usize = 10;

impl<G: Default> App<G> {
    /// Go to the parent `hash` of the shown commit. In the Branches and
    /// Commits tabs it is picked and the mark of the list moves to it; the
    /// Commits tab reads on for it first, up to [`SEEK_PAGES`] pages. A
    /// parent the list does not hold is picked and marked in the Graph tab.
    /// In the other tabs it is shown where it is.
    pub fn go_to_parent(&mut self, hash: &str) {
        let Some(view) = &self.repo_view else {
            return;
        };
        let listed = match view.tab {
            RepoTab::Branches => view.branches.holds(hash),
            RepoTab::Commits => self.commits_list(hash),
            _ => {
                self.select_in_repo_view(DiffTarget::Commit(hash.to_owned()));
                return;
            }
        };
        if listed {
            self.mark_commit(hash);
        } else if view.tab == RepoTab::Commits && view.more_commits {
            // This page is the first of them.
            if let Some(view) = &mut self.repo_view {
                view.seek = Some((hash.to_owned(), SEEK_PAGES.saturating_sub(1)));
            }
            self.load_more_commits();
        } else {
            self.show_in_graph(hash);
        }
    }

    /// Whether the Commits tab lists the commit `hash`.
    fn commits_list(&self, hash: &str) -> bool {
        self.repo_view
            .as_ref()
            .and_then(|v| v.details.as_ref())
            .and_then(|d| d.as_ref().ok())
            .is_some_and(|d| d.commits.iter().any(|c| c.hash == hash))
    }

    /// Pick the commit `hash` in the shown tab and have the list put its
    /// mark on it.
    fn mark_commit(&mut self, hash: &str) {
        self.select_in_repo_view(DiffTarget::Commit(hash.to_owned()));
        if let Some(view) = &mut self.repo_view {
            view.reveal = Some(hash.to_owned());
        }
    }

    /// A page of commits came while the Commits tab reads on for a parent:
    /// mark it once it is listed, read on while pages are left, else show
    /// it in the Graph tab.
    pub(super) fn seek_on(&mut self) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        let Some((hash, left)) = view.seek.take() else {
            return;
        };
        if view.tab != RepoTab::Commits {
            return;
        }
        let more = view.more_commits;
        if self.commits_list(&hash) {
            self.mark_commit(&hash);
        } else if more && left > 0 {
            if let Some(view) = &mut self.repo_view {
                view.seek = Some((hash, left.saturating_sub(1)));
            }
            self.load_more_commits();
        } else {
            self.show_in_graph(&hash);
        }
    }

    /// Show the commit `hash` in the Graph tab, picked and marked. The
    /// graph may not be read yet: the commit is picked all the same, and
    /// dropped once the graph is read without it.
    fn show_in_graph(&mut self, hash: &str) {
        let target = DiffTarget::Commit(hash.to_owned());
        let place = (RepoTab::Graph, Some(target.clone()));
        let Some(view) = &mut self.repo_view else {
            return;
        };
        view.trail.visit(place.clone());
        self.show_place(place);
        if let Some(view) = &mut self.repo_view {
            if view.selected.is_none() {
                view.selected = Some(target.clone());
                self.engine.load_diff(view.repo.clone(), target);
            }
            view.reveal = Some(hash.to_owned());
        }
        self.unfold_reveal();
    }

    /// In the Graph tab, unfold the folded run that holds the commit the
    /// list is to mark, so it has a row of its own.
    pub(super) fn unfold_reveal(&mut self) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        let Some(hash) = view.reveal.as_deref() else {
            return;
        };
        let (Some(Ok(graph)), Some(Ok(details))) = (&view.graph, &view.details) else {
            return;
        };
        if view.tab != RepoTab::Graph {
            return;
        }
        let head = details.branches.iter().find(|b| b.current);
        let names = labels(&graph.refs, head.map(|b| b.name.as_str()));
        // A folded run is `count` commits of the graph from its `first`.
        let run = graph_rows(&graph.commits, &names, &view.graph_open)
            .into_iter()
            .find_map(|row| match row.kind {
                RowKind::Fold { count, first } => {
                    let at = graph.commits.iter().position(|c| c.hash == first)?;
                    let inside = graph
                        .commits
                        .iter()
                        .skip(at)
                        .take(count)
                        .any(|c| c.hash == hash);
                    inside.then_some(first)
                }
                RowKind::Commit { .. } => None,
            });
        if let Some(first) = run {
            view.graph_open.insert(first);
        }
    }
}
