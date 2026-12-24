//! A file change as its request card shows it: the lines that differ, or a new
//! file's text, within what the card holds. What a person could not see in the
//! text, such as line endings, is said in words beside it.

use crate::workbench::search::prefix;

/// The card shows 20,000 characters. This leaves room for the file's name.
const SHOWN: usize = 19_000;
/// Lines of context around a change, as Git shows them.
const CONTEXT: usize = 3;
/// Beyond this many line pairs the changed part is shown as replaced whole.
const COMPARED: usize = 4_000_000;
/// The length of "… 1,000,000 more removed lines", with room to spare.
const HIDDEN_NOTE: usize = 48;
const BYTE_ORDER_MARK: char = '\u{feff}';

pub(super) struct ChangeText {
    /// None when the file's new contents are not text.
    pub text: Option<String>,
    pub notes: Vec<&'static str>,
}

/// `before` is none for a new file, and `after` for contents that are not text.
pub(super) fn describe(before: Option<&str>, after: Option<&str>) -> ChangeText {
    let (Some(before), Some(after)) = (before, after) else {
        return ChangeText {
            text: after.map(shortened),
            notes: Vec::new(),
        };
    };
    let mut notes = Vec::new();
    let unmarked = |text| str::strip_prefix(text, BYTE_ORDER_MARK).unwrap_or(text);
    match (
        before.starts_with(BYTE_ORDER_MARK),
        after.starts_with(BYTE_ORDER_MARK),
    ) {
        (true, false) => {
            notes.push("Removes the invisible byte-order mark at the start of the file.");
        }
        (false, true) => {
            notes.push("Adds an invisible byte-order mark at the start of the file.");
        }
        _ => {}
    }
    let (old, new) = (lines(unmarked(before)), lines(unmarked(after)));
    let compared = compare(&old, &new);
    notes.extend(endings(&old, &new, &compared));
    ChangeText {
        text: Some(render(&compared.lines)),
        notes,
    }
}

fn shortened(text: &str) -> String {
    if text.len() <= SHOWN {
        return text.to_owned();
    }
    let shown = prefix(text, SHOWN);
    let more = text[shown.len()..].lines().count();
    format!("{shown}\n… {more} more {}\n", plural(more, "line"))
}

fn plural(count: usize, word: &str) -> String {
    format!("{word}{}", if count == 1 { "" } else { "s" })
}

/// One line without its ending. Two lines are the same when a person would
/// read them as the same, so a Windows and a Unix ending count as equal.
#[derive(Clone, Copy)]
struct Line<'a> {
    text: &'a str,
    ended: bool,
    windows: bool,
}

impl PartialEq for Line<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.ended == other.ended
    }
}

fn lines(text: &str) -> Vec<Line<'_>> {
    text.split_inclusive('\n')
        .map(|raw| {
            let ended = raw.strip_suffix('\n');
            let windows = ended.and_then(|line| line.strip_suffix('\r'));
            Line {
                text: windows.or(ended).unwrap_or(raw),
                ended: ended.is_some(),
                windows: windows.is_some(),
            }
        })
        .collect()
}

struct Compared<'a> {
    /// Every line of both versions in order: kept, removed (`-`) or added (`+`).
    lines: Vec<(char, Line<'a>)>,
    /// A kept line has another ending now.
    endings_changed: bool,
}

impl<'a> Compared<'a> {
    fn keep(&mut self, old: &Line<'a>, new: &Line<'a>) {
        self.endings_changed |= old.windows != new.windows;
        self.lines.push((' ', *new));
    }
}

