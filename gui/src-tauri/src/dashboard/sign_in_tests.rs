//! Replace only outbound provider requests on the current test task.
use reqwest::Url;
use serde_json::Value;
type Service = Box<dyn Fn(&Url, Option<&str>, Option<&[(&str, &str)]>) -> Value + Send + Sync>;
tokio::task_local! { pub(super) static SERVICE:Service; }
