import type { PangramReport } from "./pangramReport";
import type { OrientationMap } from "./reviewOrientationTypes";
import type { NamedProductSpec } from "./workflowTypes";
import type {
  PassTiming,
  ReviewRoutingSummary,
  RuntimeStage,
} from "./reviewRuntimeTypes";

/** Provider-neutral breakdown of model-issued tool calls. */
export interface ToolCallCounts {
  text_file: number;
  image: number;
  web: number;
  shell_or_other: number;
  unknown: number;
}

export interface StepOutput {
  step_id: string;
  step_label: string;
  /** Explicit identity for sibling agent reports that should be merged. */
  merge_group?: string;
  /** Source item bound to `{item}` for a fan-out unit. */
  fan_out_item?: string;
  phase: string;
  agent: string;
  raw_text: string;
  /** Whether raw_text is a schema-validated standalone JSON artifact. */
  structured_json?: boolean;
  /** Host-rendered view of a validated structured editorial record. */
  rendered_markdown?: string;
  /** Wall-clock seconds the step's LLM call took (0 for pre-1.1 reports). */
  duration_secs?: number;
  input_tokens?: number;
  output_tokens?: number;
  cached_input_tokens?: number;
  cache_write_input_tokens?: number;
  /** Provider-reported model generations inside this step. */
  model_round_trips?: number;
  /** Provider-reported tool calls inside this step. */
  tool_calls?: ToolCallCounts;
  attempt_count?: number;
  /** Effective model id/alias used for this step. */
  model?: string;
  /** Provider that ran this step. */
  provider?: string;
  model_transport?: string;
  model_policy?: string;
  model_source?: string;
  model_catalog_updated_at?: string;
  calls?: StepCallRecord[];
  /** True when the step was skipped by its run_if guard. */
  skipped?: boolean;
}

export interface StepCallRecord {
  peak_input_tokens?: number;
  role?: string;
  provider?: string;
  agent?: string;
  model?: string;
  model_transport?: string;
  model_policy?: string;
  model_source?: string;
  model_catalog_updated_at?: string;
  /**
   * How the app knows `model`: reported by the provider, requested by
   * Pipeline, expected (the CLI chose and did not say), or unknown.
   */
  model_basis?: "reported" | "requested" | "expected" | "unknown" | "";
  /** Requested thinking level. Empty when the provider's default applied. */
  effort?: string;
  duration_secs?: number;
  input_tokens?: number;
  output_tokens?: number;
  cached_input_tokens?: number;
  cache_write_input_tokens?: number;
  model_round_trips?: number;
  tool_calls?: ToolCallCounts;
  attempt_count?: number;
}

/** A preparation stage before the steps (reading the document, planning the
 * review): its duration and any model calls. Absent for reruns and reports
 * saved before it existed. */
export interface StageUsage {
  /** Runtime stage kind: "extracting" or "orienting". */
  stage: string;
  /** The stage label the run showed, such as "Choosing reviewers". */
  label?: string;
  /** Wall-clock seconds for the whole stage. */
  duration_secs?: number;
  calls?: StepCallRecord[];
}

// --- Report types ---

export interface StepFailure {
  step_id: string;
  step_label: string;
  /** Execution phase; absent on reports saved before phase-aware failures. */
  phase?: string;
  error: string;
  /** Provider calls the step made before it failed; absent on older reports. */
  calls?: StepCallRecord[];
}

export interface PipelineReport {
  /**
   * Survey JSON built before the steps ran. Raw — any schema the profile's
   * survey prompt produces. Paper-review profiles produce OrientationMap;
   * use isPaperOrientation() before treating it as one.
   */
  orientation: OrientationMap | Record<string, unknown> | null;
  step_outputs: StepOutput[];
  stage_usage?: StageUsage[];
  failed_steps?: StepFailure[];
  products?: RunProducts;
  quality?: ReportQuality;
  // Legacy fields for old saved reports
  referee_reports?: RefereeReport[];
  editor?: EditorSynthesis | null;
  report_date: string;
  paper_hash: string;
}

