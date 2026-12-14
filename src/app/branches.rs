//! The Branches tab of the repository view
//! ([mgit-1069](https://github.com/paxel/multigit/issues/153)): what it
//! reads, what is picked in it, and what its menus do.

use super::{AfterRun, App, PendingRun, steps_line};
use crate::domain::branches::{
    BranchAct, BranchEntry, BranchKey, BranchesData, add_remote_args, bad_name, delete_args,
    delete_remote_args, fast_forward_args, key_act, local_entries, merge_args, not_merged,
    pull_rebase_args, rebase_args, rebase_onto_main_steps, remote_entries, remove_remote_args,
    rename_steps, switch_args, track_args, upstream_args,
};
use crate::domain::checkout::Checkout;
use crate::domain::command::Job;
use crate::domain::details::RepoTab;
use crate::domain::graph::GraphCommit;
use crate::domain::graph::RefKind;
use crate::domain::rewrite::can_rewrite;
use crate::domain::tags::{RemoteTag, TagAct, TagEntry, local_tag_entries, remote_tag_entries};
use crate::domain::teach::Lesson;
use std::path::Path;

/// What is picked in the Branches tab's lists: its commits fill the
/// middle column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchPick {
    Local(String),
    /// A remote branch, as git names it (`origin/x`).
    Remote(String),
    /// A tag here.
    Tag(String),
    /// A tag of the remote the right column shows, and its commit.
    RemoteTag {
        name: String,
        hash: String,
    },
}

impl BranchPick {
    /// The name it is shown by.
    pub fn name(&self) -> &str {
        match self {
            Self::Local(name) | Self::Remote(name) | Self::Tag(name) => name,
            Self::RemoteTag { name, .. } => name,
        }
    }

    /// What git reads its history from: a branch by its name, a tag by
    /// its full one, a remote's tag by its commit.
    pub fn rev(&self) -> String {
        match self {
            Self::Local(name) | Self::Remote(name) => name.clone(),
            Self::Tag(name) => format!("refs/tags/{name}"),
            Self::RemoteTag { hash, .. } => hash.clone(),
        }
    }
}

/// A column of the Branches tab that shows branches or tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchColumn {
    Local,
    Remote,
}

/// What the Branches tab of the open view holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchesView {
    /// The branches; `None` until the tab asked for them.
    pub data: Option<Result<BranchesData, String>>,
    /// The branch whose commits the middle column shows.
    pub pick: Option<BranchPick>,
    /// Those commits; `None` while they are read.
    pub log: Option<Result<Vec<GraphCommit>, String>>,
    /// The remote whose branches the right column shows.
    pub remote: Option<String>,
    /// The left column shows the tags instead of the local branches.
    pub local_tags: bool,
    /// The right column shows the remote's tags instead of its branches.
    pub remote_tags: bool,
    /// The tags of the remote the right column shows: `None` while they
    /// are asked for.
    pub remote_tag_list: Option<Result<Vec<RemoteTag>, String>>,
}

impl BranchesView {
    pub fn holds(&self, hash: &str) -> bool {
        matches!(&self.log, Some(Ok(log)) if log.iter().any(|c| c.hash == hash))
    }

    fn data(&self) -> Option<&BranchesData> {
        self.data.as_ref().and_then(|d| d.as_ref().ok())
    }
}

/// The question for a name in the window: a branch's new one, or a new
/// remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamePrompt {
    /// The new name of the local branch `old`; with `upstream` the remote
    /// branch it tracks, which `remote_too` renames as well.
    Rename {
        old: String,
        name: String,
        upstream: Option<String>,
        remote_too: bool,
    },
    /// A new remote: its name and URL.
    AddRemote { name: String, url: String },
}

impl<G: Default> App<G> {
    /// The branches of the open view, when they were read.
    pub fn branches_data(&self) -> Option<&BranchesData> {
        self.repo_view.as_ref()?.branches.data()
    }

    /// The branch of the open view can be changed: a branch is checked out
    /// and no operation is stopped.
    fn branch_normal(&self) -> bool {
        self.view_snapshot()
            .is_some_and(|s| can_rewrite(&s.status.head, s.state))
    }

