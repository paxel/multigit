//! The Branches tab of the repository view
//! ([mgit-1069](https://github.com/paxel/multigit/issues/153)): the local
//! branches, the commits of the picked one, and the remote branches of one
//! remote, each with what can be done with it.

use crate::domain::graph::GraphRef;
use crate::domain::sync::Reconcile;
use std::collections::HashSet;

/// A local branch of the left column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalBranch {
    pub name: String,
    /// The commit it is on, by its full hash.
    pub hash: String,
    /// When that commit was made, in seconds since 1970.
    pub time: i64,
    /// The remote branch it tracks (`origin/main`).
    pub upstream: Option<String>,
    /// Commits it has that its upstream has not.
    pub ahead: u32,
    /// Commits its upstream has that it has not.
    pub behind: u32,
    /// Its upstream is gone on the remote.
    pub gone: bool,
    /// It is the checked-out one.
    pub current: bool,
    /// It is the main branch.
    pub main: bool,
    /// It is merged into the main branch, and is not that branch.
    pub merged: bool,
    /// How many remotes have a branch of its name.
    pub on_remotes: usize,
}

/// A remote branch of the right column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    /// As git names it: `origin/feature/x`.
    pub name: String,
    /// The remote: `origin`.
    pub remote: String,
    /// Its name on the remote: `feature/x`.
    pub branch: String,
    pub hash: String,
    pub time: i64,
    /// The local branch that tracks it.
    pub tracked_by: Option<String>,
    /// It is the remote's default branch.
    pub main: bool,
    /// It is merged into the main branch, and is not that branch.
    pub merged: bool,
}

/// Everything the Branches tab holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchesData {
    /// The checked-out branch first, then the newest last commit first.
    pub locals: Vec<LocalBranch>,
    /// Every remote branch of every remote, the newest first.
    pub remote_branches: Vec<RemoteBranch>,
    /// The remotes, by name.
    pub remotes: Vec<String>,
    /// The main branch as a remote branch (`origin/main`), when the clone
    /// knows it.
    pub main: Option<String>,
    /// The branches and tags, for the names on the commits.
    pub refs: Vec<GraphRef>,
}

impl BranchesData {
    pub fn local(&self, name: &str) -> Option<&LocalBranch> {
        self.locals.iter().find(|b| b.name == name)
    }

    pub fn remote_branch(&self, name: &str) -> Option<&RemoteBranch> {
        self.remote_branches.iter().find(|b| b.name == name)
    }

    /// The remote branches of `remote`, the newest first.
    pub fn of_remote<'a>(&'a self, remote: &'a str) -> impl Iterator<Item = &'a RemoteBranch> {
        self.remote_branches
            .iter()
            .filter(move |b| b.remote == remote)
    }

    pub fn current(&self) -> Option<&LocalBranch> {
        self.locals.iter().find(|b| b.current)
    }

    /// The remote the right column starts on: that of the checked-out
    /// branch's upstream, else `origin`, else the first.
    pub fn first_remote(&self) -> Option<&str> {
        let upstream = self
            .current()
            .and_then(|b| b.upstream.as_deref())
            .and_then(|u| remote_part(&self.remotes, u));
        upstream
            .or_else(|| {
                self.remotes
                    .iter()
                    .find(|r| *r == "origin")
                    .map(String::as_str)
            })
            .or_else(|| self.remotes.first().map(String::as_str))
    }
}

/// The remote of the remote branch `name` (`origin` of `origin/x`): the
/// longest remote name it starts with, as a remote's name can hold a `/`.
pub fn remote_part<'a>(remotes: &'a [String], name: &str) -> Option<&'a str> {
    remotes
        .iter()
        .filter(|r| {
            name.strip_prefix(r.as_str())
                .is_some_and(|rest| rest.starts_with('/') && rest.len() > 1)
        })
        .max_by_key(|r| r.len())
        .map(String::as_str)
}

/// The branch of the remote branch `name` after its remote `remote` (as
/// [`remote_part`] found it) and the slash.
fn branch_part<'a>(name: &'a str, remote: &str) -> &'a str {
    name.strip_prefix(remote)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or_default()
}

