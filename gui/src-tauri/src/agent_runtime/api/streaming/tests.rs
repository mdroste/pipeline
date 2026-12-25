use super::*;

/// The assembled reply and emitted text, or the first error, when `bytes`
/// arrive in the given chunks.
fn assemble(
    provider: Provider,
    bytes: &[u8],
    chunks: impl IntoIterator<Item = usize>,
) -> Result<(Value, String), String> {
    let mut stream = Stream::new(provider);
    let mut text = String::new();
    let mut rest = bytes;
    for size in chunks {
        let (chunk, after) = rest.split_at(size.min(rest.len()));
        stream.push(chunk, &mut |delta| text.push_str(delta))?;
        rest = after;
    }
    stream.push(rest, &mut |delta| text.push_str(delta))?;
    Ok((stream.finish()?, text))
}

fn chat_stream(newline: &str) -> String {
    let deltas = ["Café ", "naïve — ", "日本語 ", "🎉"];
    let mut bytes = String::new();
    for (index, delta) in deltas.iter().enumerate() {
        let event = json!({"choices":[{"index":0,"delta":{"content":delta}}]});
        // Comments, other fields, and an event split over two data lines.
        bytes.push_str(&format!(
            ": keep-alive {index}{newline}event: delta{newline}"
        ));
        let event = event.to_string();
        let (head, tail) = event.split_at(event.find("\"delta\"").unwrap());
        bytes.push_str(&format!(
            "data: {head}{newline}data:{tail}{newline}{newline}"
        ));
    }
    let stop = json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]});
    bytes.push_str(&format!(
        "data: {stop}{newline}{newline}data: [DONE]{newline}{newline}"
    ));
    bytes
}

#[test]
fn chunks_split_inside_utf8_and_crlf_assemble_the_same_reply() {
    for newline in ["\n", "\r\n", "\r\r\n"] {
        let bytes = chat_stream(newline);
        let bytes = bytes.as_bytes();
        let whole = assemble(Provider::Local, bytes, []).unwrap();
        assert_eq!(whole.1, "Café naïve — 日本語 🎉");
        let mut inside_utf8 = 0;
        let mut inside_crlf = 0;
        for split in 0..=bytes.len() {
            if split > 0 && split < bytes.len() {
                inside_utf8 += usize::from(bytes[split] & 0xC0 == 0x80);
                inside_crlf += usize::from(bytes[split - 1] == b'\r');
            }
            assert_eq!(
                assemble(Provider::Local, bytes, [split]).as_ref(),
                Ok(&whole),
                "{newline:?} split at {split}"
            );
        }
        assert!(inside_utf8 > 10);
        assert_eq!(inside_crlf > 0, newline != "\n");
        for size in 1..=9 {
            let chunks = std::iter::repeat_n(size, bytes.len() / size);
            assert_eq!(
                assemble(Provider::Local, bytes, chunks).as_ref(),
                Ok(&whole),
                "{newline:?} in chunks of {size}"
            );
        }
    }
}

#[test]
fn invalid_utf8_fails_its_line_and_unfinished_bytes_fail_the_stream() {
    let mut stream = Stream::new(Provider::Local);
    assert_eq!(
        stream.push(b"data: \xff\n", &mut |_| {}).unwrap_err(),
        "Invalid UTF-8 in model stream"
    );
    // The error is the line's, wherever the chunk ends.
    let mut stream = Stream::new(Provider::Local);
    stream.push(b"data: \xc3", &mut |_| {}).unwrap();
    assert_eq!(
        stream.push(b"(\n", &mut |_| {}).unwrap_err(),
        "Invalid UTF-8 in model stream"
    );
    let mut stream = Stream::new(Provider::Local);
    stream.push(b"data: \xff", &mut |_| {}).unwrap();
    assert!(stream.finish().is_err());
    // Trailing whitespace without a line feed still ends a stream.
    let mut stream = Stream::new(Provider::Local);
    stream
        .push(b"data: [DONE]\r\n\r\n \t\r", &mut |_| {})
        .unwrap();
    assert!(stream.finish().is_ok());
}

#[test]
fn a_failed_line_leaves_the_lines_after_it_pending() {
    let mut stream = Stream::new(Provider::Local);
    assert_eq!(
        stream
            .push(b"data: {bad\n\ndata: [DONE]\n\npartial", &mut |_| {})
            .unwrap_err(),
        "Invalid JSON in model stream"
    );
    assert_eq!(stream.pending, b"data: [DONE]\n\npartial");
    stream.push(b"", &mut |_| {}).unwrap();
    assert!(stream.done);
    assert_eq!(stream.pending, b"partial");
    assert!(stream.finish().is_err());
}

#[test]
fn the_event_cap_counts_unread_lines_and_assembled_data() {
    let cap = "A model stream event exceeded 8 MB";
    // Checked before the chunk's lines are read, so one chunk holding a
    // whole event over the cap fails even though its lines are complete.
    let event = format!("data: {}\n\n", "a".repeat(wire::MAX_BODY));
    let mut stream = Stream::new(Provider::Local);
    assert_eq!(stream.push(event.as_bytes(), &mut |_| {}).unwrap_err(), cap);
    // Assembled data lines and the unfinished line count together, up to
    // exactly the cap.
    let line = format!("data: {}\n", "a".repeat(5 * 1024 * 1024));
    let data = line.len() - "data: ".len();
    let mut stream = Stream::new(Provider::Local);
    stream.push(line.as_bytes(), &mut |_| {}).unwrap();
    assert_eq!(stream.data.len(), data);
    let partial = "b".repeat(wire::MAX_BODY - data);
    stream.push(partial.as_bytes(), &mut |_| {}).unwrap();
    assert_eq!(stream.push(b"b", &mut |_| {}).unwrap_err(), cap);
}