    /// The menu of the local branch `name`.
    pub fn local_branch_entries(&self, name: &str) -> Vec<BranchEntry> {
        self.branches_data()
            .map(|d| local_entries(d, name, self.branch_normal()))
            .unwrap_or_default()
    }

    /// The menu of the remote branch `name`.
    pub fn remote_branch_entries(&self, name: &str) -> Vec<BranchEntry> {
        self.branches_data()
            .map(|d| remote_entries(d, name, self.branch_normal()))
            .unwrap_or_default()
    }

    /// What `key` does to the branch `pick`: the entry of its menu the key
    /// stands for.
    pub fn branch_key(&self, pick: &BranchPick, key: BranchKey) -> Option<BranchAct> {
        let entries = match pick {
            BranchPick::Local(name) => self.local_branch_entries(name),
            BranchPick::Remote(name) => self.remote_branch_entries(name),
            BranchPick::Tag(_) | BranchPick::RemoteTag { .. } => return None,
        };
        key_act(entries, key)
    }

    /// What `d` does to the tag `pick`: delete a tag here, or one of the
    /// remote on that remote; both ask first.
    pub fn tag_delete(&self, pick: &BranchPick) -> Option<TagAct> {
        let entries = match pick {
            BranchPick::Tag(name) => self.local_tag_menu(name),
            BranchPick::RemoteTag { name, hash } => self.remote_tag_menu(&RemoteTag {
                name: name.clone(),
                hash: hash.clone(),
            }),
            BranchPick::Local(_) | BranchPick::Remote(_) => return None,
        };
        entries
            .into_iter()
            .map(|e| e.act)
            .find(|act| matches!(act, TagAct::Delete(_) | TagAct::DeleteOn { .. }))
    }

    /// The tags here, the newest first.
    pub fn local_tags(&self) -> Vec<String> {
        let Some(data) = self.branches_data() else {
            return Vec::new();
        };
        let mut tags: Vec<_> = data
            .refs
            .iter()
            .filter(|r| r.kind == RefKind::Tag)
            .collect();
        tags.sort_by(|a, b| b.time.cmp(&a.time).then(b.name.cmp(&a.name)));
        tags.into_iter().map(|r| r.name.clone()).collect()
    }

    /// The menu of the local tag `tag`.
    pub fn local_tag_menu(&self, tag: &str) -> Vec<TagEntry> {
        local_tag_entries(tag, self.view_tag_remote().as_deref())
    }

    /// The menu of the tag `tag` of the remote the right column shows.
    pub fn remote_tag_menu(&self, tag: &RemoteTag) -> Vec<TagEntry> {
        let remote = self
            .repo_view
            .as_ref()
            .and_then(|v| v.branches.remote.clone());
        remote
            .map(|remote| remote_tag_entries(&remote, tag))
            .unwrap_or_default()
    }

    /// Whether `column` shows tags.
    pub fn shows_tags(&self, column: BranchColumn) -> bool {
        self.repo_view.as_ref().is_some_and(|v| match column {
            BranchColumn::Local => v.branches.local_tags,
            BranchColumn::Remote => v.branches.remote_tags,
        })
    }

