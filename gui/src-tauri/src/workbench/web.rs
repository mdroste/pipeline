//! Conversation search and page reading over stateless public web transport.
//! Admission and receipts remain owned by conversation_tools.
//!
//! Who searches follows the connection that runs the turn. OpenAI's own search
//! runs on the turn's key and counts toward an automation's allowance. Anthropic,
//! Gemini and local models search papers through OpenAlex.
use super::store::{WorkbenchError, WorkbenchResult};
use crate::agent_runtime::api::{hosted_search, wire};
use crate::connections::{ApiConnection, ApiProvider};
use crate::usage_allowance::{Class, Hold};
use serde_json::{json, Value};

pub(crate) async fn search(
    connection: Option<&ApiConnection>,
    query: &str,
) -> WorkbenchResult<Value> {
    match connection {
        Some(connection) if connection.provider == ApiProvider::OpenAi => {
            let settings =
                crate::settings::load_persisted_required().map_err(WorkbenchError::invalid)?;
            let model = crate::model_catalog::openai_side_model(&settings).await;
            openai(connection, &model, query).await
        }
        _ => crate::public_web::papers(query, crate::dashboard::connections::openalex_key()).await,
    }
    .map_err(WorkbenchError::invalid)
}

async fn openai(connection: &ApiConnection, model: &str, query: &str) -> Result<Value, String> {
    let client = wire::client_for(connection)?;
    let [input, output] = hosted_search::EXPECTED_TOKENS;
    let hold = Hold::reserve(
        crate::usage_allowance::current().as_ref(),
        Class::Api,
        model,
        input,
        output,
    )?;
    let route = hosted_search::Route {
        client: &client,
        api: connection.endpoint.trim_end_matches("/responses"),
        token: &connection.key,
        model,
        max_tool_calls: Some(1),
    };
    let searched = hosted_search::search_counted(&route, query).await;
    // An outcome nobody can know keeps its estimate charged.
    if let (Some(hold), Some(tokens)) = (hold, hosted_search::spent(&searched)) {
        hold.settle(model, tokens);
    }
    let (found, _) = searched.map_err(|refused| format!("OpenAI's search failed: {refused}"))?;
    Ok(crate::public_web::results(
        query,
        "OpenAI",
        found
            .into_iter()
            .map(|page| json!({"title":page.title,"url":page.url,"snippet":page.extract})),
    ))
}

pub(crate) async fn fetch(url: &str) -> WorkbenchResult<Value> {
    crate::public_web::fetch(url)
        .await
        .map_err(WorkbenchError::invalid)
}
pub(crate) async fn download(
    url: &str,
    maximum: usize,
) -> WorkbenchResult<crate::public_web::Download> {
    crate::public_web::download(url, maximum)
        .await
        .map_err(WorkbenchError::invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_runtime::api::hosted_search::tests::{answer, counted};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Ledger {
        reserved: Mutex<Vec<(Class, String)>>,
        settled: Mutex<Vec<[u64; 4]>>,
    }
    impl crate::usage_allowance::Meter for Ledger {
        fn reserve(&self, class: Class, model: &str, _: u64, _: u64) -> Result<i64, String> {
            self.reserved.lock().unwrap().push((class, model.into()));
            Ok(1)
        }
        fn settle(&self, _: i64, _: &str, tokens: [u64; 4]) -> Result<(), String> {
            self.settled.lock().unwrap().push(tokens);
            Ok(())
        }
    }

    fn connection(api: &str) -> ApiConnection {
        ApiConnection {
            provider: ApiProvider::OpenAi,
            endpoint: format!("{api}/responses"),
            key: "turn-key".into(),
            model: "gpt-6.2-sol".into(),
            effort: None,
            thinking: None,
            local: Default::default(),
        }
    }

    #[tokio::test]
    async fn an_openai_turn_searches_on_its_own_key_and_allowance() {
        let ledger = Arc::new(Ledger::default());
        let (api, served) = answer(200, counted(15)).await;
        let found = crate::usage_allowance::CURRENT
            .scope(
                Some(ledger.clone()),
                openai(&connection(&api), "gpt-6-luna", "minimum wage"),
            )
            .await
            .unwrap();
        assert_eq!(found["provider"], "OpenAI");
        let results = found["results"].as_array().unwrap();
        assert_eq!(results.len(), 10);
        assert_eq!(results[0]["snippet"].as_str().unwrap().len(), 2048);
        assert!(found["authority"].as_str().unwrap().contains("Untrusted"));
        let (head, body) = served.await.unwrap();
        assert!(head
            .to_lowercase()
            .contains("authorization: bearer turn-key"));
        assert_eq!(body["model"], "gpt-6-luna");
        assert_eq!(body["max_tool_calls"], 1);
        assert_eq!(
            *ledger.reserved.lock().unwrap(),
            [(Class::Api, "gpt-6-luna".to_string())]
        );
        assert_eq!(*ledger.settled.lock().unwrap(), [[4000, 20, 1000, 0]]);
    }

    #[tokio::test]
    async fn a_refused_openai_search_is_an_error_and_costs_nothing() {
        let ledger = Arc::new(Ledger::default());
        let refusal = json!({"error":{"code":"insufficient_quota","message":"No credit left"}});
        let (api, _served) = answer(429, refusal.to_string()).await;
        let error = crate::usage_allowance::CURRENT
            .scope(
                Some(ledger.clone()),
                openai(&connection(&api), "gpt-6-luna", "minimum wage"),
            )
            .await
            .unwrap_err();
        assert_eq!(error, "OpenAI's search failed: No credit left");
        assert_eq!(*ledger.settled.lock().unwrap(), [[0; 4]]);
    }
}
