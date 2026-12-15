//! The commit message as it is written in the commit dialog: one box whose
//! first line is the subject.

/// Characters of a subject that git tools show whole; the rest of a longer
/// one is marked.
pub const SUBJECT_LIMIT: usize = 72;

/// The message as it is committed: without the empty lines at its end, and
/// with an empty line between the subject and a body written straight
/// under it.
pub fn finish(text: &str) -> String {
    let mut lines: Vec<&str> = text.trim_end().lines().collect();
    if lines.get(1).is_some_and(|line| !line.trim().is_empty()) {
        lines.insert(1, "");
    }
    lines.join("\n")
}

/// Enter was pressed the third time in a row at the end of the text: the
/// text ends with three line breaks and the cursor (a byte position)
/// stands after them. That sends the message.
pub fn sends(text: &str, cursor: usize) -> bool {
    cursor >= text.len() && text.ends_with("\n\n\n")
}

/// The subject split where it grows too long: what git tools show whole,
/// and what is past [`SUBJECT_LIMIT`].
pub fn subject_parts(subject: &str) -> (&str, &str) {
    match subject.char_indices().nth(SUBJECT_LIMIT) {
        Some((at, _)) => subject.split_at(at),
        None => (subject, ""),
    }
}

/// Where the first ticket key in `text` stands, as a byte range: letters
/// and digits that start with a letter, a `-` and a number
/// (`[A-Za-z][A-Za-z0-9]+-\d+`, `ABC-12`, `mgit-1000`), with no letter or
/// digit right before or after it.
pub fn ticket_key(text: &str) -> Option<std::ops::Range<usize>> {
    let bytes = text.as_bytes();
    let alnum = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_alphanumeric);
    for start in 0..bytes.len() {
        let first = bytes.get(start).is_some_and(u8::is_ascii_alphabetic);
        if !first || start.checked_sub(1).is_some_and(alnum) {
            continue;
        }
        let mut at = start.saturating_add(1);
        while alnum(at) {
            at = at.saturating_add(1);
        }
        if at.saturating_sub(start) < 2 || bytes.get(at) != Some(&b'-') {
            continue;
        }
        let digits = at.saturating_add(1);
        let mut end = digits;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end = end.saturating_add(1);
        }
        if end > digits && !alnum(end) {
            return Some(start..end);
        }
    }
    None
}

/// What the commit dialog starts with: the ticket key of the branch, or
/// else of the previous commit, written the way the previous commit wrote
/// its key (`[ABC-9] Fix` gives `[ABC-12] `, `ABC-9: Fix` gives
/// `ABC-12: `), and as `[KEY] ` when that has none. Empty without a key.
pub fn prefill(branch: Option<&str>, previous: Option<&str>) -> String {
    let previous = previous.unwrap_or_default();
    let before = ticket_key(previous);
    let key = branch
        .and_then(|b| ticket_key(b).and_then(|r| b.get(r)))
        .or_else(|| before.clone().and_then(|r| previous.get(r)));
    let Some(key) = key else {
        return String::new();
    };
    let Some(range) = before else {
        return format!("[{key}] ");
    };
    let prefix = previous.get(..range.start).unwrap_or_default();
    let rest = previous.get(range.end..).unwrap_or_default();
    let suffix: String = rest.chars().take_while(|c| !c.is_alphanumeric()).collect();
    format!("{prefix}{key}{suffix}")
}

/// What the commit dialog starts with by the user's template: the ID the
/// expression `pattern` finds in the branch name (its first group, else
/// the whole match) put where the template says `{id}`. Empty when the
/// branch name has none or the expression is not one. `None` while the
/// expression or the template is empty: then [`prefill`] fills in.
pub fn from_template(pattern: &str, template: &str, branch: Option<&str>) -> Option<String> {
    if pattern.trim().is_empty() || template.is_empty() {
        return None;
    }
    let Ok(expression) = regex::Regex::new(pattern) else {
        return Some(String::new());
    };
    let id = branch
        .and_then(|b| expression.captures(b))
        .and_then(|c| c.get(1).or_else(|| c.get(0)))
        .map(|m| m.as_str());
    Some(id.map_or_else(String::new, |id| template.replace("{id}", id)))
}

/// How many earlier messages Shift+Up reaches.
pub const HISTORY_LIMIT: usize = 100;

/// The messages of `git log --format=%B%x00`: one a commit, newest first,
/// without the empty lines at their ends.
pub fn parse_messages(out: &str) -> Vec<String> {
    out.split('\0')
        .map(|m| m.trim_matches('\n').to_owned())
        .filter(|m| !m.trim().is_empty())
        .collect()
}

/// The earlier commit messages the commit box steps through, and what was
/// typed before the first step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageHistory {
    /// Newest first.
    pub messages: Vec<String>,
    /// The message shown; `None` while the typed text is.
    at: Option<usize>,
    draft: String,
}

impl MessageHistory {
    /// One message further back, in place of `text`; `None` at the oldest.
    pub fn back(&mut self, text: &str) -> Option<String> {
        let next = self.at.map_or(0, |at| at.saturating_add(1));
        let message = self.messages.get(next)?.clone();
        if self.at.is_none() {
            self.draft = text.to_owned();
        }
        self.at = Some(next);
        Some(message)
    }

