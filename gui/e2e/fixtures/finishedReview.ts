// Development-only data for the full-app fixture: the Review history list and
// one complete finished Paper Review of the sample manuscript, with its
// structured report, manifest, report.md and saved files. Shapes follow the
// Review run store; statuses use the stored values (done, partial).
import type {
  Finding,
  PipelineReport,
  RunSummary,
  StepOutput,
} from "../../src/lib/reviewTypes";
import type {
  ArtifactContent,
  ArtifactEntry,
  RunManifest,
} from "../../src/lib/artifactTypes";

export const FINISHED_RUN_ID = "run-2026-09-28-a";
const PAPER_REVIEW = { profile_id: "auto-paper-review", profile_name: "Paper Review" };
const INPUT_PATH = "/Users/mike/Papers/minwage/minwage_draft_v7.pdf";

export const reviewRuns: RunSummary[] = [
  {
    run_id: FINISHED_RUN_ID, created: "2026-09-28T21:14:00Z", input_name: "minwage_draft_v7.pdf",
    input_path: INPUT_PATH, input_mode: "document", ...PAPER_REVIEW, provider: "claude",
    status: "done", duration_secs: 1841, input_tokens: 412_000, output_tokens: 58_200,
    cached_input_tokens: 156_000, cache_write_input_tokens: 61_000, step_count: 4, artifact_count: 7,
    failed_steps: [], resumable: false, title: "Minimum wage draft v7 — full review", tags: ["minwage", "revision"],
  },
  {
    run_id: "run-2026-09-27-b", created: "2026-09-27T16:03:00Z", input_name: "minwage_draft_v6.pdf",
    input_path: "/Users/mike/Papers/minwage/minwage_draft_v6.pdf", input_mode: "document",
    ...PAPER_REVIEW, provider: "codex",
    status: "done", duration_secs: 2210, input_tokens: 388_000, output_tokens: 61_900,
    cached_input_tokens: 0, cache_write_input_tokens: 0, step_count: 12, artifact_count: 17,
    failed_steps: [], resumable: false, title: "Minimum wage draft v6", tags: ["minwage"],
  },
  {
    run_id: "run-2026-09-25-c", created: "2026-09-25T09:41:00Z", input_name: "replication_pkg",
    input_path: "/Users/mike/Papers/minwage/replication", input_mode: "folder",
    profile_id: "replication_audit", profile_name: "Replication package audit", provider: "claude",
    status: "partial", duration_secs: 3105, input_tokens: 96_000, output_tokens: 22_400,
    cached_input_tokens: 12_000, cache_write_input_tokens: 9_000, step_count: 7, artifact_count: 9,
    failed_steps: ["stata_rerun"], resumable: true, title: "Replication audit — county panel", tags: ["minwage"],
  },
];

const finding = (
  id: string, title: string, priority: string, category: string, body: string,
  page: number, quote: string, reviewers: string[],
): Finding => ({
  rank: Number(id.slice(1)), id, title, priority, category, body, sources: reviewers, reviewer_ids: reviewers,
  evidence: [{ evidence_type: "quote", verification_status: "verified", page, quote }],
});
const findings: Finding[] = [
  finding("f1", "Pre-trend widening two quarters before treatment", "high", "Identification",
    "The event-study leads are jointly insignificant, but the confidence bands widen two quarters before treatment. Section 5.2 calls the pre-period flat, which overstates the evidence for no anticipation. Report the joint test and show the leads with uniform bands.",
    14, "the leads are jointly insignificant", ["causal_identification"]),
  finding("f2", "Spillovers across border pairs are not bounded", "high", "Identification",
    "Commuting across the state line would attenuate the estimate, and the paper says so, but it never bounds the size of the bias. Dropping pairs with heavy cross-border commuting would show how much it matters.",
    9, "spillovers would bias the estimate toward zero", ["causal_identification", "auto_consistency"]),
  finding("f3", "Table 4 uses a smaller sample than Table 2", "medium", "Data",
    "Table 2 reports 1,204 county pairs and Table 4 reports 1,131. The text does not say which pairs drop out or why.",
    17, "1,131 county pairs", ["auto_consistency"]),
  finding("f4", "The headline elasticity mixes teen and adult employment", "medium", "Interpretation",
    "The abstract quotes an elasticity for all restaurant workers, while the comparison literature uses teen employment. Report both, or compare like with like.",
    2, "an employment elasticity of -0.04", ["auto_consistency"]),
];
const reviewers: [string, string][] = [
  ["auto_consistency", "Claims & Consistency"],
  ["causal_identification", "Method — Causal Identification"],
];
const comments = findings.map((f, i) => `**#${i + 1}. ${f.title}**\n\n${f.body}`).join("\n\n");
const step = (id: string, label: string, phase: string, seconds: number, input: number, output: number, raw: string): StepOutput => ({
  step_id: id, step_label: label, phase, agent: "claude", provider: "claude", model: "claude-opus-5", raw_text: raw,
  duration_secs: seconds, input_tokens: input, output_tokens: output, cached_input_tokens: Math.round(input * 0.4), cache_write_input_tokens: 0,
});
const steps = [
  step("auto_consistency", "Claims & Consistency", "parallel", 512, 121_000, 14_800, comments),
  step("causal_identification", "Method — Causal Identification", "parallel", 598, 131_000, 17_600, comments),
  step("auto_synthesis", "Check Related Comments", "sequential", 431, 118_000, 15_900, comments),
  step("auto_validate", "Rank Findings", "sequential", 300, 42_000, 9_900, comments),
];

