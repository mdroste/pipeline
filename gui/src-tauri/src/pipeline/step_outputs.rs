//! What one step hands to the next: the earlier outputs it selected, and the
//! key that carries a list element's own text.
use crate::models::StepOutput;
use std::sync::Arc;

/// A list element's own text for `{item}`. Without it, a step gets the
/// element as JSON, where a document's quotation marks and backslashes are
/// escaped and can't be quoted back exactly.
pub(crate) const ITEM_TEXT_KEY: &str = "x-pipeline-item-text";

/// Blocking workers need an owned handle, but the reports usually form a
/// single producer group or an entire wave. Keep only that slice visible
/// to prompts and editorial checks. Disjoint selections are compacted.
#[derive(Default)]
pub(crate) struct SelectedOutputs {
    outputs: Arc<Vec<StepOutput>>,
    range: std::ops::Range<usize>,
}
impl SelectedOutputs {
    pub(crate) fn select(
        outputs: &Arc<Vec<StepOutput>>,
        matches: impl Fn(&StepOutput) -> bool,
    ) -> Self {
        let mut selected = outputs
            .iter()
            .enumerate()
            .filter(|(_, output)| matches(output))
            .map(|(i, _)| i);
        let Some(start) = selected.next() else {
            return Self::default();
        };
        let mut end = start + 1;
        while let Some(index) = selected.next() {
            if index != end {
                let mut grouped = outputs[start..end].to_vec();
                grouped.push(outputs[index].clone());
                grouped.extend(selected.map(|i| outputs[i].clone()));
                return grouped.into();
            }
            end += 1;
        }
        Self {
            outputs: Arc::clone(outputs),
            range: start..end,
        }
    }
}
impl From<Vec<StepOutput>> for SelectedOutputs {
    fn from(outputs: Vec<StepOutput>) -> Self {
        Self {
            range: 0..outputs.len(),
            outputs: Arc::new(outputs),
        }
    }
}
impl std::ops::Deref for SelectedOutputs {
    type Target = [StepOutput];
    fn deref(&self) -> &Self::Target {
        &self.outputs[self.range.clone()]
    }
}
