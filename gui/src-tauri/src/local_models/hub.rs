//! Finds models on Hugging Face and works out which files make up each one.
//!
//! Search text and model names go to huggingface.co, and nothing else does.
//! Results put the original publisher and known converters first and hide
//! altered copies, because the site's own order doesn't. Everything stays
//! reachable by asking for all results or pasting a link.

pub mod versions;

pub use versions::{Version, Versions};

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

#[cfg(not(test))]
const SITE: &str = "https://huggingface.co";
const LIMIT: Duration = Duration::from_secs(20);
/// Answers that are about the website and not about the model asked for.
pub const UNREACHABLE: &str = "Couldn’t reach Hugging Face. Check your internet connection.";
pub const TOO_MANY: &str =
    "Hugging Face is getting too many requests from here. Try again in a few minutes.";
/// A page of results with their chat templates runs to a few megabytes.
const MOST_BYTES: usize = 24 * 1024 * 1024;
/// Organizations that make language models. Anyone can publish a retrained copy
/// under their own name, so being a model's publisher isn't enough.
const MAKERS: [&str; 26] = [
    "allenai",
    "apple",
    "arcee-ai",
    "baidu",
    "bytedance-seed",
    "coherelabs",
    "deepseek-ai",
    "google",
    "huggingfacetb",
    "ibm-granite",
    "liquidai",
    "meta-llama",
    "meta-models",
    "microsoft",
    "minimaxai",
    "mistralai",
    "moonshotai",
    "nvidia",
    "openai",
    "opengvlab",
    "qwen",
    "servicenow-ai",
    "stepfun-ai",
    "swiss-ai",
    "tencent",
    "zai-org",
];
/// Publishers that convert other people's models without changing them.
const CONVERTERS: [&str; 4] = ["ggml-org", "unsloth", "lmstudio-community", "bartowski"];
/// Words people who remove a model's safety training use for the result.
const ALTERED: [&str; 7] = [
    "abliterated",
    "uncensored",
    "heretic",
    "unfiltered",
    "jailbreak",
    "nsfw",
    "derestricted",
];

/// One model in a list of results.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    /// `publisher/model`.
    pub id: String,
    pub license: Option<String>,
    /// Its publisher asks people to accept terms on the website first.
    pub gated: bool,
    pub tools: bool,
    pub longest: Option<u64>,
    pub parameters: Option<u64>,
    pub downloads: u64,
    pub updated: String,
}

fn api() -> String {
    #[cfg(test)]
    return tests::SITE_FOR_TEST
        .try_with(Clone::clone)
        .unwrap_or_else(|_| "http://127.0.0.1:0".into());
    #[cfg(not(test))]
    SITE.into()
}

