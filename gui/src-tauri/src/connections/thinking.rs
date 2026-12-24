//! Model thinking options shared by catalogs and both API callers.
use serde_json::{json, Value};

/// Every thinking level, lowest first.
pub(crate) const LADDER: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// The level to send for the one chosen: itself when the model lists it, else
/// the nearest one below, so a level saved for another model can't fail the
/// call. Choosing some thinking never turns it off. None when the model lists
/// no level or the chosen one isn't known.
pub(crate) fn nearest<'a>(
    listed: impl IntoIterator<Item = &'a str>,
    chosen: &str,
) -> Option<&'a str> {
    let rank = |level: &str| LADDER.iter().position(|step| *step == level);
    let wanted = rank(chosen)?;
    let mut levels: Vec<_> = listed
        .into_iter()
        .filter(|level| *level != "none" || chosen == "none")
        .filter_map(|level| Some((rank(level)?, level)))
        .collect();
    levels.sort_unstable();
    levels
        .iter()
        .rfind(|(step, _)| *step <= wanted)
        .or(levels.first())
        .map(|(_, level)| *level)
}

pub fn google_config(model: &str, effort: &str) -> Result<Option<Value>, String> {
    if effort.trim().is_empty() {
        return Ok(None);
    }
    if !google_efforts(model).iter().any(|value| value == effort) {
        return Err("Choose a thinking level listed for this model.".into());
    }
    Ok(Some(google_thinking(model, effort)))
}

/// Callers validate the level against the model's listed efforts first
/// (`ApiConnection::from_settings`), so every level a catalog can list is sent,
/// matching the conversation path.
pub fn anthropic_config(effort: &str) -> Option<Value> {
    match effort {
        "low" | "medium" | "high" | "xhigh" | "max" => Some(json!({"effort":effort})),
        _ => None,
    }
}

pub(crate) fn google_efforts(model: &str) -> Vec<String> {
    let model = model.trim_start_matches("models/");
    let levels: &[&str] = if model.starts_with("gemini-2.5-pro") {
        &["low", "medium", "high"]
    } else if model.starts_with("gemini-2.5-flash") {
        &["none", "low", "medium", "high"]
    } else if model.starts_with("gemini-3-pro") {
        &["low", "high"]
    } else if model.starts_with("gemini-3.1-flash-lite-image") {
        &["minimal", "high"]
    } else if model.starts_with("gemini-3.8-flash")
        || model.starts_with("gemini-4-argon")
        || model.starts_with("gemini-3.1-pro")
    {
        &["low", "medium", "high"]
    } else if [
        "gemini-3-flash",
        "gemini-3.1-flash-lite",
        "gemini-3.5-flash-lite",
        "gemini-3.6-flash",
    ]
    .iter()
    .any(|prefix| model.starts_with(prefix))
    {
        &["minimal", "low", "medium", "high"]
    } else {
        &[]
    };
    levels.iter().map(|s| (*s).into()).collect()
}

pub(crate) fn google_thinking(model: &str, effort: &str) -> serde_json::Value {
    if model
        .trim_start_matches("models/")
        .starts_with("gemini-2.5-")
    {
        serde_json::json!({"thinkingBudget":match effort { "none"=>0, "low"=>1024, "medium"=>4096, _=>8192 }})
    } else {
        serde_json::json!({"thinkingLevel":effort})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_a_model_lacks_becomes_the_nearest_one_below() {
        let listed = ["high", "low", "medium"];
        assert_eq!(nearest(listed, "max"), Some("high"));
        assert_eq!(nearest(listed, "medium"), Some("medium"));
        // Choosing some thinking never turns it off, and none is a floor.
        assert_eq!(nearest(["none", "low"], "minimal"), Some("low"));
        assert_eq!(nearest(listed, "none"), Some("low"));
        assert_eq!(nearest([], "high"), None);
        assert_eq!(nearest(listed, "unheard of"), None);
    }
}
