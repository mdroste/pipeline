//! Research evaluation records and measured performance budgets.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceBudget {
    pub metric: String,
    pub unit: String,
    pub budget_value: f64,
    pub rationale: String,
}

pub fn performance_budgets() -> Vec<PerformanceBudget> {
    vec![
        PerformanceBudget {
            metric: "cold_route_load".into(),
            unit: "ms".into(),
            budget_value: 1200.0,
            rationale: "Workspace route becomes interactive on a release-class desktop".into(),
        },
        PerformanceBudget {
            metric: "warm_conversation_open".into(),
            unit: "ms".into(),
            budget_value: 250.0,
            rationale: "Bounded local hydration for the visible transcript window".into(),
        },
        PerformanceBudget {
            metric: "send_to_first_visible_state".into(),
            unit: "ms".into(),
            budget_value: 150.0,
            rationale: "Persisted user intent or visible pending state, excluding provider latency"
                .into(),
        },
        PerformanceBudget {
            metric: "stream_update_interval".into(),
            unit: "ms".into(),
            budget_value: 100.0,
            rationale: "Coalesced streaming remains perceptually continuous".into(),
        },
        PerformanceBudget {
            metric: "large_transcript_window".into(),
            unit: "ms".into(),
            budget_value: 100.0,
            rationale: "Render at most 200 transcript items initially".into(),
        },
        PerformanceBudget {
            metric: "context_assembly".into(),
            unit: "ms".into(),
            budget_value: 500.0,
            rationale: "Bounded 512 KiB deterministic context assembly".into(),
        },
        PerformanceBudget {
            metric: "cancel_visible".into(),
            unit: "ms".into(),
            budget_value: 250.0,
            rationale: "Cancellation request becomes visible independently of process exit".into(),
        },
        PerformanceBudget {
            metric: "idle_cpu".into(),
            unit: "percent".into(),
            budget_value: 2.0,
            rationale: "Five-minute idle median after route hydration on a release-class desktop"
                .into(),
        },
        PerformanceBudget {
            metric: "idle_memory".into(),
            unit: "mib".into(),
            budget_value: 350.0,
            rationale: "Resident memory after opening and idling a plain conversation".into(),
        },
    ]
}
