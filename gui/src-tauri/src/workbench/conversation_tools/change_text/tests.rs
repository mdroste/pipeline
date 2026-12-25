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
