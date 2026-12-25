//! Which model a quality tier means today.
//!
//! The bundled policy names a tier with a pattern such as
//! `claude-opus-{version}`, and the newest listed model that fits it fills the
//! tier. New releases are picked up from the provider's own list without an app
//! update, while the tiers and the shape of an acceptable name stay fixed in
//! the signed build: a specialty variant such as `gemini-3.1-flash-lite-image`
//! never fits.
use super::ModelCatalogEntry;

const VERSION: &str = "{version}";

/// How recent a fitting model is; the greatest is the newest. A stable name
/// outranks a preview of the same version, and an undated name a snapshot.
type Recency = ((u32, u32), bool, bool);

/// `None` when `id` is not a model of the family that `pattern` names.
pub(super) fn recency(pattern: &str, id: &str) -> Option<Recency> {
    let (before, after) = pattern.split_once(VERSION)?;
    let shape = crate::regex_cache::regex(&format!(
        r"^{}(\d{{1,2}})(?:[.-](\d{{1,2}}))?{}(-preview(?:-\d{{2}}-\d{{2,4}})?)?(-\d{{8}}|-\d{{4}}-\d{{2}}-\d{{2}})?$",
        regex::escape(before),
        regex::escape(after),
    ));
    let found = shape.captures(id)?;
    let number = |at: usize| {
        found
            .get(at)
            .map_or(Some(0), |part| part.as_str().parse().ok())
    };
    Some((
        (number(1)?, number(2)?),
        found.get(3).is_none(),
        found.get(4).is_none(),
    ))
}

pub(super) fn newest(pattern: &str, models: &[ModelCatalogEntry]) -> Option<String> {
    models
        .iter()
        .filter(|model| !model.deprecated)
        .filter_map(|model| Some((recency(pattern, &model.id)?, &model.id)))
        .max()
        .map(|(_, id)| id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn newest_of(pattern: &str, ids: &[&str]) -> Option<String> {
        let models: Vec<_> = ids
            .iter()
            .map(|id| super::super::policy::entry(*id))
            .collect();
        newest(pattern, &models)
    }

    #[test]
    fn the_highest_version_wins_whatever_order_the_provider_lists() {
        for ids in [
            ["claude-opus-4-8", "claude-opus-5-6", "claude-opus-5"],
            ["claude-opus-5-6", "claude-opus-5", "claude-opus-4-8"],
        ] {
            assert_eq!(
                newest_of("claude-opus-{version}", &ids).as_deref(),
                Some("claude-opus-5-6")
            );
        }
        // Compared as numbers, so 5.10 follows 5.9.
        assert_eq!(
            newest_of(
                "claude-opus-{version}",
                &["claude-opus-5-9", "claude-opus-5-10"]
            )
            .as_deref(),
            Some("claude-opus-5-10")
        );
    }

    #[test]
    fn snapshot_dates_are_not_versions() {
        assert_eq!(
            newest_of(
                "claude-haiku-{version}",
                &["claude-haiku-4-20250514", "claude-haiku-4-5-20251001"]
            )
            .as_deref(),
            Some("claude-haiku-4-5-20251001")
        );
        assert_eq!(
            newest_of(
                "claude-opus-{version}",
                &["claude-opus-5-6-20261221", "claude-opus-5-6"]
            )
            .as_deref(),
            Some("claude-opus-5-6")
        );
    }

    #[test]
    fn specialty_variants_and_other_tiers_never_fill_a_tier() {
        let ids = [
            "gemini-3.8-flash-tts",
            "gemini-3.8-live",
            "gemini-3.1-flash-lite-image",
            "gemini-3.1-pro-preview-customtools",
            "gemini-3.1-pro-preview",
            "gemini-3.5-flash-lite",
            "gemini-3.6-flash",
        ];
        for (pattern, model) in [
            ("gemini-{version}-pro", "gemini-3.1-pro-preview"),
            ("gemini-{version}-flash", "gemini-3.6-flash"),
            ("gemini-{version}-flash-lite", "gemini-3.5-flash-lite"),
        ] {
            assert_eq!(newest_of(pattern, &ids).as_deref(), Some(model));
        }
        assert_eq!(newest_of("claude-opus-{version}", &ids), None);
        assert_eq!(
            newest_of("claude-opus-{version}", &["claude-opus-5-6-fast"]),
            None
        );
    }

    #[test]
    fn a_stable_release_replaces_its_own_preview_but_not_a_newer_one() {
        let pro = "gemini-{version}-pro";
        assert_eq!(
            newest_of(pro, &["gemini-3.1-pro-preview", "gemini-3.1-pro"]).as_deref(),
            Some("gemini-3.1-pro")
        );
        assert_eq!(
            newest_of(pro, &["gemini-3.1-pro", "gemini-3.3-pro-preview"]).as_deref(),
            Some("gemini-3.3-pro-preview")
        );
    }

    #[test]
    fn a_deprecated_model_is_passed_over() {
        let mut models: Vec<_> = ["gemini-2.5-pro", "gemini-2.0-pro"]
            .map(super::super::policy::entry)
            .into();
        models[0].deprecated = true;
        assert_eq!(
            newest("gemini-{version}-pro", &models).as_deref(),
            Some("gemini-2.0-pro")
        );
    }
}