async fn ask(path: &str, token: &str) -> Result<Value, String> {
    let client = crate::http_client::builder()
        .timeout(LIMIT)
        .user_agent("pipeline-app")
        .build()
        .map_err(|_| "Couldn’t set up the connection to Hugging Face.")?;
    let mut request = client.get(format!("{}{path}", api()));
    if !token.is_empty() {
        request = request.bearer_auth(token);
    }
    let offline = |_| UNREACHABLE.to_owned();
    let mut response = request.send().await.map_err(offline)?;
    match response.status().as_u16() {
        200 => (),
        401 | 403 => return Err("Hugging Face didn’t allow this. The model may be private, or your token may have expired.".into()),
        404 => return Err("Hugging Face has no model at that address.".into()),
        429 => return Err(TOO_MANY.into()),
        code => return Err(format!("Hugging Face answered with HTTP {code}.")),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(offline)? {
        if bytes.len() + chunk.len() > MOST_BYTES {
            return Err("Hugging Face’s answer was too long to read.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| "Hugging Face’s answer couldn’t be read.".to_owned())
}

/// Models in GGUF format that match `words`, or popular ones without any.
pub async fn search(words: &str, everything: bool, token: &str) -> Result<Vec<Listing>, String> {
    let words = words.trim();
    let mut query = reqwest::Url::parse("http://x/api/models").expect("a fixed address");
    {
        let mut pairs = query.query_pairs_mut();
        if !words.is_empty() {
            pairs.append_pair("search", words);
        }
        pairs.append_pair("filter", "gguf");
        pairs.append_pair(
            "sort",
            if words.is_empty() {
                "trendingScore"
            } else {
                "downloads"
            },
        );
        pairs.append_pair("limit", "100");
        for part in [
            "gguf",
            "gated",
            "downloads",
            "cardData",
            "tags",
            "lastModified",
        ] {
            pairs.append_pair("expand[]", part);
        }
    }
    let path = format!("{}?{}", query.path(), query.query().unwrap_or_default());
    let mut found = ask(&path, token).await?;
    if let (true, false, Some(list)) = (words.is_empty(), everything, found.as_array_mut()) {
        // Nobody asked for these by name, so only models from known makers.
        list.retain(|model| trust(model) < 2);
    }
    Ok(ranked(&found, everything))
}

fn ranked(found: &Value, everything: bool) -> Vec<Listing> {
    let mut all: Vec<(u8, Listing)> = found
        .as_array()
        .into_iter()
        .flatten()
        .filter(|model| everything || (chats(model) && !altered(model)))
        .filter_map(|model| Some((trust(model), listing(model)?)))
        .collect();
    all.sort_by(|(one, a), (two, b)| one.cmp(two).then(b.downloads.cmp(&a.downloads)));
    all.into_iter()
        .map(|(_, listing)| listing)
        .take(40)
        .collect()
}

fn listing(model: &Value) -> Option<Listing> {
    let about = &model["gguf"];
    let template = about["chat_template"].as_str().unwrap_or_default();
    Some(Listing {
        id: model["id"].as_str()?.to_owned(),
        license: model["cardData"]["license"].as_str().map(str::to_owned),
        gated: gated(model),
        tools: template.contains("tools"),
        longest: about["context_length"].as_u64(),
        parameters: about["total"].as_u64(),
        downloads: model["downloads"].as_u64().unwrap_or(0),
        updated: model["lastModified"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(10)
            .collect(),
    })
}

fn gated(model: &Value) -> bool {
    // `false`, or how access is given: `"auto"` or `"manual"`.
    model["gated"].is_string()
}

fn chats(model: &Value) -> bool {
    model["gguf"]["chat_template"]
        .as_str()
        .is_some_and(|text| !text.trim().is_empty())
}

fn altered(model: &Value) -> bool {
    let tags = model["tags"].as_array().into_iter().flatten();
    let card = model["cardData"]["tags"].as_array().into_iter().flatten();
    let bases = bases(model);
    let mut names = tags
        .chain(card)
        .filter_map(Value::as_str)
        .chain(model["id"].as_str())
        .chain(bases.iter().map(String::as_str));
    names.any(|name| {
        let name = name.to_ascii_lowercase();
        ALTERED.iter().any(|word| name.contains(word))
    })
}

fn bases(model: &Value) -> Vec<String> {
    match &model["cardData"]["base_model"] {
        Value::String(one) => vec![one.clone()],
        Value::Array(all) => all
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// 0 for a known maker's own model, 1 for a known converter's copy of one, 2
/// for the rest.
fn trust(model: &Value) -> u8 {
    let publisher = |id: &str| {
        let publisher = id.split('/').next().unwrap_or_default();
        publisher.to_ascii_lowercase()
    };
    let own = publisher(model["id"].as_str().unwrap_or_default());
    let maker = |name: &str| MAKERS.contains(&name);
    let from_a_maker = bases(model).iter().any(|base| maker(&publisher(base)));
    if maker(&own) {
        0
    } else if CONVERTERS.contains(&own.as_str()) && from_a_maker {
        1
    } else {
        2
    }
}

/// A model named by a link or by `publisher/model`, and a file of it if the
/// link leads to one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub file: Option<String>,
}

/// Reads what someone pasted: a page or file address, `publisher/model`, or
/// the form other local tools use, `hf.co/publisher/model:Q4_K_M`.
pub fn named(text: &str) -> Option<Named> {
    let text = text.trim();
    let text = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text);
    let text = ["www.huggingface.co/", "huggingface.co/", "hf.co/"]
        .iter()
        .find_map(|host| text.strip_prefix(host))
        .unwrap_or(text);
    let text = text.split(['?', '#']).next()?.trim_end_matches('/');
    let mut steps = text.split('/');
    let (publisher, model) = (steps.next()?, steps.next()?);
    let model = model.split(':').next()?;
    let valid = |name: &str| {
        !name.is_empty()
            && name.len() <= 96
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    (valid(publisher) && valid(model)).then_some(())?;
    let file = match steps.next() {
        None => None,
        Some("blob" | "resolve" | "raw") => {
            steps.next()?; // The version.
            let file = steps.collect::<Vec<_>>().join("/");
            file.to_ascii_lowercase().ends_with(".gguf").then_some(file)
        }
        Some("tree") => None,
        Some(_) => return None,
    };
    Some(Named {
        id: format!("{publisher}/{model}"),
        file,
    })
}

/// A model's page: the versions that can be downloaded, or, for a model with
/// none, copies of it that have some.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub listing: Listing,
    /// The exact state of the model the versions belong to.
    pub revision: String,
    pub versions: Vec<Version>,
    /// Converted copies, when the model itself has no file the engine can run.
    pub copies: Vec<Listing>,
}

pub async fn page(id: &str, token: &str) -> Result<Page, String> {
    let named = named(id).ok_or("That isn’t a Hugging Face model or link.")?;
    let model = ask(&format!("/api/models/{}?blobs=true", named.id), token).await?;
    let revision = model["sha"].as_str().unwrap_or_default().to_owned();
    if revision.len() != 40 || !revision.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Hugging Face didn’t say which version of the model this is.".into());
    }
    let versions = Versions::of(&model).list;
    let copies = if versions.is_empty() {
        let path = format!(
            "/api/models?filter=gguf&filter=base_model:quantized:{}&sort=downloads&limit=30&expand[]=gguf&expand[]=gated&expand[]=downloads&expand[]=cardData&expand[]=tags&expand[]=lastModified",
            named.id
        );
        ranked(&ask(&path, token).await?, false)
    } else {
        Vec::new()
    };
    Ok(Page {
        listing: listing(&model).ok_or("Hugging Face has no model at that address.")?,
        revision,
        versions,
        copies,
    })
}

/// Where a file of a model is downloaded from, at one exact version.
pub fn file_address(id: &str, revision: &str, file: &str) -> String {
    let mut url = reqwest::Url::parse(&api()).expect("a fixed address");
    {
        let mut steps = url.path_segments_mut().expect("an http address");
        steps.pop_if_empty();
        steps.extend(id.split('/')).push("resolve").push(revision);
        steps.extend(file.split('/'));
    }
    url.into()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::local_models::server::tests::serve;
    use serde_json::json;

    tokio::task_local! {
        /// Where a test's stand-in for the website answers.
        pub(crate) static SITE_FOR_TEST: String;
    }

    fn result(id: &str, base: &str, downloads: u64, template: &str) -> Value {
        json!({"id":id,"gated":false,"downloads":downloads,"lastModified":"2026-12-08T23:42:42.000Z",
            "cardData":{"license":"apache-2.0","base_model":base},"tags":["gguf"],
            "gguf":{"total":27_000_000_000u64,"context_length":262_144,"chat_template":template}})
    }

    #[test]
    fn publishers_come_first_and_altered_copies_are_left_out() {
        let chat = "{% if tools %}{% endif %}";
        let mut tagged = result("someone/Qwen3-Plain-GGUF", "Qwen/Qwen3", 900, chat);
        tagged["cardData"]["tags"] = json!(["Heretic"]);
        let found = json!([
            result("x/Qwen3-Uncensored-GGUF", "Qwen/Qwen3", 9_000, chat),
            tagged,
            result("hobby/Qwen3-GGUF", "Qwen/Qwen3", 5_000, chat),
            result("unsloth/Qwen3-GGUF", "Qwen/Qwen3", 700, chat),
            result("Qwen/Qwen3-GGUF", "Qwen/Qwen3", 300, chat),
            result("somebody/Persona-GGUF", "somebody/Persona", 6_000, chat),
            result("Qwen/Qwen3-Embedding-GGUF", "Qwen/Qwen3-Embedding", 800, ""),
        ]);
        let names = |everything| -> Vec<String> {
            ranked(&found, everything)
                .into_iter()
                .map(|one| one.id)
                .collect()
        };
        assert_eq!(
            names(false),
            [
                "Qwen/Qwen3-GGUF",
                "unsloth/Qwen3-GGUF",
                "somebody/Persona-GGUF",
                "hobby/Qwen3-GGUF"
            ]
        );
        assert_eq!(names(true).len(), 7);
        let first = &ranked(&found, false)[0];
        assert!(first.tools && !first.gated);
        assert_eq!(first.updated, "2026-12-08");
    }

    #[test]
    fn a_pasted_link_names_a_model_and_perhaps_a_file() {
        let model = |text: &str| named(text).map(|named| named.id);
        for text in [
            "Qwen/Qwen3-0.6B-GGUF",
            " https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/ ",
            "https://huggingface.co/Qwen/Qwen3-0.6B-GGUF/tree/main",
            "hf.co/Qwen/Qwen3-0.6B-GGUF:Q8_0",
            "https://huggingface.co/Qwen/Qwen3-0.6B-GGUF?library=llama.cpp",
        ] {
            assert_eq!(
                model(text).as_deref(),
                Some("Qwen/Qwen3-0.6B-GGUF"),
                "{text}"
            );
        }
        let file = named("https://huggingface.co/a/b/blob/main/Q4/m-00001-of-00002.gguf").unwrap();
        assert_eq!(file.file.as_deref(), Some("Q4/m-00001-of-00002.gguf"));
        for text in [
            "qwen",
            "https://example.com/a/b/c/d",
            "../../etc/passwd",
            "a/b/datasets",
            "a/ b",
        ] {
            assert_eq!(named(text), None, "{text}");
        }
    }

    #[test]
    fn a_file_name_cannot_lead_the_address_elsewhere() {
        let address = file_address("a/b", "abc", "x y/../m?.gguf");
        assert!(address.contains("/a/b/resolve/abc/"));
        assert!(
            address.contains("x%20y") && address.contains("%3F"),
            "{address}"
        );
    }

    /// Asks the real website, and downloads a model of 0.6 GB into the folder
    /// `PIPELINE_TEST_FOLDER`. Run it by hand.
    #[tokio::test]
    #[ignore]
    async fn the_real_site_lists_and_serves_a_small_model() {
        let site = "https://huggingface.co".to_owned();
        SITE_FOR_TEST
            .scope(site, async {
                for words in ["", "gemma 4"] {
                    println!("== {words:?}");
                    for one in search(words, false, "").await.unwrap().iter().take(8) {
                        println!(
                            "{} tools={} gated={} {:?}",
                            one.id, one.tools, one.gated, one.license
                        );
                    }
                }
                let raw = page("https://huggingface.co/Qwen/Qwen3-0.6B", "")
                    .await
                    .unwrap();
                println!(
                    "copies: {:?}",
                    raw.copies
                        .iter()
                        .take(3)
                        .map(|one| &one.id)
                        .collect::<Vec<_>>()
                );
                let many = page("unsloth/Qwen3-0.6B-GGUF", "").await.unwrap();
                for one in &many.versions {
                    println!(
                        "{} {:.2} GB {:?} files={}",
                        one.label,
                        one.bytes as f64 / 1e9,
                        one.quality,
                        one.pieces.len()
                    );
                }
                let toy = page("Qwen/Qwen3-0.6B-GGUF", "").await.unwrap();
                let piece = &toy.versions[0].pieces[0];
                assert!(piece.bytes < 1_000_000_000);
                let folder =
                    std::path::PathBuf::from(std::env::var("PIPELINE_TEST_FOLDER").unwrap());
                let url = file_address(&toy.listing.id, &toy.revision, &piece.name);
                let file = crate::local_models::download::File {
                    url: &url,
                    token: "",
                    bytes: piece.bytes,
                    sha256: &piece.sha256,
                    to: &folder.join("toy.gguf"),
                };
                let started = std::time::Instant::now();
                crate::local_models::download::fetch(&file, &Default::default())
                    .await
                    .unwrap();
                println!("downloaded and checked in {:?}", started.elapsed());
            })
            .await;
    }

    #[tokio::test]
    async fn a_model_without_files_to_run_offers_converted_copies() {
        let (url, asked) = serve(|path, _| {
            let answer = if path.starts_with("/api/models/meta/Muse?") {
                json!({"id":"meta/Muse","sha":"a".repeat(40),"gated":"manual","siblings":[{"rfilename":"model.safetensors","size":5}]})
            } else {
                json!([result("unsloth/Muse-GGUF", "meta/Muse", 5, "{{ tools }}")])
            };
            (200, "application/json", answer.to_string())
        });
        let site = url.trim_end_matches("/v1").to_owned();
        let page = SITE_FOR_TEST
            .scope(site, page("https://huggingface.co/meta/Muse", ""))
            .await
            .unwrap();
        assert!(page.listing.gated && page.versions.is_empty());
        assert_eq!(page.copies[0].id, "unsloth/Muse-GGUF");
        let asked = asked.lock().unwrap();
        assert!(asked[1].0.contains("base_model:quantized:meta/Muse"));
    }
}