export interface FindingEvidence {
  evidence_type?: string;
  verification_status?: string;
  page?: number;
  line_start?: number;
  line_end?: number;
  node_id?: string;
  asset_id?: string;
  artifact_path?: string;
  source_path?: string;
  source_input?: string;
  source_hash?: string;
  url?: string;
  doi?: string;
  publisher?: string;
  accessed_at?: string;
  query_id?: string;
  call_id?: string;
  description?: string;
  quote?: string;
}

export interface Finding {
  rank?: number;
  id: string;
  source_key?: string;
  /** Report ids of the reviewer analyses that support this finding. */
  sources?: string[];
  reviewer_ids?: string[];
  source_call_ids?: string[];
  title: string;
  category?: string;
  priority?: string;
  confidence?: string;
  verification_status?: string;
  problem?: string;
  consequence?: string;
  recommended_action?: string;
  body: string;
  evidence?: FindingEvidence[];
}

export interface ReviewerComment {
  comment_id: string;
  reviewer: string;
  title: string;
  disposition: "included" | "excluded" | "deferred" | "overflow";
  reason: string;
  finding_ids: string[];
}

export interface PaperReviewIndex {
  priorities?: string[];
  topics: { finding_id: string; topic: string; short_title: string }[];
  comments: ReviewerComment[] | null;
}

export interface FindingSet {
  paper_review?: PaperReviewIndex;
  /** Listed most severe first, and numbered in this order by the report. */
  by_importance?: boolean;
  schema_version: number;
  source_step_id: string;
  source_step_label: string;
  taxonomy?: string[];
  findings: Finding[];
}

/** One accepted edit; `original` and `replacement` are exact source text. */
export interface DocumentEdit {
  id: string;
  /** What is wrong. Absent from runs before editors named their edits. */
  title?: string;
  kind?: string;
  page?: number;
  section?: string;
  location: string;
  original: string;
  /** Absent when the edit deletes the passage. */
  replacement?: string;
  reason: string;
  check: string;
  optional?: boolean;
  /** Edits that must be accepted with this one. */
  requires?: string[];
  /** Where a deleted passage's content remains. */
  retained?: { page?: number; text: string }[];
  /** Byte range in the readable text. */
  span?: [number, number];
  /** The other places the same problem occurs, changed with this one. */
  more?: EditChange[];
  /** The words in `original` that give it away. */
  words?: string[];
  /** What the author can put in its place, the first choice first. Absent in
   *  reviews that suggest one replacement; empty when none was good enough. */
  versions?: EditVersion[];
  /** `versions` is empty because no writer answered for the sentence. */
  unwritten?: boolean;
  /** What only the author can settle about the sentence. */
  question?: string;
  /** The number of the paragraph in `EditSet.reading` it is part of. */
  paragraph?: number;
  /** The whole paragraph, for the author's own wording. Its only version, if
   *  any, is what their earlier draft had in its place. */
  whole?: boolean;
  /** What new wording for a whole paragraph has to keep, as the document
   *  writes it. */
  keep?: string[];
}

/** One way to put a marked sentence. */
export interface EditVersion {
  /** Its number among the versions written, which a saved choice names. */
  id: string;
  /** "cut", "trim", "say it", "join", or "finish it". */
  kind: string;
  /** Absent when it deletes the sentence. */
  text?: string;
  /** The passage it replaces when that is more than the marked sentence. */
  original?: string;
}

/** What the author put in place of one accepted edit. */
export interface EditChoice {
  edit: string;
  version?: string;
  /** The author's own wording, in place of any version. */
  text?: string;
  /** The project's LaTeX for the paragraph, when `text` was written from it. */
  source?: string;
}

/** A further place an edit changes. */
export interface EditChange {
  page?: number;
  section?: string;
  original: string;
  replacement?: string;
  span?: [number, number];
}

/** Whether a paragraph reads as AI, has no clear signs of it, is too short to
 *  judge, or got no answer. */
export type ReadVerdict = "ai" | "clear" | "short" | "unread";

