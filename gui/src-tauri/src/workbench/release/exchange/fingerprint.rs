//! Content identity for project exchange objects.
use super::sort_json;
use serde_json::Value;

/// Content fingerprint that ignores volatile bookkeeping so identical research
/// content compares equal across stores.
pub fn fingerprint(value: &Value) -> String {
    let mut v = value.clone();
    fn strip(v: &mut Value) {
        match v {
            Value::Object(o) => {
                for key in [
                    "workspaceId",
                    "updatedAt",
                    "createdAt",
                    "revision",
                    "textReference",
                    "storageReference",
                    "cwd",
                    "sessionId",
                    "profileId",
                    "artifactId",
                    "compiledArtifactId",
                    "entrypoint",
                    "paperId",
                    // Rewritten by every import: evidence freshness and
                    // unpackaged-output markers never describe content.
                    "freshness",
                    "staleReason",
                    "unavailable",
                    // Local import markers, never part of what was sent.
                    "importedFrom",
                    "importedStatus",
                    // The researcher's local dismissal of an unfinished run.
                    "dismissedAt",
                ] {
                    o.remove(key);
                }
                o.values_mut().for_each(strip);
            }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut v);
    sort_json(&mut v);
    crate::sha256::hex(v.to_string().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::fingerprint;
    use serde_json::json;

    #[test]
    fn a_local_dismissal_does_not_change_a_runs_identity() {
        let run =
            json!({"id": "e1", "outcome": "outcome_unknown", "validation": {"exitCode": null}});
        let dismissed = json!({"id": "e1", "outcome": "outcome_unknown", "validation": {"exitCode": null, "dismissedAt": "2026-12-16T00:00:00Z"}});
        assert_eq!(fingerprint(&run), fingerprint(&dismissed));
    }
}
