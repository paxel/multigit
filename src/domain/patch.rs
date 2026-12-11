//! A patch of some of the lines a commit added to a file or took from it,
//! made from the commit's diff of that file. Taken back from the branch it
//! removes just those lines from the commit ([mgit-1064](https://github.com/paxel/multigit/issues/147)).

use std::collections::BTreeSet;

/// The lines of a diff, by their place: split at line breaks only, so a
/// carriage return stays with its line. The places are those of
/// `str::lines`.
fn split(diff: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = diff.split('\n').collect();
    if diff.ends_with('\n') || diff.is_empty() {
        lines.pop();
    }
    lines
}

/// A hunk of a diff: where it starts in the commit's version of the file,
/// how many lines it has there, and the places of its lines in the diff.
struct Hunk {
    new_start: u64,
    new_count: u64,
    body: std::ops::Range<usize>,
}

/// The two counts of a range of a hunk header, `start,count` or `start`.
fn range(text: &str) -> Option<(u64, u64)> {
    match text.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

/// The ranges of a hunk header: `@@ -a,b +c,d @@ …`.
fn header(line: &str) -> Option<((u64, u64), (u64, u64))> {
    let mut parts = line.strip_prefix("@@ ")?.split(' ');
    let old = range(parts.next()?.strip_prefix('-')?)?;
    let new = range(parts.next()?.strip_prefix('+')?)?;
    Some((old, new))
}

/// The hunks of a file's diff. Each ends when its header's counts are
/// used up, so an empty context line (as git writes it with
/// `diff.suppressBlankEmpty`) belongs to it.
fn hunks(lines: &[&str]) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let Some(((_, mut old), (new_start, new_count))) = lines.get(at).copied().and_then(header)
        else {
            at = at.saturating_add(1);
            continue;
        };
        let mut new = new_count;
        let start = at.saturating_add(1);
        at = start;
        while at < lines.len() && (old > 0 || new > 0 || is_marker(lines, at)) {
            match lines.get(at).and_then(|l| l.chars().next()) {
                Some('-') => old = old.saturating_sub(1),
                Some('+') => new = new.saturating_sub(1),
                Some('\\') => {}
                Some(' ') | None => {
                    old = old.saturating_sub(1);
                    new = new.saturating_sub(1);
                }
                Some(_) => break,
            }
            at = at.saturating_add(1);
        }
        hunks.push(Hunk {
            new_start,
            new_count,
            body: start..at,
        });
    }
    hunks
}

/// Whether the line at `at` is git's "\ No newline at end of file".
fn is_marker(lines: &[&str], at: usize) -> bool {
    lines.get(at).is_some_and(|l| l.starts_with('\\'))
}

/// The places of the lines a commit added or took away in its diff of one
/// file: the `+` and `-` lines of its hunks. Only these can be picked.
pub fn changed_lines(diff: &str) -> Vec<usize> {
    let lines = split(diff);
    hunks(&lines)
        .into_iter()
        .flat_map(|hunk| hunk.body)
        .filter(|&at| {
            lines
                .get(at)
                .is_some_and(|l| l.starts_with('+') || l.starts_with('-'))
        })
        .collect()
}

/// The mode a header line of the diff gives, after `prefix`.
fn mode<'a>(lines: &[&'a str], prefix: &str) -> Option<&'a str> {
    lines
        .iter()
        .take_while(|l| !l.starts_with("@@"))
        .find_map(|l| l.strip_prefix(prefix))
        .map(str::trim)
}

/// A file name as a patch writes it: with `prefix`, and in quotes when
/// it holds a quote, a backslash or a control character.
fn name(prefix: &str, path: &str) -> String {
    let whole = format!("{prefix}{path}");
    if !whole
        .chars()
        .any(|c| c == '"' || c == '\\' || c.is_control())
    {
        return whole;
    }
    let mut quoted = String::from("\"");
    for c in whole.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            c if c.is_control() => {
                let mut bytes = [0; 4];
                for byte in c.encode_utf8(&mut bytes).bytes() {
                    quoted.push_str(&format!("\\{byte:03o}"));
                }
            }
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

/// A line of a hunk of the patch: ' ', '-' or '+', what follows it, and
/// git's "\\ No newline at end of file" after it, if any.
struct Entry<'a> {
    sign: char,
    text: &'a str,
    marker: Option<&'a str>,
}

