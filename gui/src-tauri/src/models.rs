//! Durable Review records for extraction, orientation, calls and reports.

mod calls;
mod edits;
mod extraction;
mod findings;
mod orientation;
mod pangram;
mod report;

pub use calls::{CallUsage, StageUsage, StepCallRecord, StepOutput, ToolCallCounts, ToolCallKind};
pub use edits::{
    DocumentEdit, EditBrief, EditChange, EditChoice, EditQuestion, EditReading, EditSection,
    EditSet, EditVersion, ReadParagraph, ReaderTest, RepeatedSentence, RetainedPassage, Verdict,
};
pub use extraction::ExtractionResult;
pub use findings::{
    Finding, FindingEvidence, FindingSet, NamedRunProduct, PaperReviewIndex, PaperTopic,
    ReviewerComment, RunProducts, ValidationDisposition,
};
#[cfg(test)]
pub use orientation::PaperMetadata;
#[cfg(test)]
pub use orientation::PaperType;
pub use orientation::{paper_view, survey_hint, OrientationMap, ReviewPlan};
pub use pangram::{
    PangramLabel, PangramParagraph, PangramPiece, PangramPlacement, PangramReport, PangramSection,
    PangramSegment,
};
#[cfg(test)]
pub use report::EditorSynthesis;
#[cfg(test)]
pub use report::RefereeReport;
pub use report::{PipelineReport, ReportQuality, StepFailure};

#[cfg(test)]
mod tests;

/// Whether an exhibit is a figure or a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum ExhibitKind {
    Figure,
    Table,
}

impl ExhibitKind {
    pub fn noun(self) -> &'static str {
        match self {
            Self::Figure => "Figure",
            Self::Table => "Table",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Figure => "figure",
            Self::Table => "table",
        }
    }
}
