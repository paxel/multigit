//! Tags set and deleted from the repository view
//! ([mgit-1070](https://github.com/paxel/multigit/issues/154)).

use super::{AfterRun, App, PendingRun, steps_line};
use crate::domain::checkout::Checkout;
use crate::domain::command::Job;
use crate::domain::graph::RefKind;
use crate::domain::tags::{
    TagAct, TagEntry, bad_tag, delete_remote_tag_args, delete_tag_args, push_tag_args,
    set_tag_args, tag_entries, tag_remote,
};
use crate::domain::teach::Lesson;

/// The window's question for a new tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagPrompt {
    /// The commit it goes on, by its full hash.
    pub hash: String,
    pub name: String,
    /// Empty makes a lightweight tag.
    pub message: String,
    /// The tag goes to `remote` too.
    pub push: bool,
    pub remote: Option<String>,
}

impl<G: Default> App<G> {
    /// The remote the open view's tags go to.
    pub fn view_tag_remote(&self) -> Option<String> {
        self.view_snapshot().and_then(tag_remote)
    }

    /// The tags on the commit `hash`, as the view's lists know them.
    pub fn tags_on(&self, hash: &str) -> Vec<String> {
        let Some(view) = &self.repo_view else {
            return Vec::new();
        };
        let mut tags: Vec<String> = Vec::new();
        if let Some(Ok(details)) = &view.details
            && let Some(commit) = details.commits.iter().find(|c| c.hash == hash)
        {
            tags.extend(commit.tags.iter().cloned());
        }
        let refs = [
            view.graph
                .as_ref()
                .and_then(|g| g.as_ref().ok())
                .map(|g| &g.refs),
            view.branches
                .data
                .as_ref()
                .and_then(|d| d.as_ref().ok())
                .map(|d| &d.refs),
        ];
        for refs in refs.into_iter().flatten() {
            tags.extend(
                refs.iter()
                    .filter(|r| r.kind == RefKind::Tag && r.hash == hash)
                    .map(|r| r.name.clone()),
            );
        }
        tags.sort();
        tags.dedup();
        tags
    }

    /// The tag entries of the menu of the commit `hash`.
    pub fn tag_entries_of(&self, hash: &str) -> Vec<TagEntry> {
        let remote = self.view_tag_remote();
        tag_entries(hash, &self.tags_on(hash), remote.as_deref())
    }

    /// Ask before `steps` run.
    fn tag_ask(&mut self, steps: Vec<Vec<String>>, question: String, lesson: Lesson) {
        let Some(view) = &self.repo_view else {
            return;
        };
        self.confirm = Some(PendingRun {
            command: steps_line(&steps),
            job: Job::Steps(steps),
            repos: vec![view.repo.clone()],
            ask: Some(("Delete tag".to_owned(), question)),
            commit_after: false,
            pick_after: false,
            lesson: Some(lesson),
        });
    }

    /// Do what a tag entry says. "Set tag…" opens the window's question.
    pub fn tag_act(&mut self, act: TagAct) {
        let remote = self.view_tag_remote();
        match act {
            TagAct::Set(hash) => {
                self.tag_prompt = Some(TagPrompt {
                    hash,
                    name: String::new(),
                    message: String::new(),
                    push: false,
                    remote,
                });
            }
            TagAct::Push(tag) => {
                if let Some(remote) = remote {
                    let steps = vec![push_tag_args(&remote, &tag)];
                    self.run_in_view(steps, Lesson::PushTag, AfterRun::Refresh);
                }
            }
            TagAct::Delete(tag) => {
                let question = format!("Delete the tag {tag} here? The remote keeps its own.");
                self.tag_ask(vec![delete_tag_args(&tag)], question, Lesson::DeleteTag);
            }
            TagAct::DeleteRemote(tag) => {
                if let Some(remote) = remote {
                    let question =
                        format!("Delete the tag {tag} on {remote}? Everybody loses it there.");
                    let steps = vec![delete_remote_tag_args(&remote, &tag)];
                    self.tag_ask(steps, question, Lesson::DeleteRemoteTag);
                }
            }
            TagAct::DeleteBoth(tag) => {
                if let Some(remote) = remote {
                    let question = format!(
                        "Delete the tag {tag} here and on {remote}? Everybody loses it there."
                    );
                    // The remote first: when that fails, the tag is still
                    // here, and so is the entry to try again.
                    let steps = vec![delete_remote_tag_args(&remote, &tag), delete_tag_args(&tag)];
                    self.tag_ask(steps, question, Lesson::DeleteTagBoth);
                }
            }
            TagAct::DeleteOn { remote, tag } => {
                let question =
                    format!("Delete the tag {tag} on {remote}? Everybody loses it there.");
                let steps = vec![delete_remote_tag_args(&remote, &tag)];
                self.tag_ask(steps, question, Lesson::DeleteRemoteTag);
            }
            TagAct::Checkout(rev) => {
                let what = rev
                    .strip_prefix("refs/tags/")
                    .map_or_else(|| rev.chars().take(7).collect(), str::to_owned);
                self.check_out(Checkout {
                    label: format!("Check out {what}"),
                    what,
                    args: vec!["switch".to_owned(), "--detach".to_owned(), rev],
                    branch: false,
                });
            }
            // Copying belongs to the frontend.
            TagAct::CopyName(_) => {}
        }
    }

    /// Set the tag `name` on the commit `hash`, annotated with `message`
    /// or lightweight without one; with `push` it goes to the remote too.
    pub fn set_tag(&mut self, hash: &str, name: &str, message: &str, push: bool) {
        self.tag_prompt = None;
        let name = name.trim();
        if let Some(why) = bad_tag(name) {
            self.toast(why);
            return;
        }
        let mut steps = vec![set_tag_args(name, hash, message)];
        if push && let Some(remote) = self.view_tag_remote() {
            steps.push(push_tag_args(&remote, name));
        }
        self.run_in_view(steps, Lesson::SetTag, AfterRun::Refresh);
    }

    /// Cancel or Esc in the window's question for a tag.
    pub fn cancel_tag_prompt(&mut self) {
        self.tag_prompt = None;
    }
}