/// The color of a branch's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    /// A local branch with an upstream that is there, or a remote branch
    /// a local one tracks.
    Green,
    /// A local branch with an upstream whose name more than one remote
    /// has.
    Blue,
    /// A local branch without upstream or whose upstream is gone, or a
    /// remote branch no local one tracks.
    Red,
}

impl LocalBranch {
    pub fn tint(&self) -> Tint {
        match (&self.upstream, self.on_remotes > 1) {
            (None, _) => Tint::Red,
            // Nothing to sync with, as without upstream.
            (Some(_), _) if self.gone => Tint::Red,
            (Some(_), true) => Tint::Blue,
            (Some(_), false) => Tint::Green,
        }
    }

    /// The arrows of lazygit: `↑2↓1`, `gone`, or nothing.
    pub fn arrows(&self) -> String {
        self.arrows_with('\u{2191}', '\u{2193}')
    }

    /// The same with other arrows, for a font that lacks those.
    pub fn arrows_with(&self, up: char, down: char) -> String {
        if self.gone {
            return "gone".to_owned();
        }
        let mut out = String::new();
        if self.ahead > 0 {
            out.push_str(&format!("{up}{}", self.ahead));
        }
        if self.behind > 0 {
            out.push_str(&format!("{down}{}", self.behind));
        }
        out
    }
}

impl RemoteBranch {
    pub fn tint(&self) -> Tint {
        if self.tracked_by.is_some() {
            Tint::Green
        } else {
            Tint::Red
        }
    }
}

/// The sign of the main branch.
pub const MAIN_SIGN: &str = "\u{26a0}";
/// The sign of a branch merged into the main branch.
pub const MERGED_SIGN: &str = "\u{267b}";

/// The signs before a branch's name: main, merged, or none.
pub fn sign(main: bool, merged: bool) -> Option<&'static str> {
    if main {
        Some(MAIN_SIGN)
    } else if merged {
        Some(MERGED_SIGN)
    } else {
        None
    }
}

/// The `--format` of `for-each-ref` for the tab: name, commit, time,
/// upstream, how far apart they are, and what a symbolic name points at.
pub const BRANCH_FORMAT: &str = "--format=%(refname)%09%(objectname)%09%(committerdate:unix)%09%(upstream:short)%09%(upstream:track,nobracket)%09%(symref)";

/// The numbers of `ahead 2, behind 1`, and whether it says `gone`.
fn track(text: &str) -> (u32, u32, bool) {
    let (mut ahead, mut behind) = (0, 0);
    for part in text.split(", ") {
        if let Some(n) = part.strip_prefix("ahead ") {
            ahead = n.trim().parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            behind = n.trim().parse().unwrap_or(0);
        }
    }
    (ahead, behind, text.trim() == "gone")
}

/// What git said about the repository's branches.
pub struct Read<'a> {
    /// `for-each-ref` of `refs/heads` and `refs/remotes` with
    /// [`BRANCH_FORMAT`].
    pub refs: &'a str,
    /// `git remote`: one remote a line.
    pub remotes: &'a str,
    /// The full names of the branches merged into the main branch.
    pub merged: &'a HashSet<String>,
    /// The checked-out branch.
    pub current: Option<&'a str>,
}

/// The remote whose default branch is the main branch: that of the
/// checked-out branch's upstream, else `origin`, else the first that
/// names one.
fn main_branch(
    remotes: &[String],
    heads: &[(String, String)],
    current_upstream: Option<&str>,
) -> Option<String> {
    let of = |remote: &str| {
        heads
            .iter()
            .find(|(r, _)| r == remote)
            .map(|(_, target)| target.clone())
    };
    current_upstream
        .and_then(|u| remote_part(remotes, u))
        .and_then(of)
        .or_else(|| of("origin"))
        .or_else(|| heads.first().map(|(_, target)| target.clone()))
}