    /// One message forward; past the newest the typed text comes back.
    /// `None` while the typed text is shown.
    pub fn forward(&mut self) -> Option<String> {
        match self.at? {
            0 => {
                self.at = None;
                Some(std::mem::take(&mut self.draft))
            }
            at => {
                let back = at.saturating_sub(1);
                self.at = Some(back);
                self.messages.get(back).cloned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_up_and_down_step_through_the_messages_and_back_to_the_draft() {
        let mut history = MessageHistory {
            messages: parse_messages("Second\n\nWith a body.\n\0First\n\0"),
            ..MessageHistory::default()
        };
        assert_eq!(history.messages, ["Second\n\nWith a body.", "First"]);
        assert_eq!(history.forward(), None);
        assert_eq!(history.back("typed"), Some("Second\n\nWith a body.".into()));
        assert_eq!(history.back("ignored"), Some("First".into()));
        assert_eq!(history.back("ignored"), None, "the oldest stays");
        assert_eq!(history.forward(), Some("Second\n\nWith a body.".into()));
        assert_eq!(history.forward(), Some("typed".into()));
        assert_eq!(history.forward(), None);
    }

    #[test]
    fn the_template_takes_the_id_the_expression_finds_in_the_branch() {
        let jira = r"[A-Z][A-Z0-9]+-\d+";
        assert_eq!(
            from_template(jira, "{id} ", Some("feature/PROJ-123-login")),
            Some("PROJ-123 ".to_owned())
        );
        // A group picks a part of the match.
        assert_eq!(
            from_template(r"issue-(\d+)", "#{id}: ", Some("issue-42-fix")),
            Some("#42: ".to_owned())
        );
        // No ID, no branch, or no expression: an empty box.
        assert_eq!(
            from_template(jira, "{id} ", Some("main")),
            Some(String::new())
        );
        assert_eq!(from_template(jira, "{id} ", None), Some(String::new()));
        assert_eq!(from_template("(", "{id} ", Some("x")), Some(String::new()));
        // Not set up: the built-in prefill fills in.
        assert_eq!(from_template("", "{id} ", Some("PROJ-1")), None);
        assert_eq!(from_template(jira, "", Some("PROJ-1")), None);
    }

    #[test]
    fn the_message_gets_its_empty_line_once_and_loses_the_ones_at_its_end() {
        assert_eq!(finish("Fix it\n\n\n"), "Fix it");
        assert_eq!(finish("Fix it\nBecause."), "Fix it\n\nBecause.");
        assert_eq!(finish("Fix it\n\nBecause."), "Fix it\n\nBecause.");
        assert_eq!(
            finish("Fix it\n\nBecause.\nAnd so.\n\n"),
            "Fix it\n\nBecause.\nAnd so."
        );
        assert_eq!(finish("  \n"), "");
    }

    #[test]
    fn three_enters_at_the_end_send_and_nowhere_else() {
        let text = "Fix it\n\n\n";
        assert!(sends(text, text.len()));
        assert!(!sends(text, 3), "the cursor is not at the end");
        assert!(!sends("Fix it\n\n", 8));
        let middle = "Fix\n\n\nit";
        assert!(!sends(middle, 6));
    }

    #[test]
    fn a_long_subject_is_split_at_the_limit() {
        let long = "x".repeat(80);
        let (shown, past) = subject_parts(&long);
        assert_eq!((shown.len(), past.len()), (72, 8));
        assert_eq!(subject_parts("short"), ("short", ""));
        let wide = "\u{e4}".repeat(73);
        assert_eq!(subject_parts(&wide).1, "\u{e4}");
    }

    #[test]
    fn a_ticket_key_stands_on_its_own() {
        fn key(text: &str) -> Option<&str> {
            ticket_key(text).and_then(|r| text.get(r))
        }
        assert_eq!(key("feature/ABC-12-login"), Some("ABC-12"));
        assert_eq!(key("[mgit-1000] Keep test apps"), Some("mgit-1000"));
        assert_eq!(key("fix(PROJ2-7): x"), Some("PROJ2-7"));
        assert_eq!(key("A-1 is too short"), None);
        assert_eq!(key("xABC-1y"), None);
        assert_eq!(key("ABC-12x then DEF-3"), Some("DEF-3"));
        assert_eq!(key("feature/master/lazzygit_clone"), None);
    }

    #[test]
    fn the_prefill_takes_the_key_of_the_branch_in_the_form_of_the_last_commit() {
        let last = Some("[ABC-9] Fix logout");
        assert_eq!(prefill(Some("feature/ABC-12-login"), last), "[ABC-12] ");
        assert_eq!(prefill(Some("main"), last), "[ABC-9] ");
        assert_eq!(prefill(Some("ABC-12"), Some("ABC-9: Fix")), "ABC-12: ");
        assert_eq!(
            prefill(Some("ABC-12"), Some("fix(ABC-9): x")),
            "fix(ABC-12): "
        );
        assert_eq!(
            prefill(Some("feature/ABC-12"), Some("Fix logout")),
            "[ABC-12] "
        );
        assert_eq!(prefill(None, None), "");
        assert_eq!(prefill(Some("main"), Some("Fix logout")), "");
    }
}
