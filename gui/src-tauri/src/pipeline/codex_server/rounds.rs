//! What each model round trip of a turn did, for the attempt receipt.
//!
//! Every round trip resends the whole conversation, so a receipt that only
//! has totals can't say whether a call was expensive because it read a lot or
//! because it went back often. The App Server reports a round's tool calls
//! before that round's usage, so everything seen since the last usage report
//! belongs to the round being closed. A round with no reads or searches is a
//! script that used no host tool.
//!
//! Only file names, ranges and sizes are kept, never what was read or searched.

use crate::pipeline::logging::CallUsage;
use serde::Serialize;
use serde_json::{json, Value};

const MAX_ROUNDS: usize = 1_000;
const MAX_READS_PER_ROUND: usize = 64;
const MAX_TARGETS_PER_READ: usize = 16;
const MAX_TARGET_CHARS: usize = 160;

#[derive(Default, Serialize)]
struct Round {
    /// Absent when the turn ended before this round's usage was reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    input: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cached: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reads: Vec<Read>,
    #[serde(skip_serializing_if = "is_zero")]
    searches: u32,
    /// Progress messages the model wrote between tool calls.
    #[serde(skip_serializing_if = "is_zero")]
    messages: u32,
}

#[derive(Serialize)]
struct Read {
    tool: String,
    targets: Vec<String>,
    text_bytes: usize,
    images: usize,
    #[serde(skip_serializing_if = "is_false")]
    failed: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference.
fn is_zero(value: &u32) -> bool {
    *value == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference.
fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Default)]
pub(super) struct Rounds {
    closed: Vec<Round>,
    open: Round,
}

impl Rounds {
    /// A host tool call and the result Pipeline returned for it.
    pub fn read(&mut self, tool: &str, arguments: &Value, result: &Value) {
        if self.open.reads.len() >= MAX_READS_PER_ROUND {
            return;
        }
        let items = result["contentItems"].as_array();
        let items = || items.into_iter().flatten();
        self.open.reads.push(Read {
            tool: tool.chars().take(MAX_TARGET_CHARS).collect(),
            targets: targets(arguments),
            text_bytes: items()
                .filter_map(|item| item["text"].as_str())
                .map(str::len)
                .sum(),
            images: items().filter(|item| item["type"] == "inputImage").count(),
            failed: result["success"] != true,
        });
    }

    /// A finished item of the turn. Host tool calls are recorded by
    /// [`Rounds::read`], which also knows their size.
    pub fn item(&mut self, kind: &str, item: &Value) {
        match kind {
            "webSearch" => self.open.searches = self.open.searches.saturating_add(1),
            "agentMessage" if item["phase"] != "final_answer" => {
                self.open.messages = self.open.messages.saturating_add(1);
            }
            _ => {}
        }
    }

    /// The round's own usage arrived, which ends it.
    pub fn close(&mut self, usage: CallUsage) {
        let mut round = std::mem::take(&mut self.open);
        if self.closed.len() >= MAX_ROUNDS {
            return;
        }
        round.input = Some(usage.input_tokens);
        round.cached = Some(usage.cached_input_tokens);
        round.output = Some(usage.output_tokens);
        self.closed.push(round);
    }

    /// The rounds so far, or `None` before anything happened.
    pub fn record(&self) -> Option<Value> {
        let unfinished =
            !self.open.reads.is_empty() || self.open.searches > 0 || self.open.messages > 0;
        let rounds: Vec<_> = self
            .closed
            .iter()
            .chain(unfinished.then_some(&self.open))
            .collect();
        (!rounds.is_empty()).then(|| json!(rounds))
    }
}

/// The files a tool call named, each with the part it asked for.
fn targets(arguments: &Value) -> Vec<String> {
    let mut named: Vec<String> = Vec::new();
    if let Some(requests) = arguments["requests"].as_array() {
        named.extend(
            requests
                .iter()
                .take(MAX_TARGETS_PER_READ)
                .filter_map(target),
        );
    }
    if let Some(paths) = arguments["file_paths"].as_array() {
        named.extend(
            paths
                .iter()
                .take(MAX_TARGETS_PER_READ)
                .filter_map(Value::as_str)
                .map(file_name),
        );
    }
    named.extend(target(arguments));
    named.truncate(MAX_TARGETS_PER_READ);
    named
}

