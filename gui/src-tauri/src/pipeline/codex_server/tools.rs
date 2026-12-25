//! The tools Pipeline offers in a review's Codex thread, with their limits.
use crate::pipeline::api_common::{self, ToolAccess, ToolBudget, ToolResult};
use serde_json::{json, Value};
use std::collections::HashSet;

pub(super) struct HostTools {
    enabled: HashSet<String>,
    budget: ToolBudget,
    web: super::web::Budget,
    access: ToolAccess,
    /// Offered so the thread's setup matches, but not to be used.
    declared_only: bool,
}

impl HostTools {
    pub fn new(tools: &[&str], roots: &[&str], write: Option<&str>) -> Result<Self, String> {
        let mut enabled = HashSet::new();
        for tool in tools {
            match *tool {
                "Read" => {
                    enabled.extend(
                        [
                            "Read",
                            "ReadTextBatch",
                            "ReadDocumentAsset",
                            "ReadDocumentAssetsBatch",
                            "ReadPdfPage",
                        ]
                        .map(str::to_string),
                    );
                }
                "ReadTextBatch" | "ReadDocumentAsset" | "ReadDocumentAssetsBatch" => {
                    enabled.insert(tool.to_string());
                }
                "Write" | "Edit" if write.is_some() => {
                    enabled.insert("Write".into());
                }
                "WebSearch" => enabled.extend(super::web::NAMES.map(str::to_string)),
                _ => {
                    return Err(format!(
                        "[codex-capability] Unsupported Workflow tool {tool}"
                    ))
                }
            }
        }
        Ok(Self {
            enabled,
            budget: ToolBudget::default(),
            web: Default::default(),
            access: ToolAccess::new(roots, write)
                .with_text_result_limit(super::threads::TEXT_RESULT_BYTES),
            declared_only: false,
        })
    }

    /// Declares the same tools and refuses to run any of them.
    pub fn declared_only(mut self) -> Self {
        self.declared_only = true;
        self
    }

    pub fn configure_reader(&mut self, overrides: &crate::pipeline::request::LlmOverrides<'_>) {
        if let Some(settings) = overrides.settings {
            self.access = self
                .access
                .clone()
                .with_reader(settings, overrides.output_schema);
            self.budget = ToolBudget::for_access(&self.access);
        }
    }

    pub fn max_calls(&self) -> usize {
        self.budget.max_calls()
    }

    pub fn declarations(&self) -> Vec<Value> {
        let mut definitions = vec![
            serde_json::to_value(api_common::ReadToolDef::default()).unwrap(),
            serde_json::to_value(api_common::ReadTextBatchToolDef::default()).unwrap(),
            serde_json::to_value(api_common::DocumentAssetToolDef::default()).unwrap(),
            serde_json::to_value(api_common::DocumentAssetsBatchToolDef::default()).unwrap(),
            serde_json::to_value(api_common::WriteToolDef::default()).unwrap(),
            json!({"name":"ReadPdfPage","description":"Read one numbered PDF page as an image. Go directly to the required page. The result says whether another page exists.","input_schema":{"type":"object","properties":{"file_path":{"type":"string"},"page":{"type":"integer","minimum":1},"large":{"type":"boolean","description":"Ask again for a page whose small print you could not read. Costs about three times as much."}},"required":["file_path","page"],"additionalProperties":false}}),
        ];
        // This runtime passes on less text than the direct APIs do.
        definitions[0]["description"] = json!(definitions[0]["description"]
            .as_str()
            .unwrap_or_default()
            .replace(
                "256 KiB",
                &format!("{} KiB", super::threads::TEXT_RESULT_BYTES / 1024)
            ));
        definitions.extend(super::web::definitions());
        definitions.retain(|d| {
            self.enabled
                .contains(d["name"].as_str().unwrap_or_default())
        });
        definitions.into_iter().map(|d| json!({"type":"function","name":d["name"],"description":d["description"],"inputSchema":d["input_schema"]})).collect()
    }

    pub async fn execute(
        &mut self,
        app: &crate::emit::EventBus,
        name: &str,
        arguments: &Value,
    ) -> Value {
        if self.declared_only {
            return error("No tool is needed to load the shared material");
        }
        if !self.enabled.contains(name) || !arguments.is_object() {
            return error("Tool is not enabled for this Workflow invocation");
        }
        if super::web::NAMES.contains(&name) {
            return match self.web.run(app, name, arguments).await {
                Ok(text) => convert(ToolResult::Text(text)),
                Err(message) => error(&message),
            };
        }
        convert(
            api_common::execute_native_tool(app, name, arguments, &mut self.budget, &self.access)
                .await,
        )
    }
}

pub(super) fn error(message: &str) -> Value {
    json!({"success":false,"contentItems":[{"type":"inputText","text":message}]})
}