export interface ReadParagraph {
  /** From 1, in document order. */
  number: number;
  /** The main section, and the nearest heading or exhibit. */
  chapter: string;
  section?: string;
  page?: number;
  /** A note, a footnote, or part of the exhibits and appendices. */
  behind?: boolean;
  footnote?: boolean;
  verdict: ReadVerdict;
  /** Most of its wording was already in the earlier draft the author gave. */
  stood?: boolean;
  /** What the reader noticed in one that reads as AI. */
  quote?: string;
  reason?: string;
  /** Whether a second reader went through the sentences of one that reads as
   *  AI. Only so many get that far. Absent when the review doesn't say. */
  checked?: boolean;
  text: string;
}

/** The document as the reader judged it. */
export interface EditReading {
  /** How the model did on passages of known origin. */
  test: {
    /** False when the model gave no answer. */
    finished: boolean;
    /** Whether its verdicts can be shown. */
    passed: boolean;
    human: number;
    human_wrong: number;
    ai: number;
    ai_missed: number;
  };
  /** Every paragraph in order; empty when the model failed the test. */
  paragraphs: ReadParagraph[];
}

/** The accepted edits of a prose-editing review. */
export interface EditSet {
  schema_version: number;
  source_step_id: string;
  source_hash: string;
  edits: DocumentEdit[];
  /** Sentences the document repeats word for word. */
  repeats?: {
    text: string;
    count: number;
    /** How many more sentences each copy goes on for. */
    following?: number;
    pages?: number[];
    /** The edit that changes a copy of it. */
    edit?: string;
  }[];
  questions?: {
    page?: number;
    section?: string;
    original: string;
    question: string;
  }[];
  /** Marks in each main section, for reviews that mark sentences. */
  sections?: { name: string; strong: number; likely: number }[];
  /** What the reader made of each paragraph. Absent in reviews from before one
   *  read them all. */
  reading?: EditReading;
  brief: {
    /** The document's title, when the review made no overview to record it. */
    title?: string;
    audience?: string;
    style?: string;
    reviewed?: string[];
    /** Text an editor did not get to. */
    not_read?: string[];
    caveats?: string[];
  };
}

export interface RunProducts {
  schema_version: number;
  primary_step_id: string;
  findings?: FindingSet | null;
  validation_dispositions?: ValidationDisposition[];
  named?: NamedRunProduct[];
  edits?: EditSet | null;
  /** Pangram's labels, from a Pangram Check. */
  pangram?: PangramReport | null;
}

export interface NamedRunProduct extends Omit<
  NamedProductSpec,
  "step" | "schema"
> {
  source_step_id: string;
  content: unknown;
}

export interface ValidationDisposition {
  finding_id: string;
  disposition: string;
  reason: string;
  merged_into?: string;
  before_hash?: string;
  after_hash?: string;
}

export interface ReportQuality {
  schema_version: number;
  status: string;
  extraction_method: string;
  input_bytes: number;
  orientation_included_bytes: number;
  orientation_omitted_bytes: number;
  recovered_pages: number;
  recovered_blocks: number;
  recovered_assets: number;
  extraction_notes?: string[];
  coverage_notes?: string[];
  completed_steps?: string[];
  failed_steps?: string[];
  skipped_steps?: string[];
  requested_capabilities?: string[];
  observed_capabilities?: string[];
  external_providers?: string[];
  schema_retry_events: number;
  verified_evidence: number;
  partially_verified_evidence: number;
  unverified_evidence: number;
  not_checkable_evidence?: number;
  manual_review_items: number;
  limitations?: string[];
  reproducibility_hash: string;
}

// Legacy types (for reading old saved reports)
export interface RefereeReport {
  pass_name: string;
  pass_label: string;
  agent: string;
  steelman: string;
  assessment: string;
  raw_text: string;
}

export interface EditorSynthesis {
  overall_assessment: string;
}

/** Mirrors runs::RunSummary — one row in the run-history list. */
export interface RunSummary {
  run_id: string;
  created: string;
  input_name: string;
  input_path: string;
  input_mode: string;
  input_interpretation?: string;
  input_identity?: InputIdentity;
  profile_id: string;
  profile_name: string;
  workflow_source?: string;
  workflow_fingerprint?: string;
  specialist_catalog_revision?: string;
  provider: string;
  status: string;
  duration_secs: number;
  input_tokens: number;
  output_tokens: number;
  cached_input_tokens: number;
  cache_write_input_tokens: number;
  model_round_trips?: number;
  tool_calls?: ToolCallCounts;
  step_count: number;
  artifact_count: number;
  failed_steps: string[];
  resumable: boolean;
  title: string;
  tags: string[];
}