/// Keeps the most lines the two versions share.
fn compare<'a>(old: &[Line<'a>], new: &[Line<'a>]) -> Compared<'a> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut result = Compared {
        lines: Vec::with_capacity(old.len().max(new.len())),
        endings_changed: false,
    };
    for (a, b) in old[..start].iter().zip(new) {
        result.keep(a, b);
    }
    let (from, onto) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    let (mut i, mut j) = (0, 0);
    if from.len().saturating_mul(onto.len()) <= COMPARED {
        let width = onto.len() + 1;
        // How many lines the rest of each version share.
        let mut shared = vec![0u32; (from.len() + 1) * width];
        for i in (0..from.len()).rev() {
            for j in (0..onto.len()).rev() {
                shared[i * width + j] = if from[i] == onto[j] {
                    shared[(i + 1) * width + j + 1] + 1
                } else {
                    shared[(i + 1) * width + j].max(shared[i * width + j + 1])
                };
            }
        }
        while i < from.len() && j < onto.len() {
            if from[i] == onto[j] {
                result.keep(&from[i], &onto[j]);
                (i, j) = (i + 1, j + 1);
            } else if shared[(i + 1) * width + j] >= shared[i * width + j + 1] {
                result.lines.push(('-', from[i]));
                i += 1;
            } else {
                result.lines.push(('+', onto[j]));
                j += 1;
            }
        }
    }
    result
        .lines
        .extend(from[i..].iter().map(|line| ('-', *line)));
    result
        .lines
        .extend(onto[j..].iter().map(|line| ('+', *line)));
    for (a, b) in old[old.len() - end..].iter().zip(&new[new.len() - end..]) {
        result.keep(a, b);
    }
    result
}

/// What happens to the line endings, which no line of the diff can show.
fn endings(old: &[Line], new: &[Line], compared: &Compared) -> Option<&'static str> {
    let kinds = |lines: &[Line]| {
        let has = |windows| lines.iter().any(|l| l.ended && l.windows == windows);
        (has(true), has(false))
    };
    let (before, after) = (kinds(old), kinds(new));
    if before == (false, false) || (before == after && !compared.endings_changed) {
        return None;
    }
    match after {
        (false, false) => None,
        _ if before == after => Some("Changes some line endings."),
        (true, false) => Some("Changes every line ending to Windows style (CRLF)."),
        (false, true) => Some("Changes every line ending to Unix style (LF)."),
        (true, true) => Some("Mixes Windows (CRLF) and Unix (LF) line endings."),
    }
}

/// A unified diff without a file header. One too long for the card keeps most
/// of its room for what would be written: long removals are cut and counted
/// first, and then whatever comes last.
fn render(lines: &[(char, Line)]) -> String {
    let hunks = hunks(lines);
    let cost = |line: &Line| line.text.len() + 2;
    let (mut removed, mut others) = (0, 0);
    for (kind, line) in hunks.iter().flat_map(|hunk| &lines[hunk.lines.clone()]) {
        *if *kind == '-' {
            &mut removed
        } else {
            &mut others
        } += cost(line);
    }
    others += hunks.iter().map(|hunk| hunk.header.len()).sum::<usize>();
    // Room for each kind of line. A change that fits needs no limit.
    let (removals, others) = if removed + others <= SHOWN {
        (SHOWN, SHOWN)
    } else {
        // Each place may also say how many removed lines it leaves out.
        let needed = others + hunks.len() * HIDDEN_NOTE;
        let removals = SHOWN.saturating_sub(needed).max(SHOWN / 4);
        (removals, SHOWN - removals)
    };
    let mut text = Text {
        out: String::new(),
        removals,
        others,
        hidden: 0,
    };
    let mut left = hunks
        .iter()
        .flat_map(|hunk| &lines[hunk.lines.clone()])
        .filter(|(kind, _)| *kind != ' ')
        .count();
    for hunk in &hunks {
        text.count_hidden();
        if hunk.header.len() > text.others {
            break;
        }
        text.others -= hunk.header.len();
        text.out.push_str(&hunk.header);
        for (kind, line) in &lines[hunk.lines.clone()] {
            if !text.push(*kind, line) {
                text.count_hidden();
                return text.finish(left);
            }
            left -= usize::from(*kind != ' ');
        }
    }
    text.count_hidden();
    text.finish(left)
}

