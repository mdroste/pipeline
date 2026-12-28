//! Bound a round of tool results as each tool completes. Charge the larger
//! of its stored and provider-encoded forms. Reserve an explicit answer for
//! every remaining ID before running tools that can have side effects.
use super::{wire, Connection, Provider};
use crate::workbench::runtime::tool_calls::failed;
use serde_json::{json, Value};

const OMITTED:&str="This tool ran. Its result was too large to include. Do not repeat this call. Ask for a smaller part.";
pub(super) struct ResultBudget {
    provider: Provider,
    extra: usize,
    images: usize,
}

fn cost(provider: Provider, call: &wire::Call, result: &Value) -> usize {
    let body = wire::tool_results(provider, vec![(call, result.clone())]);
    let bytes: usize = body.iter().map(|m| wire::encoded(m) + 1).sum();
    bytes.max(wire::encoded(result))
}

impl ResultBudget {
    pub(super) fn new(
        connection: &Connection,
        instructions: &str,
        messages: &mut [Value],
        specs: &[Value],
        calls: &[wire::Call],
    ) -> Result<Self, String> {
        let provider = connection.provider;
        let empty = failed(OMITTED);
        let minimum: usize = calls.iter().map(|c| cost(provider, c, &empty)).sum();
        loop {
            let base = wire::encoded(&wire::body(connection, instructions, messages, specs));
            if let Some(extra) = wire::MAX_BODY.checked_sub(base + minimum + 1024) {
                return Ok(Self {
                    provider,
                    extra,
                    images: 0,
                });
            }
            if !wire::leave_out_oldest_image(provider, messages) {
                return Err("This conversation has no room for the tool responses. Start a new conversation or use less context.".into());
            }
        }
    }
    pub(super) fn fit(&mut self, call: &wire::Call, mut result: Value) -> Value {
        let omitted = failed(OMITTED);
        let allowance = self.extra + cost(self.provider, call, &omitted);
        let mut images = result["contentItems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["type"] == "inputImage")
            .count();
        let mut bytes = cost(self.provider, call, &result);
        if images > 0 && (bytes > allowance || self.images + images > wire::MAX_REQUEST_IMAGES) {
            let Some(items) = result["contentItems"].as_array_mut() else {
                return omitted;
            };
            items.retain(|p| p["type"] != "inputImage");
            items.push(json!({"type":"inputText","text":"Image omitted to fit this request. The tool ran. Do not repeat the same call."}));
            images = 0;
            bytes = cost(self.provider, call, &result);
        }
        if bytes > allowance {
            return omitted;
        }
        self.extra = allowance - bytes;
        self.images += images;
        result
    }
}