/// The lines of context the patch keeps around a change, as git does.
const CONTEXT: usize = 3;

/// Write the `entries` of a hunk to `body`, with no more context around
/// the changes than [`CONTEXT`], which may part it into several hunks.
/// Its first line is at `old` in the version without the picked lines and
/// at `new` in the commit's. Returns how many lines longer the first is.
fn write_hunks(entries: &[Entry], old: i64, new: i64, body: &mut String) -> i64 {
    // Where each line is on both sides.
    let mut places = Vec::with_capacity(entries.len());
    let (mut at_old, mut at_new) = (old, new);
    for entry in entries {
        places.push((at_old, at_new));
        if entry.sign != '+' {
            at_old = at_old.saturating_add(1);
        }
        if entry.sign != '-' {
            at_new = at_new.saturating_add(1);
        }
    }
    let changes: Vec<usize> = (0..entries.len())
        .filter(|&i| entries.get(i).is_some_and(|e| e.sign != ' '))
        .collect();
    let keep = |i: usize| changes.iter().any(|&c| c.abs_diff(i) <= CONTEXT);
    let mut i = 0;
    while i < entries.len() {
        if !keep(i) {
            i = i.saturating_add(1);
            continue;
        }
        let from = i;
        while i < entries.len() && keep(i) {
            i = i.saturating_add(1);
        }
        let part = entries.get(from..i).unwrap_or_default();
        let old_count = part.iter().filter(|e| e.sign != '+').count();
        let new_count = part.iter().filter(|e| e.sign != '-').count();
        let (old_at, new_at) = places.get(from).copied().unwrap_or((old, new));
        let start = |at: i64, count: usize| if count == 0 { at.saturating_sub(1) } else { at };
        body.push_str(&format!(
            "@@ -{},{old_count} +{},{new_count} @@\n",
            start(old_at, old_count).max(0),
            start(new_at, new_count).max(0),
        ));
        for entry in part {
            body.push(entry.sign);
            body.push_str(entry.text);
            body.push('\n');
            if let Some(marker) = entry.marker {
                body.push_str(marker);
                body.push('\n');
            }
        }
    }
    at_old
        .saturating_sub(old)
        .saturating_sub(at_new.saturating_sub(new))
}