struct Text {
    out: String,
    /// The room left for removed lines, and for everything else.
    removals: usize,
    others: usize,
    /// Removed lines passed over since the last line shown.
    hidden: usize,
}

impl Text {
    /// False once a line that would be written, or its context, does not fit.
    fn push(&mut self, kind: char, line: &Line) -> bool {
        let removal = kind == '-';
        if removal && self.hidden > 0 {
            self.hidden += 1;
            return true;
        }
        if !removal {
            self.count_hidden();
        }
        let room = if removal {
            &mut self.removals
        } else {
            &mut self.others
        };
        let cost = line.text.len() + 2;
        let fits = cost <= *room;
        if !fits && *room < 200 {
            *room = 0;
            self.hidden += usize::from(removal);
            return removal;
        }
        let shown = if fits {
            line.text
        } else {
            prefix(line.text, *room - 8)
        };
        *room = room.saturating_sub(cost);
        self.out.push(kind);
        self.out.push_str(shown);
        self.out.push_str(if fits { "\n" } else { " …\n" });
        if fits && !line.ended {
            self.out.push_str("\\ No newline at end of file\n");
        }
        true
    }

    fn count_hidden(&mut self) {
        let hidden = std::mem::take(&mut self.hidden);
        if hidden > 0 {
            let note = format!("… {hidden} more removed {}\n", plural(hidden, "line"));
            self.others = self.others.saturating_sub(note.len());
            self.out.push_str(&note);
        }
    }

    fn finish(mut self, left: usize) -> String {
        if left > 0 {
            let lines = plural(left, "line");
            self.out
                .push_str(&format!("… {left} more changed {lines}\n"));
        }
        self.out
    }
}

struct Hunk {
    header: String,
    lines: std::ops::Range<usize>,
}