    /// Show tags or branches in `column`; the remote's tags are asked of
    /// it each time they are shown.
    pub fn show_tags(&mut self, column: BranchColumn, tags: bool) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        match column {
            BranchColumn::Local => view.branches.local_tags = tags,
            BranchColumn::Remote => {
                view.branches.remote_tags = tags;
                if tags {
                    self.load_remote_tags();
                }
            }
        }
    }

    /// Ask the remote the right column shows for its tags, while that
    /// column shows them.
    pub(super) fn load_remote_tags(&mut self) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        if !view.branches.remote_tags {
            return;
        }
        let Some(remote) = view.branches.remote.clone() else {
            view.branches.remote_tag_list = Some(Ok(Vec::new()));
            return;
        };
        view.branches.remote_tag_list = None;
        self.engine.load_remote_tags(view.repo.clone(), remote);
    }

    /// The tags of `remote` were read; dropped when another remote is
    /// shown meanwhile.
    pub(super) fn remote_tags_loaded(
        &mut self,
        repo: &Path,
        remote: &str,
        result: Result<Vec<RemoteTag>, String>,
    ) {
        let Some(view) = self.repo_view.as_mut().filter(|v| v.repo == repo) else {
            return;
        };
        if view.branches.remote.as_deref() == Some(remote) {
            view.branches.remote_tag_list = Some(result);
        }
    }

    /// The remote branches a local branch can track.
    pub fn upstream_choices(&self) -> Vec<String> {
        self.branches_data()
            .map(|d| d.remote_branches.iter().map(|b| b.name.clone()).collect())
            .unwrap_or_default()
    }

    /// The working tree of the open view has changes, or an operation is
    /// stopped: the board's "dirty".
    pub fn view_dirty(&self) -> bool {
        self.view_snapshot().is_some_and(|s| {
            !s.status.counts.is_clean() || s.state != crate::domain::status::RepoState::Normal
        })
    }

    /// The branches were read: the pick and the remote stay while they are
    /// there, else the checked-out branch and the first remote are taken.
    pub(super) fn branches_loaded(&mut self, repo: &Path, result: Result<BranchesData, String>) {
        let Some(view) = self.repo_view.as_mut().filter(|v| v.repo == repo) else {
            return;
        };
        let tab = &mut view.branches;
        if let Ok(data) = &result {
            let kept = tab.pick.as_ref().is_some_and(|pick| match pick {
                BranchPick::Local(name) => data.local(name).is_some(),
                BranchPick::Remote(name) => data.remote_branch(name).is_some(),
                BranchPick::Tag(name) => data
                    .refs
                    .iter()
                    .any(|r| r.kind == RefKind::Tag && r.name == *name),
                BranchPick::RemoteTag { .. } => true,
            });
            if !kept {
                tab.pick = data
                    .current()
                    .or_else(|| data.locals.first())
                    .map(|b| BranchPick::Local(b.name.clone()))
                    .or_else(|| {
                        data.remote_branches
                            .first()
                            .map(|b| BranchPick::Remote(b.name.clone()))
                    });
                tab.log = None;
            }
            if !tab
                .remote
                .as_ref()
                .is_some_and(|r| data.remotes.contains(r))
            {
                tab.remote = data.first_remote().map(str::to_owned);
            }
        }
        tab.data = Some(result);
        let pick = tab.pick.clone();
        let repo = repo.to_path_buf();
        match pick {
            Some(pick) => self.engine.load_branch_log(repo, pick.rev()),
            None => {
                if let Some(view) = &mut self.repo_view {
                    view.branches.log = Some(Ok(Vec::new()));
                }
            }
        }
    }

    /// The history of a branch was read; one no longer picked is dropped.
    pub(super) fn branch_log_loaded(
        &mut self,
        repo: &Path,
        name: &str,
        result: Result<Vec<GraphCommit>, String>,
    ) {
        let Some(view) = self.repo_view.as_mut().filter(|v| v.repo == repo) else {
            return;
        };
        let Some(pick) = &view.branches.pick else {
            return;
        };
        if pick.rev() != name {
            return;
        }
        // A remote's tag whose commit was never fetched has no history here.
        let result = match pick {
            BranchPick::RemoteTag { .. } => result.map_err(|_| "not fetched".to_owned()),
            _ => result,
        };
        view.branches.log = Some(result);
        view.drop_what_is_gone();
    }

    /// A click on a branch: its commits in the middle column; the commit
    /// picked among the old ones goes.
    pub fn pick_branch(&mut self, pick: BranchPick) {
        let Some(view) = &mut self.repo_view else {
            return;
        };
        if view.tab == RepoTab::Branches && view.selected.is_some() {
            view.selected = None;
            view.diff = None;
        }
        if view.branches.pick.as_ref() == Some(&pick) {
            return;
        }
        view.branches.log = None;
        let rev = pick.rev();
        view.branches.pick = Some(pick);
        self.engine.load_branch_log(view.repo.clone(), rev);
    }

    /// The remote whose branches the right column shows; the picked
    /// commit stays shown under them
    /// ([mgit-1094](https://github.com/paxel/multigit/issues/179)).
    pub fn pick_remote(&mut self, remote: &str) {
        if let Some(view) = &mut self.repo_view {
            view.branches.remote = Some(remote.to_owned());
        }
        self.load_remote_tags();
    }

    /// Run `steps` in the view's repository as the action `lesson`.
    fn branch_run(&mut self, steps: Vec<Vec<String>>, lesson: Lesson) {
        self.run_in_view(steps, lesson, AfterRun::Refresh);
    }

    /// Ask before `steps` run.
    fn branch_ask(
        &mut self,
        steps: Vec<Vec<String>>,
        title: &str,
        question: String,
        lesson: Lesson,
    ) {
        let Some(view) = &self.repo_view else {
            return;
        };
        self.confirm = Some(PendingRun {
            command: steps_line(&steps),
            job: Job::Steps(steps),
            repos: vec![view.repo.clone()],
            ask: Some((title.to_owned(), question)),
            commit_after: false,
            pick_after: false,
            lesson: Some(lesson),
        });
    }

    /// Do what a branch's menu entry says. Copying, and picking the
    /// upstream, belong to the frontend; they do nothing here.
    pub fn branch_act(&mut self, act: BranchAct) {
        let Some(data) = self.branches_data().cloned() else {
            return;
        };
        match act {
            BranchAct::RebaseOntoMain => {
                if let Some(main) = &data.main {
                    let steps = rebase_onto_main_steps(main, &data.remotes);
                    self.branch_run(steps, Lesson::RebaseOntoMain);
                }
            }
            BranchAct::Push => self.push_in_view(),
            BranchAct::FastForward(local) => {
                // git fetches into no checked-out branch: that one pulls.
                if data.local(&local).is_some_and(|b| b.current) {
                    self.branch_run(vec![crate::domain::sync::pull_args()], Lesson::Pull);
                    return;
                }
                let upstream = data.local(&local).and_then(|b| b.upstream.clone());
                if let Some(args) =
                    upstream.and_then(|u| fast_forward_args(&data.remotes, &local, &u))
                {
                    self.branch_run(vec![args], Lesson::FastForward);
                }
            }
            BranchAct::RebaseOnto(name) => {
                self.branch_run(vec![rebase_args(&name)], Lesson::Rebase)
            }
            BranchAct::Merge(name) => self.branch_run(vec![merge_args(&name)], Lesson::Merge),
            BranchAct::Checkout(local) => self.check_out(Checkout {
                label: format!("Check out {local}"),
                what: local.clone(),
                args: switch_args(&local),
                branch: true,
            }),
            BranchAct::Delete(local) => {
                self.run_in_view(
                    vec![delete_args(&local, false)],
                    Lesson::DeleteBranch,
                    AfterRun::Delete(local),
                );
            }
            BranchAct::SetUpstream(local, upstream) => {
                self.branch_run(
                    vec![upstream_args(Some(&local), &upstream)],
                    Lesson::SetUpstream,
                );
            }
            BranchAct::Rename(old) => {
                let upstream = data.local(&old).and_then(|b| b.upstream.clone());
                self.name_prompt = Some(NamePrompt::Rename {
                    name: old.clone(),
                    old,
                    upstream,
                    remote_too: false,
                });
            }
            BranchAct::CheckoutRemote(name) => {
                let tracked = data.remote_branch(&name).and_then(|b| b.tracked_by.clone());
                let way = match tracked {
                    Some(local) => Checkout {
                        label: format!("Check out {local}"),
                        what: local.clone(),
                        args: switch_args(&local),
                        branch: true,
                    },
                    None => Checkout {
                        label: format!("Check out {name}"),
                        what: name.clone(),
                        args: track_args(&name),
                        branch: true,
                    },
                };
                self.check_out(way);
            }
            BranchAct::DeleteRemote(name) => {
                let Some(branch) = data.remote_branch(&name) else {
                    return;
                };
                let steps = vec![delete_remote_args(&branch.remote, &branch.branch)];
                let question = format!(
                    "Delete the branch {} on {}? Everybody loses it there; commits no other branch has can be gone for good.",
                    branch.branch, branch.remote
                );
                self.branch_ask(
                    steps,
                    "Delete remote branch",
                    question,
                    Lesson::DeleteRemoteBranch,
                );
            }
            BranchAct::PullFastForward(name) => {
                let Some(local) = data.remote_branch(&name).and_then(|b| b.tracked_by.clone())
                else {
                    return;
                };
                if data.local(&local).is_some_and(|b| b.current) {
                    self.branch_run(vec![crate::domain::sync::pull_args()], Lesson::Pull);
                } else if let Some(args) = fast_forward_args(&data.remotes, &local, &name) {
                    self.branch_run(vec![args], Lesson::FastForward);
                }
            }
            BranchAct::PullRebase => self.branch_run(vec![pull_rebase_args()], Lesson::PullRebase),
            BranchAct::TrackThis(name) => {
                self.branch_run(vec![upstream_args(None, &name)], Lesson::SetUpstream);
            }
            BranchAct::PickUpstream(_) | BranchAct::CopyName(_) => {}
        }
    }

    /// Rename the local branch `old` to `new`; with `remote_too` the remote
    /// branch it tracks too, after asking, as that deletes the old one
    /// there.
    pub fn rename_branch(&mut self, old: &str, new: &str, remote_too: bool) {
        self.name_prompt = None;
        let new = new.trim();
        if let Some(why) = bad_name(new) {
            self.toast(why);
            return;
        }
        if new == old {
            return;
        }
        let Some(data) = self.branches_data().cloned() else {
            return;
        };
        let upstream = data.local(old).and_then(|b| b.upstream.clone());
        let upstream = upstream.filter(|_| remote_too);
        let steps = rename_steps(&data.remotes, old, new, upstream.as_deref());
        match upstream {
            Some(upstream) => {
                let question = format!(
                    "Rename {old} to {new}, here and on the remote: push {new} and make it the upstream, then delete {upstream} there?"
                );
                self.branch_ask(steps, "Rename branch", question, Lesson::RenameBranch);
            }
            None => self.branch_run(steps, Lesson::RenameBranch),
        }
    }

    /// "Add remote…": the question for its name and URL.
    pub fn start_add_remote(&mut self) {
        self.name_prompt = Some(NamePrompt::AddRemote {
            name: String::new(),
            url: String::new(),
        });
    }

    /// Add the remote `name` at `url`; the right column shows it then.
    pub fn add_remote(&mut self, name: &str, url: &str) {
        self.name_prompt = None;
        let (name, url) = (name.trim(), url.trim());
        if let Some(why) = bad_name(name) {
            self.toast(why);
            return;
        }
        if url.is_empty() {
            self.toast("The URL is empty");
            return;
        }
        if let Some(view) = &mut self.repo_view {
            view.branches.remote = Some(name.to_owned());
        }
        self.branch_run(vec![add_remote_args(name, url)], Lesson::AddRemote);
    }

    /// Remove the remote `name` from the clone, after asking.
    pub fn remove_remote(&mut self, name: &str) {
        let question = format!(
            "Remove the remote {name}? Its remote branches go from this clone; nothing changes on the remote itself."
        );
        self.branch_ask(
            vec![remove_remote_args(name)],
            "Remove remote",
            question,
            Lesson::RemoveRemote,
        );
    }

    /// Cancel or Esc in the window's question for a name.
    pub fn cancel_name_prompt(&mut self) {
        self.name_prompt = None;
    }

    /// The local branch `name` was not deleted: when git refused because
    /// it is not merged, the offer to delete it anyway.
    pub(super) fn after_delete(&mut self, name: &str, error: Option<&str>) {
        if error.is_some_and(not_merged) {
            let question = format!(
                "{name} is not merged. Delete it anyway? Its commits no other branch has can be gone for good."
            );
            self.branch_ask(
                vec![delete_args(name, true)],
                "Delete branch",
                question,
                Lesson::ForceDeleteBranch,
            );
        }
    }
}