/// The tab's lists from what git said.
pub fn parse_branch_refs(read: &Read) -> BranchesData {
    let remotes: Vec<String> = read
        .remotes
        .lines()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_owned)
        .collect();
    let mut locals = Vec::new();
    let mut remote_branches = Vec::new();
    // Each remote's `HEAD`: the remote and the branch it names.
    let mut heads: Vec<(String, String)> = Vec::new();
    for line in read.refs.lines() {
        let mut fields = line.split('\t');
        let (Some(full), Some(hash)) = (fields.next(), fields.next()) else {
            continue;
        };
        let time = fields.next().and_then(|t| t.parse().ok()).unwrap_or(0);
        let upstream = fields.next().unwrap_or_default();
        let tracking = fields.next().unwrap_or_default();
        let symref = fields.next().unwrap_or_default();
        if let Some(name) = full.strip_prefix("refs/heads/") {
            let (ahead, behind, gone) = track(tracking);
            locals.push(LocalBranch {
                name: name.to_owned(),
                hash: hash.to_owned(),
                time,
                upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
                ahead,
                behind,
                gone,
                current: read.current == Some(name),
                main: false,
                merged: false,
                on_remotes: 0,
            });
        } else if let Some(name) = full.strip_prefix("refs/remotes/") {
            let Some(remote) = remote_part(&remotes, name) else {
                continue;
            };
            let branch = branch_part(name, remote);
            if branch == "HEAD" {
                if let Some(target) = symref.strip_prefix("refs/remotes/") {
                    heads.push((remote.to_owned(), target.to_owned()));
                }
                continue;
            }
            remote_branches.push(RemoteBranch {
                name: name.to_owned(),
                remote: remote.to_owned(),
                branch: branch.to_owned(),
                hash: hash.to_owned(),
                time,
                tracked_by: None,
                main: false,
                merged: read.merged.contains(full),
            });
        }
    }
    let current_upstream = locals
        .iter()
        .find(|b| b.current)
        .and_then(|b| b.upstream.clone());
    let main = main_branch(&remotes, &heads, current_upstream.as_deref());
    let main_name = main
        .as_deref()
        .and_then(|m| remote_part(&remotes, m).map(|r| branch_part(m, r)))
        .map(str::to_owned);
    for remote in &mut remote_branches {
        remote.main = heads
            .iter()
            .any(|(r, target)| *r == remote.remote && *target == remote.name);
        remote.merged &= !remote.main;
        remote.tracked_by = locals
            .iter()
            .find(|l| l.upstream.as_deref() == Some(remote.name.as_str()))
            .map(|l| l.name.clone());
    }
    for local in &mut locals {
        local.main = main_name.as_deref() == Some(local.name.as_str());
        local.merged = !local.main && read.merged.contains(&format!("refs/heads/{}", local.name));
        local.on_remotes = remote_branches
            .iter()
            .filter(|r| r.branch == local.name)
            .count();
    }
    locals.sort_by(|a, b| b.current.cmp(&a.current).then(b.time.cmp(&a.time)));
    remote_branches.sort_by(|a, b| b.time.cmp(&a.time).then(a.name.cmp(&b.name)));
    BranchesData {
        locals,
        remote_branches,
        remotes,
        main,
        refs: Vec::new(),
    }
}

/// How many commits of a branch the middle column reads at most.
pub const BRANCH_LOG_LIMIT: usize = 1000;

/// What a branch's menu entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchAct {
    /// Fetch the main branch's remote, then rebase the checked-out branch
    /// onto the main branch.
    RebaseOntoMain,
    /// Push the checked-out branch, as Push does.
    Push,
    /// Move this local branch up to its upstream without switching to it.
    FastForward(String),
    /// Rebase the checked-out branch onto this branch.
    RebaseOnto(String),
    /// Merge this branch into the checked-out one.
    Merge(String),
    /// Switch to this local branch.
    Checkout(String),
    /// Delete this local branch.
    Delete(String),
    /// The remote branches this local branch can track.
    PickUpstream(String),
    /// Make this local branch track this remote branch.
    SetUpstream(String, String),
    /// Ask for the new name of this local branch.
    Rename(String),
    /// Put this name on the clipboard.
    CopyName(String),
    /// Check out this remote branch: its local branch, or a new one that
    /// tracks it.
    CheckoutRemote(String),
    /// Delete this remote branch on its remote, after asking.
    DeleteRemote(String),
    /// Fast-forward the local branch that tracks this remote branch.
    PullFastForward(String),
    /// Pull the checked-out branch, which tracks this one, by rebasing.
    PullRebase,
    /// Make the checked-out branch track this remote branch.
    TrackThis(String),
}