fn hunks(lines: &[(char, Line)]) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    // The first line not yet passed, and its number in each version.
    let (mut next, mut old_line, mut new_line) = (0, 1, 1);
    while let Some(first) = (next..lines.len()).find(|at| lines[*at].0 != ' ') {
        let mut last = first;
        while let Some(more) = (last + 1..lines.len())
            .take(2 * CONTEXT + 1)
            .find(|at| lines[*at].0 != ' ')
        {
            last = more;
        }
        let from = first.saturating_sub(CONTEXT).max(next);
        let to = (last + 1 + CONTEXT).min(lines.len());
        old_line += from - next;
        new_line += from - next;
        let count = |skipped| lines[from..to].iter().filter(|l| l.0 != skipped).count();
        let (olds, news) = (count('+'), count('-'));
        hunks.push(Hunk {
            header: format!(
                "@@ -{},{olds} +{},{news} @@\n",
                old_line - usize::from(olds == 0),
                new_line - usize::from(news == 0),
            ),
            lines: from..to,
        });
        old_line += olds;
        new_line += news;
        next = to;
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(before: &str, after: &str) -> (String, Vec<&'static str>) {
        let shown = describe(Some(before), Some(after));
        (shown.text.unwrap(), shown.notes)
    }

    #[test]
    fn each_changed_place_has_its_line_numbers() {
        let before: String = (1..=20).map(|n| format!("line {n}\n")).collect();
        let after = before
            .replace("line 2\n", "second\n")
            .replace("line 18\n", "")
            .replace("line 20\n", "line 20");
        assert_eq!(
            diff(&before, &after).0,
            "@@ -1,5 +1,5 @@\n line 1\n-line 2\n+second\n line 3\n line 4\n line 5\n\
             @@ -15,6 +15,5 @@\n line 15\n line 16\n line 17\n-line 18\n line 19\n-line 20\n+line 20\n\\ No newline at end of file\n"
        );
        assert_eq!(diff("", "new\n").0, "@@ -0,0 +1,1 @@\n+new\n");
        assert_eq!(diff("old\n", "").0, "@@ -1,1 +0,0 @@\n-old\n");
        assert_eq!(diff("same\n", "same\n"), (String::new(), vec![]));
    }

    #[test]
    fn replaced_line_endings_are_said_and_do_not_hide_the_edit() {
        let unix: String = (0..600)
            .map(|n| format!("Line {n} of an ordinary paper written on Windows.\n"))
            .collect();
        let windows = unix.replace('\n', "\r\n");
        let edited = unix.replace("Line 7 of", "Line seven of");
        let (text, notes) = diff(&windows, &edited);
        assert_eq!(notes, ["Changes every line ending to Unix style (LF)."]);
        assert_eq!(text.lines().filter(|l| l.starts_with('-')).count(), 1);
        assert!(text.contains("+Line seven of an ordinary paper"), "{text}");
        assert!(!text.contains('\r'));
        // Only the endings change, so there is no line to show.
        let (text, notes) = diff(&unix, &windows);
        assert_eq!((text.as_str(), notes.len()), ("", 1));
        assert!(notes[0].contains("Windows style (CRLF)"));
        let mixed = windows.replacen("\r\n", "\n", 1);
        assert_eq!(
            diff(&windows, &mixed).1,
            ["Mixes Windows (CRLF) and Unix (LF) line endings."]
        );
        assert_eq!(
            diff("a\r\nb\nc\r\n", "a\nb\nc\r\n").1,
            ["Changes some line endings."]
        );
        assert_eq!(diff(&windows, &windows.replace("Line 7", "L 7")).1.len(), 0);
    }

    #[test]
    fn a_byte_order_mark_is_said_in_words() {
        assert_eq!(
            diff("\u{feff}One\nTwo\n", "One\nTwo\n"),
            (
                String::new(),
                vec!["Removes the invisible byte-order mark at the start of the file."]
            )
        );
        let (text, notes) = diff("One\n", "\u{feff}Uno\n");
        assert_eq!(text, "@@ -1,1 +1,1 @@\n-One\n+Uno\n");
        assert!(notes[0].starts_with("Adds an invisible"));
    }

    #[test]
    fn a_long_change_keeps_room_for_what_would_be_written() {
        let long = |word: &str, count: usize| -> String {
            (0..count)
                .map(|n| format!("{word} number {n}, a line of ordinary length\n"))
                .collect()
        };
        // Too large to compare line by line, and far too long to show.
        let (text, _) = diff(&long("Old", 2100), &long("New", 2100));
        assert!(text.len() < 20_000, "{}", text.len());
        assert!(text.starts_with("@@ -1,2100 +1,2100 @@\n-Old number 0,"));
        let count = |kind| text.lines().filter(|line| line.starts_with(kind)).count();
        assert!(count('+') > 2 * count('-'), "{} {}", count('+'), count('-'));
        assert!(count('-') > 50);
        let hidden = 2100 - count('-');
        assert!(text.contains(&format!("\n… {hidden} more removed lines\n+New number 0,")));
        let left = 2100 - count('+');
        assert!(
            text.ends_with(&format!("\n… {left} more changed lines\n")),
            "{text}"
        );
        // A small addition leaves the rest of the room to the removals.
        let (text, _) = diff(&long("Old", 2100), "Short\n");
        assert!(
            text.len() > 15_000 && text.contains("\n+Short\n"),
            "{}",
            text.len()
        );
        // One very long line is cut, not left out.
        let (text, _) = diff("a\n", &"b".repeat(100_000));
        assert!(
            text.len() < 20_000 && text.contains("bbb …\n"),
            "{}",
            text.len()
        );
        // A new file too long to show says how much is left.
        let new = describe(None, Some(&long("New", 2100))).text.unwrap();
        assert!(new.len() < 20_000 && new.ends_with("more lines\n"));
        assert!(describe(None, None).text.is_none());
    }
}
