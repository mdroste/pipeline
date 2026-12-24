//! Durable Review records for extraction, orientation, calls and reports.

mod calls;
mod edits;
mod extraction;
mod findings;
mod orientation;
mod pangram;
mod report;

pub use calls::{StageUsage, StepCallRecord, StepOutput, ToolCallCounts, ToolCallKind};
pub use edits::{
    DocumentEdit, EditBrief, EditChange, EditChoice, EditQuestion, EditReading, EditSection,
    EditSet, EditVersion, ReadParagraph, ReaderTest, RepeatedSentence, RetainedPassage, Verdict,
};
pub use extraction::ExtractionResult;
pub use findings::{
    Finding, FindingEvidence, FindingSet, NamedRunProduct, PaperReviewIndex, PaperTopic,
    ReviewerComment, RunProducts, ValidationDisposition,
};
pub use orientation::{
    paper_view, survey_hint, ExtractionQualityNote, FormalResult, NotationEntry, OrientationMap,
    PaperMetadata, PaperType, ReviewPlan, ReviewSelectionNote, SectionEntry, TableFigure,
};
pub use pangram::{
    PangramLabel, PangramParagraph, PangramPiece, PangramPlacement, PangramReport, PangramSection,
    PangramSegment,
};
pub use report::{EditorSynthesis, PipelineReport, RefereeReport, ReportQuality, StepFailure};

#[cfg(test)]
mod tests;