/// An entry of a branch's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchEntry {
    pub label: String,
    pub act: BranchAct,
}

fn entry(label: impl Into<String>, act: BranchAct) -> BranchEntry {
    BranchEntry {
        label: label.into(),
        act,
    }
}

/// The menu of a local branch. `normal`: a branch is checked out and no
/// operation is stopped, so the checked-out branch can be changed.
pub fn local_entries(data: &BranchesData, name: &str, normal: bool) -> Vec<BranchEntry> {
    let Some(branch) = data.local(name) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if branch.upstream.is_some() && !branch.gone {
        out.push(entry(
            "Fast-forward",
            BranchAct::FastForward(name.to_owned()),
        ));
    }
    if branch.current {
        if normal && data.main.is_some() && !branch.main {
            out.push(entry("Rebase onto main", BranchAct::RebaseOntoMain));
        }
        if normal {
            out.push(entry("Push", BranchAct::Push));
        }
    } else {
        if normal {
            out.push(entry(
                format!("Rebase current onto {name}"),
                BranchAct::RebaseOnto(name.to_owned()),
            ));
            out.push(entry(
                format!("Merge {name} into current"),
                BranchAct::Merge(name.to_owned()),
            ));
        }
        out.push(entry("Checkout", BranchAct::Checkout(name.to_owned())));
        out.push(entry("Delete", BranchAct::Delete(name.to_owned())));
    }
    if !data.remote_branches.is_empty() {
        out.push(entry(
            "Set upstream\u{2026}",
            BranchAct::PickUpstream(name.to_owned()),
        ));
    }
    out.push(entry("Rename\u{2026}", BranchAct::Rename(name.to_owned())));
    out.push(entry("Copy name", BranchAct::CopyName(name.to_owned())));
    out
}

/// The menu of a remote branch.
pub fn remote_entries(data: &BranchesData, name: &str, normal: bool) -> Vec<BranchEntry> {
    let Some(branch) = data.remote_branch(name) else {
        return Vec::new();
    };
    let current = data.current();
    let tracked_by_current = current.is_some_and(|c| c.upstream.as_deref() == Some(name));
    let mut out = vec![entry(
        "Checkout",
        BranchAct::CheckoutRemote(name.to_owned()),
    )];
    if let Some(local) = &branch.tracked_by {
        let behind = data.local(local).is_some_and(|l| l.behind > 0);
        if behind || tracked_by_current {
            out.push(entry(
                "Pull --ff-only",
                BranchAct::PullFastForward(name.to_owned()),
            ));
        }
        if tracked_by_current && normal {
            out.push(entry("Pull --rebase", BranchAct::PullRebase));
        }
    }
    if normal && !tracked_by_current {
        out.push(entry(
            format!("Merge {name} into current"),
            BranchAct::Merge(name.to_owned()),
        ));
        out.push(entry(
            format!("Rebase current onto {name}"),
            BranchAct::RebaseOnto(name.to_owned()),
        ));
        out.push(entry(
            "Set as upstream of current",
            BranchAct::TrackThis(name.to_owned()),
        ));
    }
    out.push(entry(
        "Delete on the remote\u{2026}",
        BranchAct::DeleteRemote(name.to_owned()),
    ));
    out.push(entry("Copy name", BranchAct::CopyName(name.to_owned())));
    out
}

/// What a key of the Branches tab does to the branch it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchKey {
    FastForward,
    Rename,
    /// Delete here a local branch, on its remote a remote one.
    Delete,
}

