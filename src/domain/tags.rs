//! Tags set and deleted from the repository view
//! ([mgit-1070](https://github.com/paxel/multigit/issues/154)): on a
//! commit, here and on the remote.

use crate::domain::remote::remote_of;
use crate::domain::repo::Snapshot;

/// What a tag entry of a menu does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagAct {
    /// Ask for the name and message of a new tag on this commit.
    Set(String),
    /// Send this tag to the remote.
    Push(String),
    /// Delete this tag here, after asking.
    Delete(String),
    /// Delete this tag on the remote, after asking.
    DeleteRemote(String),
    /// Delete this tag here and on the remote, after asking.
    DeleteBoth(String),
}

/// A tag entry of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagEntry {
    pub label: String,
    pub act: TagAct,
}

/// The tag entries of a commit that has the tags `tags`; with a `remote`
/// the ones that reach it too.
pub fn tag_entries(hash: &str, tags: &[String], remote: Option<&str>) -> Vec<TagEntry> {
    let mut out = vec![TagEntry {
        label: "Set tag\u{2026}".to_owned(),
        act: TagAct::Set(hash.to_owned()),
    }];
    for tag in tags {
        let entry = |label: String, act: TagAct| TagEntry { label, act };
        if let Some(remote) = remote {
            out.push(entry(
                format!("Push tag {tag} to {remote}"),
                TagAct::Push(tag.clone()),
            ));
        }
        out.push(entry(
            format!("Delete tag {tag}\u{2026}"),
            TagAct::Delete(tag.clone()),
        ));
        if let Some(remote) = remote {
            out.push(entry(
                format!("Delete tag {tag} on {remote}\u{2026}"),
                TagAct::DeleteRemote(tag.clone()),
            ));
            out.push(entry(
                format!("Delete tag {tag} here and on {remote}\u{2026}"),
                TagAct::DeleteBoth(tag.clone()),
            ));
        }
    }
    out
}

/// The remote tags go to: that of the checked-out branch's upstream, else
/// `origin`, else the only remote.
pub fn tag_remote(snapshot: &Snapshot) -> Option<String> {
    let upstream = snapshot
        .status
        .tracking
        .as_deref()
        .and_then(|branch| remote_of(&snapshot.remotes, branch))
        .map(|r| r.name.clone());
    upstream
        .or_else(|| {
            snapshot
                .remotes
                .iter()
                .find(|r| r.name == "origin")
                .map(|r| r.name.clone())
        })
        .or_else(|| match snapshot.remotes.as_slice() {
            [only] => Some(only.name.clone()),
            _ => None,
        })
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

/// The tag `name` on the commit `hash`: annotated with `message`, or
/// lightweight when it is empty.
pub fn set_tag_args(name: &str, hash: &str, message: &str) -> Vec<String> {
    if message.trim().is_empty() {
        words(&["tag", name, hash])
    } else {
        words(&["tag", "-a", name, "-m", message.trim(), hash])
    }
}

/// Send the tag `name` to `remote`.
pub fn push_tag_args(remote: &str, name: &str) -> Vec<String> {
    vec![
        "push".to_owned(),
        remote.to_owned(),
        format!("refs/tags/{name}"),
    ]
}

/// Delete the tag `name` here.
pub fn delete_tag_args(name: &str) -> Vec<String> {
    words(&["tag", "-d", name])
}

/// Delete the tag `name` on `remote`.
pub fn delete_remote_tag_args(remote: &str, name: &str) -> Vec<String> {
    vec![
        "push".to_owned(),
        remote.to_owned(),
        "--delete".to_owned(),
        format!("refs/tags/{name}"),
    ]
}

/// What is wrong with `name` as a tag's name, if anything.
pub fn bad_tag(name: &str) -> Option<&'static str> {
    crate::domain::branches::bad_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_offers_a_new_tag_and_its_tags_here_and_on_the_remote() {
        let labels = |entries: Vec<TagEntry>| -> Vec<String> {
            entries.into_iter().map(|e| e.label).collect()
        };
        assert_eq!(
            labels(tag_entries("abc", &[], Some("origin"))),
            ["Set tag\u{2026}"]
        );
        assert_eq!(
            labels(tag_entries("abc", &["v1".to_owned()], Some("origin"))),
            [
                "Set tag\u{2026}",
                "Push tag v1 to origin",
                "Delete tag v1\u{2026}",
                "Delete tag v1 on origin\u{2026}",
                "Delete tag v1 here and on origin\u{2026}",
            ]
        );
        assert_eq!(
            labels(tag_entries("abc", &["v1".to_owned()], None)),
            ["Set tag\u{2026}", "Delete tag v1\u{2026}"]
        );
    }

    #[test]
    fn an_empty_message_makes_a_lightweight_tag() {
        assert_eq!(
            set_tag_args("v1", "abc", "  "),
            words(&["tag", "v1", "abc"])
        );
        assert_eq!(
            set_tag_args("v1", "abc", "First"),
            words(&["tag", "-a", "v1", "-m", "First", "abc"])
        );
        assert_eq!(
            push_tag_args("origin", "v1"),
            words(&["push", "origin", "refs/tags/v1"])
        );
        assert_eq!(
            delete_remote_tag_args("origin", "v1"),
            words(&["push", "origin", "--delete", "refs/tags/v1"])
        );
        assert_eq!(bad_tag("v 1"), Some("A name has no spaces"));
    }

    #[test]
    fn tags_go_to_the_upstream_s_remote_else_origin_else_the_only_one() {
        use crate::domain::remote::Remote;
        use crate::domain::status::{Counts, Head, Status, Upstream};
        let remote = |name: &str| Remote {
            name: name.into(),
            url: format!("https://example.com/{name}.git"),
        };
        let mut snap = Snapshot::of(Status {
            head: Head::Branch("main".into()),
            upstream: Upstream::None,
            tracking: None,
            counts: Counts::default(),
            changed_paths: vec![],
        });
        assert_eq!(tag_remote(&snap), None);
        snap.remotes = vec![remote("fork")];
        assert_eq!(tag_remote(&snap).as_deref(), Some("fork"));
        snap.remotes = vec![remote("fork"), remote("origin")];
        assert_eq!(tag_remote(&snap).as_deref(), Some("origin"));
        snap.status.tracking = Some("fork/main".into());
        assert_eq!(tag_remote(&snap).as_deref(), Some("fork"));
    }
}