fn convert(result: ToolResult) -> Value {
    let text = |text: String| json!({"type":"inputText","text":text});
    let image = |data: String, media_type: String| json!({"type":"inputImage","imageUrl":format!("data:{media_type};base64,{data}")});
    let content = match result {
        ToolResult::Error(message) => return error(&message),
        ToolResult::Text(value) => vec![text(value)],
        ToolResult::ImageBase64 { data, media_type } => vec![image(data, media_type)],
        ToolResult::ImageBatch { metadata, images } => {
            let mut items = vec![text(metadata)];
            items.extend(images.into_iter().map(|i| image(i.data, i.media_type)));
            items
        }
        ToolResult::PdfBase64(_) => return error("Use ReadPdfPage for PDF visual input"),
    };
    let value = json!({"success":true,"contentItems":content});
    if serde_json::to_vec(&value).map_or(true, |b| b.len() > 7 * 1024 * 1024) {
        error("Tool result exceeds the App Server frame budget; request a smaller text range or one image")
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_tool_surface_and_multimodal_results() {
        assert!(HostTools::new(&[], &[], None)
            .unwrap()
            .declarations()
            .is_empty());
        assert!(HostTools::new(&["Bash"], &[], None).is_err());
        assert!(HostTools::new(&["Write"], &[], None).is_err());
        let result = convert(ToolResult::ImageBase64 {
            data: "AA==".into(),
            media_type: "image/png".into(),
        });
        assert_eq!(result["contentItems"][0]["type"], "inputImage");
    }
    /// Codex cuts the middle out of a longer result, so a read has to stop
    /// first and say where it continues.
    #[tokio::test]
    async fn long_text_stops_where_codex_would_cut_it() {
        const LIMIT: usize = crate::pipeline::codex_server::threads::TEXT_RESULT_BYTES;
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("paper.txt");
        std::fs::write(&path, "word ".repeat(40_000)).unwrap();
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let mut tools = HostTools::new(&["Read"], &[root.path().to_str().unwrap()], None).unwrap();
        let described = tools.declarations()[0]["description"].to_string();
        assert!(described.contains("34 KiB") && !described.contains("256"));

        let whole = tools
            .execute(&app, "Read", &json!({"file_path":path}))
            .await;
        let text = whole["contentItems"][0]["text"].as_str().unwrap();
        assert!(text.contains(&format!("Read stopped after {LIMIT} of 200000 bytes")));

        let batch = json!({"requests":[
            {"file_path":path,"max_bytes":30_000},
            {"file_path":path,"offset":30_000,"max_bytes":30_000},
            {"file_path":path,"offset":60_000},
        ]});
        let result = tools.execute(&app, "ReadTextBatch", &batch).await;
        let printed = result["contentItems"][0]["text"].as_str().unwrap();
        assert!(printed.len() < 40_000, "what Codex passes on by default");
        let items: Value = serde_json::from_str(printed).unwrap();
        assert_eq!(items["items"][0]["next_offset"], 30_000);
        assert_eq!(items["items"][1]["next_offset"], LIMIT);
        assert!(items["items"][2]["error"]
            .as_str()
            .unwrap()
            .contains("another call"));
    }

    #[tokio::test]
    async fn read_limit_follows_the_frozen_settings_and_validation_contract() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("proof.txt");
        std::fs::write(&path, "proof").unwrap();
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let schema = crate::findings::paper::schema(true);
        let defaults = crate::settings::Settings::default();
        let custom = crate::settings::Settings {
            review_max_reads: 2,
            review_validation_max_reads: 3,
            ..Default::default()
        };
        for (settings, output_schema, limit) in [
            (&defaults, None, 128),
            (&defaults, Some(&schema), 256),
            (&custom, None, 2),
            (&custom, Some(&schema), 3),
        ] {
            let mut tools =
                HostTools::new(&["Read"], &[root.path().to_str().unwrap()], None).unwrap();
            tools.configure_reader(&crate::pipeline::request::LlmOverrides {
                settings: Some(settings),
                output_schema,
                ..Default::default()
            });
            let args = json!({"file_path":path});
            for _ in 0..limit {
                assert_eq!(tools.execute(&app, "Read", &args).await["success"], true);
            }
            let refusal = tools.execute(&app, "Read", &args).await;
            assert_eq!(refusal["success"], false);
            assert!(refusal.to_string().contains(&format!("{limit} reads")));
        }
    }

    #[tokio::test]
    async fn host_reads_and_writes_cannot_cross_producers() {
        let own = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let secret = other.path().join("secret.txt");
        std::fs::write(&secret, "sibling answer").unwrap();
        let mut tools = HostTools::new(&["Read", "Write"], &[], own.path().to_str()).unwrap();
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let result = tools
            .execute(&app, "Read", &json!({"file_path":secret}))
            .await;
        assert_eq!(result["success"], false);
        let result = tools
            .execute(
                &app,
                "Write",
                &json!({"file_path":secret,"content":"replace"}),
            )
            .await;
        assert_eq!(result["success"], false);
        assert_eq!(std::fs::read_to_string(secret).unwrap(), "sibling answer");
    }
}