/// The entry of a branch's menu that `key` stands for; `None` when the
/// menu has none, as the key then does nothing.
pub fn key_act(entries: Vec<BranchEntry>, key: BranchKey) -> Option<BranchAct> {
    entries.into_iter().map(|e| e.act).find(|act| match key {
        BranchKey::FastForward => matches!(act, BranchAct::FastForward(_)),
        BranchKey::Rename => matches!(act, BranchAct::Rename(_)),
        BranchKey::Delete => matches!(act, BranchAct::Delete(_) | BranchAct::DeleteRemote(_)),
    })
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

/// Rebase the checked-out branch onto `onto`, merges kept, local changes
/// put aside and back, as Pull rebases.
pub fn rebase_args(onto: &str) -> Vec<String> {
    words(&["rebase", "--rebase-merges", "--autostash", onto])
}

/// Merge `branch` into the checked-out branch with git's message: no
/// editor runs.
pub fn merge_args(branch: &str) -> Vec<String> {
    words(&["merge", "--no-edit", branch])
}

/// The steps of "Rebase onto main": fetch the main branch's remote, then
/// rebase onto it.
pub fn rebase_onto_main_steps(main: &str, remotes: &[String]) -> Vec<Vec<String>> {
    let mut steps = Vec::new();
    if let Some(remote) = remote_part(remotes, main) {
        steps.push(words(&["fetch", remote]));
    }
    steps.push(rebase_args(main));
    steps
}

/// Move the local branch `local` up to its upstream `upstream`
/// (`origin/x`) without switching to it; git refuses what is no
/// fast-forward.
pub fn fast_forward_args(remotes: &[String], local: &str, upstream: &str) -> Option<Vec<String>> {
    let remote = remote_part(remotes, upstream)?;
    let branch = branch_part(upstream, remote);
    Some(vec![
        "fetch".to_owned(),
        remote.to_owned(),
        format!("{branch}:{local}"),
    ])
}

/// Switch to the local branch `name`.
pub fn switch_args(name: &str) -> Vec<String> {
    words(&["switch", name])
}

/// Make a local branch that tracks the remote branch `name`, and switch
/// to it.
pub fn track_args(name: &str) -> Vec<String> {
    words(&["switch", "--track", name])
}

/// Delete the local branch `name`, only when git sees it as merged; with
/// `force` whatever it holds.
pub fn delete_args(name: &str, force: bool) -> Vec<String> {
    words(&["branch", if force { "-D" } else { "-d" }, name])
}

/// Delete the branch `branch` on `remote`.
pub fn delete_remote_args(remote: &str, branch: &str) -> Vec<String> {
    words(&["push", remote, "--delete", branch])
}

/// Make the local branch `local` track `upstream`; without `local` the
/// checked-out one.
pub fn upstream_args(local: Option<&str>, upstream: &str) -> Vec<String> {
    let mut args = vec!["branch".to_owned(), format!("--set-upstream-to={upstream}")];
    if let Some(local) = local {
        args.push(local.to_owned());
    }
    args
}

/// Pull the checked-out branch by rebasing, as Pull's question does.
pub fn pull_rebase_args() -> Vec<String> {
    Reconcile::Rebase.args()
}

/// Rename the local branch `old` to `new`; with `remote_too` the remote
/// branch it tracks (`upstream`) is renamed as well: the branch is pushed
/// under its new name with that as its upstream, then the old one is
/// deleted there.
pub fn rename_steps(
    remotes: &[String],
    old: &str,
    new: &str,
    upstream: Option<&str>,
) -> Vec<Vec<String>> {
    let mut steps = vec![words(&["branch", "-m", old, new])];
    if let Some(upstream) = upstream
        && let Some(remote) = remote_part(remotes, upstream)
    {
        let branch = branch_part(upstream, remote);
        steps.push(words(&["push", "-u", remote, new]));
        steps.push(delete_remote_args(remote, branch));
    }
    steps
}

/// Add the remote `name` at `url`.
pub fn add_remote_args(name: &str, url: &str) -> Vec<String> {
    words(&["remote", "add", name, url])
}

/// Remove the remote `name` and its remote branches from the clone.
pub fn remove_remote_args(name: &str) -> Vec<String> {
    words(&["remote", "remove", name])
}

/// What is wrong with `name` as a branch's new name, if anything.
pub fn bad_name(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        Some("The name is empty")
    } else if name.chars().any(char::is_whitespace) {
        Some("A name has no spaces")
    } else if name.starts_with('-') {
        Some("A name does not start with -")
    } else {
        None
    }
}