export const finishedReport: PipelineReport = {
  orientation: {
    metadata: { title: "Minimum wages and county-pair employment", authors: ["Michael Droste"], date: "2026-09", paper_type: "empirical", page_count: 38, has_appendix: true, has_online_appendix: false },
    sections: [
      { number: "1", title: "Introduction", page_start: 1, page_end: 4 },
      { number: "5", title: "Results", page_start: 12, page_end: 21 },
    ],
    formal_results: [], notation: [], key_references: ["Dube, Lester, and Reich (2010)"], extraction_quality_notes: [],
    tables_figures: [{ kind: "table", number: "4", page: 17, caption_summary: "Event-study estimates.", what_it_shows: "Leads and lags around minimum wage increases." }],
    stated_contribution: "Estimates employment effects of minimum wages from contiguous county pairs across state borders.",
  },
  step_outputs: steps,
  failed_steps: [],
  products: {
    schema_version: 1,
    primary_step_id: "auto_validate",
    findings: {
      schema_version: 1, source_step_id: "auto_validate", source_step_label: "Rank Findings", findings,
      paper_review: {
        priorities: ["f1", "f2"],
        topics: findings.map((f) => ({ finding_id: f.id, topic: f.category ?? "", short_title: f.title })),
        comments: reviewers.flatMap(([reviewer]) =>
          findings.filter((f) => f.reviewer_ids?.includes(reviewer)).map((f, i) => ({
            reviewer, comment_id: `${reviewer}:${i + 1}`, title: f.title, disposition: "included" as const,
            reason: "The report addresses this comment in the linked finding.", finding_ids: [f.id],
          })),
        ),
      },
    },
  },
  quality: {
    schema_version: 1, status: "done", extraction_method: "paddleocr-vl-full", input_bytes: 96_400,
    orientation_included_bytes: 96_400, orientation_omitted_bytes: 0, recovered_pages: 38, recovered_blocks: 412, recovered_assets: 9,
    completed_steps: steps.map((s) => s.step_id), failed_steps: [], skipped_steps: [], schema_retry_events: 0,
    verified_evidence: findings.length, partially_verified_evidence: 0, unverified_evidence: 0, not_checkable_evidence: 0,
    manual_review_items: 0, limitations: [], reproducibility_hash: "fixture-minwage-v7",
  },
  report_date: "2026-09-28",
  paper_hash: "a1b2c3d4e5f60718",
};

const markdown = `# Referee Report

<!-- PIPELINE RUN DETAILS START -->
**Review subject**: Minimum wages and county-pair employment
**Authors**: Michael Droste
**Type**: empirical · **Reviewed**: 2026-09-28
**LLM**: claude · **Model**: claude-opus-5 · **Generated in**: 30m 41s
*Report generated by Pipeline*

<!-- PIPELINE RUN DETAILS END -->

## Summary

The paper compares contiguous counties across state borders to estimate the employment effect of minimum wages. The design is credible, but the no-anticipation claim and the treatment of spillovers need more support.

## Comments

${comments}
`;
const documentText = "Minimum wages and county-pair employment\n\nWe compare adjacent counties across state borders to estimate employment effects.";
const files: [ArtifactEntry, string][] = [
  [{ rel_path: "report.md", label: "Report", kind: "markdown", bytes: 0, sha256: "fixture", group: "report" }, markdown],
  [{ rel_path: "findings.json", label: "Findings", kind: "json", bytes: 0, sha256: "fixture", group: "product" }, JSON.stringify(finishedReport.products?.findings, null, 2)],
  [{ rel_path: "context/document.md", label: "Readable document", kind: "markdown", bytes: 0, sha256: "fixture", group: "document" }, documentText],
  ...steps.map((s, i): [ArtifactEntry, string] => [
    { rel_path: `artifacts/${String(i + 1).padStart(2, "0")}_${s.step_id}.md`, label: s.step_label, kind: "markdown", bytes: 0, sha256: "fixture", group: "step" },
    s.raw_text,
  ]),
];
for (const [entry, text] of files) entry.bytes = new TextEncoder().encode(text).length;

const only = (runId: string) => {
  if (runId !== FINISHED_RUN_ID)
    throw new Error("This sample keeps the full report of minwage_draft_v7.pdf only.");
};
const summary = reviewRuns[0];
const manifest: RunManifest = {
  run_id: FINISHED_RUN_ID, created: summary.created, input_path: INPUT_PATH, input_mode: "document",
  ...PAPER_REVIEW, provider: "claude", status: "done", duration_secs: summary.duration_secs, title: summary.title,
  usage: { input_tokens: summary.input_tokens, output_tokens: summary.output_tokens, cached_input_tokens: summary.cached_input_tokens, cache_write_input_tokens: summary.cache_write_input_tokens },
  artifacts: files.map(([entry]) => entry),
};

/** Commands that read the finished report; other runs report it missing. */
export const finishedReviewCommands = {
  get_run_report: ({ runId }: { runId: string }) => (only(runId), finishedReport),
  get_run_manifest: ({ runId }: { runId: string }) => (only(runId), manifest),
  read_artifact: ({ runId, relPath }: { runId: string; relPath: string }): ArtifactContent => {
    only(runId);
    const file = files.find(([entry]) => entry.rel_path === relPath);
    if (!file) throw new Error(`No saved file named ${relPath}.`);
    const [entry, text] = file;
    return { kind: entry.kind, bytes: entry.bytes, text, base64: null, truncated: false, abs_path: `/fixtures/${relPath}` };
  },
  read_full_report: ({ runId }: { runId: string }) => (only(runId), markdown),
  get_annotations: "{}",
  save_annotations: null,
  runs_disk_usage: { count: reviewRuns.length, bytes: 1_400_000_000, trash_count: 0, trash_bytes: 0 },
};