export interface InputIdentity {
  review_handoff_id?: string | null;
  selection_key: string;
  content_hash: string;
  lineage_id: string;
}

/** Mirrors runs::RunsDiskUsage. Trashed runs use disk space until deleted. */
export interface RunsDiskUsage {
  count: number;
  bytes: number;
  trash_count: number;
  trash_bytes: number;
}

/** A recoverable run currently held outside History. */
export interface TrashedRun {
  run_id: string;
  deleted_at: string;
  title: string;
  input_name: string;
}

export type QueuedRunStatus =
  "queued" | "running" | "done" | "failed" | "cancelled";

/** A review that was waiting, or still reading its document, when an earlier
 * Pipeline closed. */
export interface LeftReview {
  key: string;
  title: string;
  /** Empty for a workflow that takes no document. */
  inputPath: string;
  inputInterpretation: string | null;
  profileId: string;
  profileName: string;
  queuedAt: number;
  /** The earlier review a re-run repeats. */
  runId: string | null;
  /** Ties a review started from a project to that project's document. */
  reviewHandoffId?: string | null;
  /** It had started, but had no entry in Review history yet. */
  started?: boolean;
  inputMissing: boolean;
}

/** One review in the run queue (`runs:queue`, `list_run_queue`). */
export interface QueuedRun {
  key: string;
  /** Reviews started together share this identifier. */
  batchId?: string | null;
  kind: "review" | "rerun";
  label: string;
  inputPath: string;
  profileName: string;
  status: QueuedRunStatus;
  /** Latest runtime stage kind and label while running. */
  stage: string | null;
  stageLabel: string | null;
  /** The planned schedule its progress shows. The queue keeps it, with the
   *  progress below, so a reloaded window shows the same steps and statuses. */
  plan?: ExecutionPlanStage[];
  /** Every stage the run reported, with each reviewer's status. */
  stages?: RuntimeStage[];
  passTimes?: Record<string, PassTiming>;
  reviewRouting?: ReviewRoutingSummary | null;
  /** What its model calls have used so far. */
  usage?: {
    input_tokens: number;
    output_tokens: number;
    cached_input_tokens?: number;
    cache_write_input_tokens?: number;
    model_round_trips?: number;
    tool_calls?: Partial<ToolCallCounts>;
  };
  /** Present only while PaddleOCR is reading this review’s input. */
  paddlePaused?: boolean;
  /** Why a queued review cannot start yet beyond waiting its turn. */
  waiting: string | null;
  queuedAt: number;
  startedAt: number | null;
  finishedAt: number | null;
  /** The saved run: known once its folder exists, also when it then stops. */
  runId: string | null;
  /** Stopped or failed, and Resume can continue it. */
  resumable?: boolean;
  error: string | null;
  /** Finished, but one or more steps failed. */
  partial: boolean;
  /** The full result is still held by the queue (recent runs only). */
  resultAvailable: boolean;
  resultRetained?: boolean;
}

export interface RunQueueSnapshot {
  /** Assigned under the queue lock, before asynchronous delivery. */
  sequence?: number;
  /** Reviews that may run at the same time. */
  limit: number;
  runs: QueuedRun[];
}

export interface PipelineResult {
  report: PipelineReport;
  markdown: string;
  extracted_text: string;
  /** Present when the run directory was written; keys the artifact explorer. */
  run_id?: string | null;
}

export type ExecutionStageKind =
  | "extracting"
  | "orienting"
  | "dispatching"
  | "merging"
  | "synthesizing"
  | "done";

export interface ExecutionPlanStage {
  id: string;
  kind: ExecutionStageKind;
  label: string;
  stepIds: string[];
  stepLabels?: string[];
  /** Only prepares or tidies what the steps around it use. Lists leave it out
   *  unless it fails. */
  bookkeeping?: boolean;
}