/// git refused to delete a branch because it is not merged.
pub fn not_merged(error: &str) -> bool {
    error.contains("not fully merged")
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFS: &str = "refs/heads/main\taaa\t100\torigin/main\t\t\n\
refs/heads/topic\tbbb\t300\torigin/topic\tahead 2, behind 1\t\n\
refs/heads/lone\tccc\t200\t\t\t\n\
refs/heads/old\tddd\t50\torigin/old\tgone\t\n\
refs/remotes/origin/HEAD\taaa\t100\t\t\trefs/remotes/origin/main\n\
refs/remotes/origin/main\taaa\t100\t\t\t\n\
refs/remotes/origin/topic\teee\t250\t\t\t\n\
refs/remotes/origin/done\tfff\t20\t\t\t\n\
refs/remotes/up/stream/topic\tggg\t400\t\t\t\n";

    fn data(current: Option<&str>) -> BranchesData {
        let merged: HashSet<String> = [
            "refs/heads/main",
            "refs/heads/old",
            "refs/remotes/origin/main",
            "refs/remotes/origin/done",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        parse_branch_refs(&Read {
            refs: REFS,
            remotes: "origin\nup/stream\n",
            merged: &merged,
            current,
        })
    }

    #[test]
    fn the_checked_out_branch_is_first_then_the_newest() {
        let d = data(Some("lone"));
        let names: Vec<&str> = d.locals.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["lone", "topic", "main", "old"]);
        let remotes: Vec<&str> = d.remote_branches.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(
            remotes,
            [
                "up/stream/topic",
                "origin/topic",
                "origin/main",
                "origin/done"
            ]
        );
    }

    #[test]
    fn colors_arrows_and_signs_say_what_a_branch_is() {
        let d = data(Some("main"));
        let topic = d.local("topic").unwrap();
        assert_eq!(topic.arrows(), "\u{2191}2\u{2193}1");
        // origin and up/stream both have a topic.
        assert_eq!(topic.tint(), Tint::Blue);
        assert_eq!(d.local("main").unwrap().tint(), Tint::Green);
        assert_eq!(d.local("lone").unwrap().tint(), Tint::Red);
        assert_eq!(d.local("old").unwrap().arrows(), "gone");
        assert_eq!(d.local("old").unwrap().tint(), Tint::Red);
        assert_eq!(d.main.as_deref(), Some("origin/main"));
        let main = d.local("main").unwrap();
        assert!(main.main && !main.merged);
        assert!(d.local("old").unwrap().merged);
        assert_eq!(sign(main.main, main.merged), Some(MAIN_SIGN));
        let done = d.remote_branch("origin/done").unwrap();
        assert!(done.merged && !done.main);
        assert_eq!(done.tint(), Tint::Red);
        assert_eq!(sign(done.main, done.merged), Some(MERGED_SIGN));
        let up = d.remote_branch("up/stream/topic").unwrap();
        assert_eq!(
            (up.remote.as_str(), up.branch.as_str()),
            ("up/stream", "topic")
        );
        let origin_topic = d.remote_branch("origin/topic").unwrap();
        assert_eq!(origin_topic.tracked_by.as_deref(), Some("topic"));
        assert_eq!(origin_topic.tint(), Tint::Green);
        assert_eq!(d.first_remote(), Some("origin"));
        assert_eq!(d.of_remote("up/stream").count(), 1);
    }

    #[test]
    fn menus_offer_what_fits_the_branch() {
        let d = data(Some("main"));
        let labels = |entries: Vec<BranchEntry>| -> Vec<String> {
            entries.into_iter().map(|e| e.label).collect()
        };
        assert_eq!(
            labels(local_entries(&d, "main", true)),
            [
                "Fast-forward",
                "Push",
                "Set upstream\u{2026}",
                "Rename\u{2026}",
                "Copy name"
            ]
        );
        let topic = labels(local_entries(&d, "topic", true));
        assert_eq!(topic[0], "Fast-forward");
        assert!(topic.contains(&"Rebase current onto topic".to_owned()));
        assert!(topic.contains(&"Merge topic into current".to_owned()));
        assert!(topic.contains(&"Delete".to_owned()));
        // While an operation is stopped the checked-out branch is left be.
        let stopped = labels(local_entries(&d, "topic", false));
        assert!(!stopped.iter().any(|l| l.starts_with("Rebase")));
        let on_topic = data(Some("topic"));
        assert_eq!(
            local_entries(&on_topic, "topic", true)[1].act,
            BranchAct::RebaseOntoMain
        );
        // Every branch whose upstream is there fast-forwards, the
        // checked-out one too; one whose upstream is gone does not.
        assert_eq!(
            key_act(
                local_entries(&on_topic, "topic", true),
                BranchKey::FastForward
            ),
            Some(BranchAct::FastForward("topic".into()))
        );
        assert_eq!(
            key_act(local_entries(&d, "old", true), BranchKey::FastForward),
            None
        );
        assert_eq!(
            key_act(local_entries(&d, "lone", true), BranchKey::FastForward),
            None
        );
        assert_eq!(
            key_act(local_entries(&d, "lone", true), BranchKey::Delete),
            Some(BranchAct::Delete("lone".into()))
        );
        assert_eq!(
            key_act(remote_entries(&d, "origin/done", true), BranchKey::Delete),
            Some(BranchAct::DeleteRemote("origin/done".into()))
        );
        // The checked-out branch is not deleted.
        assert_eq!(
            key_act(local_entries(&d, "main", true), BranchKey::Delete),
            None
        );
        // Only a local branch is renamed.
        assert_eq!(
            key_act(local_entries(&d, "lone", true), BranchKey::Rename),
            Some(BranchAct::Rename("lone".into()))
        );
        assert_eq!(
            key_act(remote_entries(&d, "origin/done", true), BranchKey::Rename),
            None
        );
        let main_remote = labels(remote_entries(&d, "origin/main", true));
        assert!(main_remote.contains(&"Pull --rebase".to_owned()));
        assert!(!main_remote.iter().any(|l| l.starts_with("Merge")));
        let done = labels(remote_entries(&d, "origin/done", true));
        assert!(done.contains(&"Merge origin/done into current".to_owned()));
        assert!(done.contains(&"Set as upstream of current".to_owned()));
        assert!(!done.iter().any(|l| l.starts_with("Pull")));
    }

    #[test]
    fn commands_are_built_for_the_branch_and_its_remote() {
        let remotes = vec!["origin".to_owned(), "up/stream".to_owned()];
        assert_eq!(
            fast_forward_args(&remotes, "topic", "up/stream/topic"),
            Some(words(&["fetch", "up/stream", "topic:topic"]))
        );
        assert_eq!(
            rebase_onto_main_steps("origin/main", &remotes),
            [
                words(&["fetch", "origin"]),
                words(&["rebase", "--rebase-merges", "--autostash", "origin/main"])
            ]
        );
        assert_eq!(
            rename_steps(&remotes, "a", "b", Some("origin/a")),
            [
                words(&["branch", "-m", "a", "b"]),
                words(&["push", "-u", "origin", "b"]),
                words(&["push", "origin", "--delete", "a"]),
            ]
        );
        assert_eq!(rename_steps(&remotes, "a", "b", None).len(), 1);
        assert_eq!(
            upstream_args(Some("x"), "origin/x"),
            words(&["branch", "--set-upstream-to=origin/x", "x"])
        );
        assert_eq!(bad_name("my branch"), Some("A name has no spaces"));
        assert_eq!(bad_name("ok/name"), None);
        assert!(not_merged("error: the branch 'x' is not fully merged"));
    }
}
