//! What each OpenAI model family accepts, by version. OpenAI's model list names
//! models without their capabilities, so these follow its model pages. A model
//! newer than this file gets what every family since GPT-5.6 has accepted, so
//! that a tier can move to a new release without an app update.

/// Every thinking level, lowest first.
const LADDER: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// The version in a name such as `gpt-6.2-sol`: (6, 2).
fn version(model: &str) -> Option<(u32, u32)> {
    let number = model.strip_prefix("gpt-")?.split('-').next()?;
    let (major, minor) = number.split_once('.').unwrap_or((number, "0"));
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// The thinking levels a model lists, lowest first. Empty when it has none.
pub(crate) fn efforts(model: &str) -> &'static [&'static str] {
    // The ChatGPT snapshots choose their own thinking.
    if model.contains("-chat") {
        return &[];
    }
    match version(model) {
        Some((5, 0)) => &LADDER[1..5],
        Some((5, 1)) => &["none", "low", "medium", "high"],
        Some((5, 2..=5)) => &["none", "low", "medium", "high", "xhigh"],
        Some((5, 6)) => &["none", "low", "medium", "high", "xhigh", "max"],
        Some((6, _)) if can_skip_thinking(model) => {
            &["none", "low", "medium", "high", "xhigh", "max"]
        }
        Some(version) if version > (5, 6) => &LADDER[2..],
        None if ["o1", "o3", "o4"]
            .iter()
            .any(|name| model.starts_with(name)) =>
        {
            &LADDER[2..5]
        }
        _ => &[],
    }
}

/// The GPT-6 models that take `none`. Astra, and Sol from 6.1, refuse it.
fn can_skip_thinking(model: &str) -> bool {
    ["gpt-6-sol", "gpt-6-luna", "gpt-6.1-terra"]
        .iter()
        .any(|name| model.starts_with(name))
}

/// The level to send for the one chosen: itself when the model lists it, else
/// the nearest one below, so a level saved for another model can't fail the
/// call. Choosing some thinking never turns it off.
pub(crate) fn effort(model: &str, chosen: &str) -> Option<&'static str> {
    let rank = |level: &str| LADDER.iter().position(|step| *step == level);
    let wanted = rank(chosen)?;
    let mut levels = efforts(model)
        .iter()
        .copied()
        .filter(|level| *level != "none" || chosen == "none");
    let lowest = levels.clone().next();
    levels.rfind(|level| rank(level) <= Some(wanted)).or(lowest)
}

/// Whether a prompt can mark where its reusable part ends. These models cache
/// up to a message's end or a mark, not at regular intervals as earlier ones do.
pub(crate) fn marks_cached_prefix(model: &str) -> bool {
    version(model).is_some_and(|version| version >= (5, 6))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_levels_follow_each_family() {
        for (model, lowest, highest) in [
            ("gpt-6.3-astra", "low", "max"),
            ("gpt-6.2-sol", "low", "max"),
            ("gpt-6.1-sol", "low", "max"),
            ("gpt-6-sol", "none", "max"),
            ("gpt-6.1-terra", "none", "max"),
            ("gpt-6-luna", "none", "max"),
            ("gpt-5.6-terra", "none", "max"),
            ("gpt-5.5", "none", "xhigh"),
            ("gpt-5.4-mini", "none", "xhigh"),
            ("gpt-5.1", "none", "high"),
            ("gpt-5", "minimal", "high"),
            ("o4-mini", "low", "high"),
            // Not released yet, so it gets the levels its predecessors share.
            ("gpt-6.9-sol", "low", "max"),
            ("gpt-7-astra", "low", "max"),
        ] {
            assert_eq!(efforts(model).first(), Some(&lowest), "{model}");
            assert_eq!(efforts(model).last(), Some(&highest), "{model}");
        }
        for model in ["gpt-4.1", "gpt-4o-mini", "gpt-5.2-chat-latest", "fixture"] {
            assert!(efforts(model).is_empty(), "{model}");
        }
    }

    #[test]
    fn an_unlisted_level_becomes_the_nearest_one_the_model_takes() {
        for (model, chosen, sent) in [
            ("gpt-6.2-sol", "max", Some("max")),
            ("gpt-6.2-sol", "none", Some("low")),
            ("gpt-6.2-sol", "minimal", Some("low")),
            ("gpt-5.6-sol", "none", Some("none")),
            ("gpt-5.6-sol", "minimal", Some("low")),
            ("gpt-5.4", "max", Some("xhigh")),
            ("gpt-5.1", "xhigh", Some("high")),
            ("o3", "xhigh", Some("high")),
            ("gpt-4.1", "high", None),
            ("gpt-6.2-sol", "", None),
            ("gpt-6.2-sol", "ultra", None),
        ] {
            assert_eq!(effort(model, chosen), sent, "{model} {chosen}");
        }
    }

    #[test]
    fn only_recent_models_take_a_cache_mark() {
        for model in ["gpt-5.6-luna", "gpt-6-luna", "gpt-6.3-astra", "gpt-7"] {
            assert!(marks_cached_prefix(model), "{model}");
        }
        for model in ["gpt-5.5", "gpt-4.1", "gpt-4o", "o3", "fixture"] {
            assert!(!marks_cached_prefix(model), "{model}");
        }
    }
}