fn target(request: &Value) -> Option<String> {
    let name = file_name(request["file_path"].as_str()?);
    let number = |key: &str| request[key].as_u64();
    Some(match (number("page"), number("offset")) {
        (Some(page), _) => format!("{name} page {page}"),
        (None, Some(offset)) => format!("{name} from byte {offset}"),
        (None, None) => match (number("start_line"), number("end_line")) {
            (None, None) => name,
            (start, Some(end)) => format!("{name} lines {}-{end}", start.unwrap_or(1)),
            (Some(start), None) => format!("{name} from line {start}"),
        },
    })
}

/// The last part of a path. The folders above it are temporary or private.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .take(MAX_TARGET_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: u64, cached: u64, output: u64) -> CallUsage {
        CallUsage {
            input_tokens: input,
            cached_input_tokens: cached,
            output_tokens: output,
            ..Default::default()
        }
    }

    #[test]
    fn each_round_lists_what_happened_before_its_usage_arrived() {
        let mut rounds = Rounds::default();
        assert!(rounds.record().is_none());
        rounds.read(
            "ReadTextBatch",
            &json!({"requests":[
                {"file_path":"/private/tmp/view/document.md","start_line":120,"end_line":240},
                {"file_path":"/private/tmp/view/document.md","end_line":9},
                {"file_path":"C:\\view\\notes.md","offset":4096},
            ]}),
            &json!({"success":true,"contentItems":[{"type":"inputText","text":"SECRET passage"}]}),
        );
        rounds.close(usage(70_000, 0, 900));
        rounds.close(usage(71_000, 70_000, 200));
        rounds.item("webSearch", &json!({"query":"SECRET query"}));
        rounds.item(
            "agentMessage",
            &json!({"phase":"commentary","text":"Working"}),
        );
        rounds.item(
            "agentMessage",
            &json!({"phase":"final_answer","text":"Done"}),
        );
        rounds.read(
            "ReadDocumentAssetsBatch",
            &json!({"file_paths":["/run/artifacts/page-0041.jpg","/run/artifacts/page-0042.jpg"]}),
            &json!({"success":true,"contentItems":[
                {"type":"inputText","text":"two"},
                {"type":"inputImage","imageUrl":"data:image/jpeg;base64,AA=="},
                {"type":"inputImage","imageUrl":"data:image/jpeg;base64,AA=="},
            ]}),
        );

        let record = rounds.record().unwrap();
        assert_eq!(
            record,
            json!([
                {"input":70_000,"cached":0,"output":900,"reads":[{
                    "tool":"ReadTextBatch",
                    "targets":["document.md lines 120-240","document.md lines 1-9","notes.md from byte 4096"],
                    "text_bytes":14,"images":0
                }]},
                {"input":71_000,"cached":70_000,"output":200},
                // The turn ended before this round's usage arrived.
                {"reads":[{
                    "tool":"ReadDocumentAssetsBatch",
                    "targets":["page-0041.jpg","page-0042.jpg"],
                    "text_bytes":3,"images":2
                }],"searches":1,"messages":1},
            ])
        );
        assert!(!record.to_string().contains("SECRET"));
        assert!(!record.to_string().contains("/private"));
    }

    #[test]
    fn a_page_read_and_a_refusal_are_told_apart() {
        let mut rounds = Rounds::default();
        rounds.read(
            "ReadPdfPage",
            &json!({"file_path":"/run/source/paper.pdf","page":41}),
            &json!({"success":false,"contentItems":[{"type":"inputText","text":"No"}]}),
        );
        rounds.close(usage(1, 0, 1));
        assert_eq!(
            rounds.record().unwrap()[0]["reads"][0],
            json!({"tool":"ReadPdfPage","targets":["paper.pdf page 41"],"text_bytes":2,"images":0,"failed":true})
        );
    }

    #[test]
    fn a_runaway_turn_keeps_a_bounded_record() {
        let mut rounds = Rounds::default();
        for _ in 0..MAX_READS_PER_ROUND + 5 {
            rounds.read("Read", &json!({"file_path":"a"}), &json!({"success":true}));
        }
        for _ in 0..MAX_ROUNDS + 5 {
            rounds.close(usage(1, 0, 1));
        }
        let record = rounds.record().unwrap();
        assert_eq!(record.as_array().unwrap().len(), MAX_ROUNDS);
        assert_eq!(
            record[0]["reads"].as_array().unwrap().len(),
            MAX_READS_PER_ROUND
        );
    }
}