/// The patch of the `picked` lines of the commit's diff of the file at
/// `path`: from the commit without those lines to the commit as it is.
/// Taken back from the branch (`git apply -R`) it removes them; applied
/// again it brings them back.
///
/// So a `+` line that is not picked stays as context, and a `-` line that
/// is not picked is left out. A picked `-` line without a line break at
/// its end takes the `+` lines after it along, as nothing can follow such
/// a line. An added file stays a new file only when all its lines are
/// picked; a deleted file stays deleted, with the picked lines as what it
/// had. `None` when no changed line is picked.
pub fn lines_patch(path: &str, diff: &str, picked: &BTreeSet<usize>) -> Option<String> {
    let lines = split(diff);
    let changed = changed_lines(diff);
    let new_mode = mode(&lines, "new file mode ");
    let deleted_mode = mode(&lines, "deleted file mode ");
    let all = changed.iter().all(|at| picked.contains(at));
    let mut body = String::new();
    let mut delta: i64 = 0;
    for hunk in hunks(&lines) {
        let mut taken: BTreeSet<usize> = hunk
            .body
            .clone()
            .filter(|at| picked.contains(at) && changed.contains(at))
            .collect();
        // A picked "-" line that ends the old file without a line break
        // takes the "+" lines after it along.
        let open_end = hunk.body.clone().find(|&at| {
            taken.contains(&at)
                && lines.get(at).is_some_and(|l| l.starts_with('-'))
                && is_marker(&lines, at.saturating_add(1))
        });
        if let Some(from) = open_end {
            taken.extend(
                hunk.body
                    .clone()
                    .filter(|&at| at > from && lines.get(at).is_some_and(|l| l.starts_with('+'))),
            );
        }
        if taken.is_empty() {
            continue;
        }
        // The lines of the hunk as the patch has them.
        let mut entries: Vec<Entry> = Vec::new();
        let mut kept = false;
        for at in hunk.body.clone() {
            let line = lines.get(at).copied().unwrap_or_default();
            let text = line.get(1..).unwrap_or_default();
            let sign = match line.chars().next() {
                Some('\\') => {
                    if kept && let Some(last) = entries.last_mut() {
                        last.marker = Some(line);
                    }
                    continue;
                }
                Some('-') if taken.contains(&at) => '-',
                Some('-') => {
                    kept = false;
                    continue;
                }
                Some('+') if taken.contains(&at) => '+',
                // Context, and a "+" line that is not picked.
                _ => ' ',
            };
            kept = true;
            entries.push(Entry {
                sign,
                text,
                marker: None,
            });
        }
        let first_new = if hunk.new_count == 0 {
            hunk.new_start.saturating_add(1)
        } else {
            hunk.new_start
        };
        let first_new = i64::try_from(first_new).unwrap_or(i64::MAX);
        delta = delta.saturating_add(write_hunks(
            &entries,
            first_new.saturating_add(delta),
            first_new,
            &mut body,
        ));
    }
    if body.is_empty() {
        return None;
    }
    let (a, b) = (name("a/", path), name("b/", path));
    let mut patch = format!("diff --git {a} {b}\n");
    match (new_mode, deleted_mode) {
        (Some(mode), _) if all => {
            patch.push_str(&format!("new file mode {mode}\n--- /dev/null\n+++ {b}\n"));
        }
        (_, Some(mode)) => {
            patch.push_str(&format!(
                "deleted file mode {mode}\n--- {a}\n+++ /dev/null\n"
            ));
        }
        _ => patch.push_str(&format!("--- {a}\n+++ {b}\n")),
    }
    patch.push_str(&body);
    Some(patch)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines, each ended by a line break.
    fn text(lines: &[&str]) -> String {
        lines.iter().map(|l| format!("{l}\n")).collect()
    }

    fn picked(at: &[usize]) -> BTreeSet<usize> {
        at.iter().copied().collect()
    }

    fn modified() -> String {
        text(&[
            "diff --git a/f.txt b/f.txt",
            "index 1111111..2222222 100644",
            "--- a/f.txt",
            "+++ b/f.txt",
            "@@ -1,4 +1,5 @@",
            " one",
            "-two",
            "+TWO",
            "+two and a half",
            " three",
            " four",
        ])
    }

    #[test]
    fn only_the_plus_and_minus_lines_of_hunks_are_picked() {
        // The "---" and "+++" lines name the file.
        assert_eq!(changed_lines(&modified()), [6, 7, 8]);
        assert!(changed_lines("Binary files a/x and b/x differ\n").is_empty());
        assert!(changed_lines("").is_empty());
    }

    #[test]
    fn nothing_picked_is_no_patch() {
        assert_eq!(lines_patch("f.txt", &modified(), &picked(&[])), None);
        // A context line is no change.
        assert_eq!(lines_patch("f.txt", &modified(), &picked(&[5])), None);
    }

    #[test]
    fn an_added_line_alone_leaves_the_others_as_context() {
        // The other added line is in both versions; the removed one in
        // neither.
        assert_eq!(
            lines_patch("f.txt", &modified(), &picked(&[8])).unwrap(),
            text(&[
                "diff --git a/f.txt b/f.txt",
                "--- a/f.txt",
                "+++ b/f.txt",
                "@@ -1,4 +1,5 @@",
                " one",
                " TWO",
                "+two and a half",
                " three",
                " four",
            ])
        );
    }

    #[test]
    fn a_removed_line_alone_comes_back() {
        assert_eq!(
            lines_patch("f.txt", &modified(), &picked(&[6])).unwrap(),
            text(&[
                "diff --git a/f.txt b/f.txt",
                "--- a/f.txt",
                "+++ b/f.txt",
                "@@ -1,5 +1,4 @@",
                " one",
                "-two",
                " TWO",
                " two and a half",
                " three",
            ])
        );
    }

    #[test]
    fn removed_and_added_lines_together() {
        assert_eq!(
            lines_patch("f.txt", &modified(), &picked(&[6, 7])).unwrap(),
            text(&[
                "diff --git a/f.txt b/f.txt",
                "--- a/f.txt",
                "+++ b/f.txt",
                "@@ -1,5 +1,5 @@",
                " one",
                "-two",
                "+TWO",
                " two and a half",
                " three",
                " four",
            ])
        );
    }

    fn two_hunks() -> String {
        text(&[
            "diff --git a/f.txt b/f.txt",
            "--- a/f.txt",
            "+++ b/f.txt",
            "@@ -1,3 +1,4 @@",
            " 1",
            "+1b",
            " 2",
            " 3",
            "@@ -10,3 +11,2 @@",
            " 10",
            "-11",
            " 12",
        ])
    }

    #[test]
    fn a_later_hunk_starts_where_the_earlier_ones_left_the_old_side() {
        // Both: the first hunk takes a line from the old side, the second
        // gives one back.
        assert_eq!(
            lines_patch("f.txt", &two_hunks(), &picked(&[5, 10])).unwrap(),
            text(&[
                "diff --git a/f.txt b/f.txt",
                "--- a/f.txt",
                "+++ b/f.txt",
                "@@ -1,3 +1,4 @@",
                " 1",
                "+1b",
                " 2",
                " 3",
                "@@ -10,3 +11,2 @@",
                " 10",
                "-11",
                " 12",
            ])
        );
        // Only the second: the first stays as it is and is left out.
        assert_eq!(
            lines_patch("f.txt", &two_hunks(), &picked(&[10])).unwrap(),
            text(&[
                "diff --git a/f.txt b/f.txt",
                "--- a/f.txt",
                "+++ b/f.txt",
                "@@ -11,3 +11,2 @@",
                " 10",
                "-11",
                " 12",
            ])
        );
        // Only the first.
        assert_eq!(
            lines_patch("f.txt", &two_hunks(), &picked(&[5])).unwrap(),
            text(&[
                "diff --git a/f.txt b/f.txt",
                "--- a/f.txt",
                "+++ b/f.txt",
                "@@ -1,3 +1,4 @@",
                " 1",
                "+1b",
                " 2",
                " 3",
            ])
        );
    }

    fn added() -> String {
        text(&[
            "diff --git a/n.txt b/n.txt",
            "new file mode 100755",
            "index 0000000..3333333",
            "--- /dev/null",
            "+++ b/n.txt",
            "@@ -0,0 +1,3 @@",
            "+a",
            "+b",
            "+c",
        ])
    }

    #[test]
    fn an_added_file_stays_new_only_when_all_its_lines_go() {
        assert_eq!(
            lines_patch("n.txt", &added(), &picked(&[6, 7, 8])).unwrap(),
            text(&[
                "diff --git a/n.txt b/n.txt",
                "new file mode 100755",
                "--- /dev/null",
                "+++ b/n.txt",
                "@@ -0,0 +1,3 @@",
                "+a",
                "+b",
                "+c",
            ])
        );
        assert_eq!(
            lines_patch("n.txt", &added(), &picked(&[7])).unwrap(),
            text(&[
                "diff --git a/n.txt b/n.txt",
                "--- a/n.txt",
                "+++ b/n.txt",
                "@@ -1,2 +1,3 @@",
                " a",
                "+b",
                " c",
            ])
        );
    }

    fn deleted() -> String {
        text(&[
            "diff --git a/d.txt b/d.txt",
            "deleted file mode 100644",
            "index 4444444..0000000",
            "--- a/d.txt",
            "+++ /dev/null",
            "@@ -1,3 +0,0 @@",
            "-a",
            "-b",
            "-c",
        ])
    }

    #[test]
    fn context_is_kept_to_three_lines_around_the_picked_ones() {
        // An added file is one hunk of all its lines; later changes far
        // from the picked lines must not keep the patch from applying.
        let mut lines = vec![
            "diff --git a/t.txt b/t.txt",
            "new file mode 100644",
            "--- /dev/null",
            "+++ b/t.txt",
            "@@ -0,0 +1,10 @@",
        ];
        let numbers: Vec<String> = (1..=10).map(|n| format!("+{n}")).collect();
        lines.extend(numbers.iter().map(String::as_str));
        let added = text(&lines);
        assert_eq!(
            lines_patch("t.txt", &added, &picked(&[12])).unwrap(),
            text(&[
                "diff --git a/t.txt b/t.txt",
                "--- a/t.txt",
                "+++ b/t.txt",
                "@@ -5,5 +5,6 @@",
                " 5",
                " 6",
                " 7",
                "+8",
                " 9",
                " 10",
            ])
        );
        // Far apart, the picked lines make a hunk each.
        assert_eq!(
            lines_patch("t.txt", &added, &picked(&[5, 14])).unwrap(),
            text(&[
                "diff --git a/t.txt b/t.txt",
                "--- a/t.txt",
                "+++ b/t.txt",
                "@@ -1,3 +1,4 @@",
                "+1",
                " 2",
                " 3",
                " 4",
                "@@ -6,3 +7,4 @@",
                " 7",
                " 8",
                " 9",
                "+10",
            ])
        );
    }

    #[test]
    fn a_deleted_file_stays_deleted_with_the_picked_lines() {
        assert_eq!(
            lines_patch("d.txt", &deleted(), &picked(&[6, 8])).unwrap(),
            text(&[
                "diff --git a/d.txt b/d.txt",
                "deleted file mode 100644",
                "--- a/d.txt",
                "+++ /dev/null",
                "@@ -1,2 +0,0 @@",
                "-a",
                "-c",
            ])
        );
    }

    #[test]
    fn the_marker_without_line_break_goes_with_its_line() {
        // The old file ended without a line break; the commit gave it one
        // and added a line, again without.
        let diff = text(&[
            "diff --git a/f.txt b/f.txt",
            "--- a/f.txt",
            "+++ b/f.txt",
            "@@ -1,2 +1,3 @@",
            " one",
            "-last",
            "\\ No newline at end of file",
            "+last",
            "+more",
            "\\ No newline at end of file",
        ]);
        // The new last line alone: the other added line is context.
        assert_eq!(
            lines_patch("f.txt", &diff, &picked(&[8])).unwrap(),
            text(&[
                "diff --git a/f.txt b/f.txt",
                "--- a/f.txt",
                "+++ b/f.txt",
                "@@ -1,2 +1,3 @@",
                " one",
                " last",
                "+more",
                "\\ No newline at end of file",
            ])
        );
        // The old last line takes the added ones along: nothing can come
        // after it.
        assert_eq!(
            lines_patch("f.txt", &diff, &picked(&[5])).unwrap(),
            text(&[
                "diff --git a/f.txt b/f.txt",
                "--- a/f.txt",
                "+++ b/f.txt",
                "@@ -1,2 +1,3 @@",
                " one",
                "-last",
                "\\ No newline at end of file",
                "+last",
                "+more",
                "\\ No newline at end of file",
            ])
        );
    }

    #[test]
    fn carriage_returns_and_empty_context_lines_stay() {
        let diff = text(&[
            "diff --git a/w.txt b/w.txt",
            "--- a/w.txt",
            "+++ b/w.txt",
            "@@ -1,3 +1,3 @@",
            " a\r",
            "",
            "-b\r",
            "+B\r",
        ]);
        assert_eq!(changed_lines(&diff), [6, 7]);
        assert_eq!(
            lines_patch("w.txt", &diff, &picked(&[7])).unwrap(),
            text(&[
                "diff --git a/w.txt b/w.txt",
                "--- a/w.txt",
                "+++ b/w.txt",
                "@@ -1,2 +1,3 @@",
                " a\r",
                " ",
                "+B\r",
            ])
        );
    }

    #[test]
    fn odd_file_names_are_quoted() {
        let diff = text(&[
            "diff --git \"a/q\\\"x\" \"b/q\\\"x\"",
            "--- \"a/q\\\"x\"",
            "+++ \"b/q\\\"x\"",
            "@@ -1 +1 @@",
            "-a",
            "+b",
        ]);
        let patch = lines_patch("q\"x", &diff, &picked(&[4, 5])).unwrap();
        assert!(
            patch.starts_with("diff --git \"a/q\\\"x\" \"b/q\\\"x\"\n--- \"a/q\\\"x\"\n"),
            "{patch}"
        );
        assert!(patch.ends_with("@@ -1,1 +1,1 @@\n-a\n+b\n"), "{patch}");
        assert_eq!(name("a/", "with space"), "a/with space");
        assert_eq!(name("a/", "tab\there"), "\"a/tab\\there\"");
    }
}
