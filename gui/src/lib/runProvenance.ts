import { reviewStepLabel } from "./autoReview";
import { PROVIDER_LABELS, type Provider } from "./providers";
import {
  isUnrecordedModelLabel,
  recordedEffortLabel,
  recordedModelLabel,
} from "./modelChoice";
import { isPaperOrientation } from "./reviewOrientation";
import type {
  PipelineReport,
  RunSummary,
  StepCallRecord,
  StepOutput,
} from "./reviewTypes";

export interface UsageTotals {
  input_tokens: number;
  output_tokens: number;
  cached_input_tokens: number;
  cache_write_input_tokens: number;
}

export interface ProviderModelUsage extends UsageTotals {
  provider: string;
  model: string;
  transports: string[];
  efforts: string[];
}

export interface StepModelUsage extends ProviderModelUsage {
  peak_input_tokens?: number;
  requests?: number;
  tools?: number;
  long_context_api?: boolean;
  /** Seconds this row's calls took: the step's own wall-clock time when all
   * of its calls share this row, else the sum of this row's call times. */
  duration_secs?: number;
  /** The step's phase ("parallel", "sequential"), or the preparation stage
   * kind ("extracting", "orienting") for a stage row. */
  phase?: string;
  step_id: string;
  step_label: string;
}

export interface ProvenanceManifest {
  run_id: string;
  created?: string;
  input_path?: string;
  profile_id?: string;
  profile_name?: string;
  provider?: string;
  status?: string;
  duration_secs?: number;
  title?: string;
  usage?: Partial<UsageTotals>;
}

export interface RunProvenance {
  subject: string;
  authors: string[];
  workflow: string;
  /** When the run began. Manifests record no finish time. */
  started: string;
  duration_secs: number | null;
  run_id: string;
  status: string;
  usage: ProviderModelUsage[];
  step_usage: StepModelUsage[];
  totals: UsageTotals;
  usage_matches_total: boolean;
  provider_summary: string;
  model_summary: string;
}

const ZERO_USAGE: UsageTotals = {
  input_tokens: 0,
  output_tokens: 0,
  cached_input_tokens: 0,
  cache_write_input_tokens: 0,
};

function count(value: number | undefined): number {
  return Number.isFinite(value) && value! > 0 ? Math.round(value!) : 0;
}

function addUsage(target: UsageTotals, source: Partial<UsageTotals>) {
  target.input_tokens += count(source.input_tokens);
  target.output_tokens += count(source.output_tokens);
  target.cached_input_tokens += count(source.cached_input_tokens);
  target.cache_write_input_tokens += count(source.cache_write_input_tokens);
}

function hasUsage(usage: UsageTotals): boolean {
  return Object.values(usage).some((value) => value > 0);
}

function displayProvider(value: string): string {
  const normalized = value.trim();
  if (!normalized) return "Default";
  const family = PROVIDER_LABELS[normalized.toLowerCase() as Provider];
  if (family) return family;
  if (normalized.toLowerCase() === "openai") return "OpenAI";
  return normalized[0].toUpperCase() + normalized.slice(1);
}

/** Usage rows in run order: model calls made before the steps, by stage, then
 * the steps that ran, then the calls of steps that failed. Steps skipped by a
 * condition made no call and add no row. Stage and failure rows exist only in
 * usage summaries, never in report content. The last two Paper Review steps
 * take the names the preview and progress views show. */
function usageRows(report: PipelineReport): StepOutput[] {
  const stages = (report.stage_usage ?? [])
    .filter((stage) => stage.calls?.length)
    .map((stage) => ({
      step_id: `stage:${stage.stage}`,
      step_label: stage.label || stage.stage,
      phase: stage.stage,
      agent: "",
      raw_text: "",
      duration_secs: stage.duration_secs,
      calls: stage.calls,
    }));
  const steps = (report.step_outputs ?? [])
    .filter((step) => !step.skipped)
    .map((step) => ({
      ...step,
      step_label: reviewStepLabel(step.step_id, step.step_label),
    }));
  const failed = (report.failed_steps ?? [])
    .filter((failure) => failure.calls?.length)
    .map((failure) => ({
      step_id: failure.step_id,
      step_label: `${reviewStepLabel(failure.step_id, failure.step_label || failure.step_id)} (failed)`,
      phase: failure.phase || "sequential",
      agent: "",
      raw_text: "",
      calls: failure.calls,
    }));
  return [...stages, ...steps, ...failed];
}

/** A Pipeline check runs on this computer: it records Pipeline as its
 * provider and makes no model call, so it names no model. */
function isLocalCheck(step: StepOutput): boolean {
  return (
    !step.calls?.length &&
    (step.provider || step.agent || "").trim().toLowerCase() === "pipeline"
  );
}

/** Whether Pipeline's own checks did all the work. */
function calledNoModel(report: PipelineReport): boolean {
  const ran = (report.step_outputs ?? []).filter((step) => !step.skipped);
  return (
    ran.length > 0 &&
    ran.every(isLocalCheck) &&
    (report.stage_usage ?? []).every((stage) => !stage.calls?.length)
  );
}

function usageIdentity(
  step: StepOutput,
  call?: StepCallRecord,
): { provider: string; model: string; transport: string; effort: string } {
  const provider =
    call?.provider?.trim() ||
    call?.agent?.trim() ||
    step.provider?.trim() ||
    step.agent?.trim() ||
    "default";
  const transport =
    call?.model_transport?.trim() || step.model_transport?.trim() || "";
  return {
    provider: displayProvider(provider),
    // Never a bare "Automatic" or "Provider default": name the model, or who
    // chose it when the run could not record it.
    model: recordedModelLabel(
      provider,
      transport,
      call?.model?.trim() || step.model?.trim(),
      call?.model_basis,
    ),
    transport,
    // Only per-call records store effort; older step totals never did.
    effort: call ? recordedEffortLabel(provider, transport, call.effort) : "",
  };
}

/**
 * Attribute saved token records to provider/model pairs. Per-call records are
 * authoritative when present because merged multi-agent outputs contain calls
 * from every source provider as well as the merge provider.
 */
export function aggregateProviderModelUsage(
  report: PipelineReport,
): ProviderModelUsage[] {
  const groups = new Map<
    string,
    ProviderModelUsage & { transportSet: Set<string>; effortSet: Set<string> }
  >();

  for (const step of usageRows(report)) {
    if (isLocalCheck(step)) continue;
    const records: Array<StepCallRecord | undefined> = step.calls?.length
      ? step.calls
      : [undefined];
    for (const call of records) {
      const identity = usageIdentity(step, call);
      const key = `${identity.provider.toLocaleLowerCase()}\u0000${identity.model.toLocaleLowerCase()}`;
      let group = groups.get(key);
      if (!group) {
        group = {
          provider: identity.provider,
          model: identity.model,
          transports: [],
          efforts: [],
          transportSet: new Set<string>(),
          effortSet: new Set<string>(),
          ...ZERO_USAGE,
        };
        groups.set(key, group);
      }
      addUsage(group, call ?? step);
      if (identity.transport)
        group.transportSet.add(identity.transport.toUpperCase());
      if (identity.effort) group.effortSet.add(identity.effort);
    }
  }

  return Array.from(groups.values()).map(
    ({ transportSet, effortSet, ...group }) => ({
      ...group,
      transports: Array.from(transportSet),
      efforts: Array.from(effortSet),
    }),
  );
}

/**
 * Attribute token records to each saved step and provider/model pair. This is
 * intentionally separate from the run-wide provider/model aggregation: the
 * latter remains useful for compact summaries, while this preserves the step
 * boundary needed by the provenance table.
 */
export function aggregateStepModelUsage(
  report: PipelineReport,
): StepModelUsage[] {
  const groups = new Map<
    string,
    StepModelUsage & { transportSet: Set<string>; effortSet: Set<string> }
  >();

  for (const step of usageRows(report)) {
    const records: Array<StepCallRecord | undefined> = step.calls?.length
      ? step.calls
      : [undefined];
    // Seconds per row for this step, added to the rows once all calls are seen.
    const seconds = new Map<string, number>();
    const local = isLocalCheck(step);
    for (const call of records) {
      // A local check keeps its time but names no model or provider.
      const identity = local
        ? { provider: "", model: "", transport: "", effort: "" }
        : usageIdentity(step, call);
      const key = [
        step.step_id.toLocaleLowerCase(),
        identity.provider.toLocaleLowerCase(),
        identity.model.toLocaleLowerCase(),
      ].join("\u0000");
      seconds.set(
        key,
        (seconds.get(key) ?? 0) + count((call ?? step).duration_secs),
      );
      let group = groups.get(key);
      if (!group) {
        group = {
          step_id: step.step_id,
          step_label: step.step_label || step.step_id,
          phase: step.phase,
          provider: identity.provider,
          model: identity.model,
          transports: [],
          efforts: [],
          transportSet: new Set<string>(),
          effortSet: new Set<string>(),
          ...ZERO_USAGE,
        };
        groups.set(key, group);
      }
      const requests = count((call ?? step).model_round_trips);
      const tools = Object.values(
        (call ?? step).tool_calls ?? {},
      ).reduce<number>(
        (total, n) => total + count(typeof n === "number" ? n : 0),
        0,
      );
      if (requests) group.requests = (group.requests ?? 0) + requests;
      if (tools) group.tools = (group.tools ?? 0) + tools;
      const peak = count(call?.peak_input_tokens);
      if (peak) {
        group.peak_input_tokens = Math.max(group.peak_input_tokens ?? 0, peak);
        // Keep routing and model tied to the same call, even in mixed groups.
        if (
          peak > 272_000 &&
          identity.transport.toLowerCase() === "api" &&
          ["codex", "openai"].includes(
            (call?.provider || step.provider || "").toLowerCase(),
          ) &&
          (call?.model || step.model) === "gpt-6.3-astra"
        ) {
          group.long_context_api = true;
        }
      }
      addUsage(group, call ?? step);
      if (identity.transport)
        group.transportSet.add(identity.transport.toUpperCase());
      if (identity.effort) group.effortSet.add(identity.effort);
    }
    // A step whose calls all share one row takes the step's wall-clock time,
    // which includes waits between calls and never double-counts overlap.
    const wall = count(step.duration_secs);
    for (const [key, secs] of seconds) {
      const group = groups.get(key);
      if (!group) continue;
      const own = seconds.size === 1 && wall ? wall : secs;
      if (own) group.duration_secs = (group.duration_secs ?? 0) + own;
    }
  }

  return Array.from(groups.values()).map(
    ({ transportSet, effortSet, ...group }) => ({
      ...group,
      transports: Array.from(transportSet),
      efforts: Array.from(effortSet),
    }),
  );
}

function totalsForRows(rows: ProviderModelUsage[]): UsageTotals {
  const totals = { ...ZERO_USAGE };
  for (const row of rows) addUsage(totals, row);
  return totals;
}

function authoritativeTotals(
  summary?: RunSummary | null,
  manifest?: ProvenanceManifest | null,
): UsageTotals | null {
  if (summary) {
    const totals = {
      input_tokens: count(summary.input_tokens),
      output_tokens: count(summary.output_tokens),
      cached_input_tokens: count(summary.cached_input_tokens),
      cache_write_input_tokens: count(summary.cache_write_input_tokens),
    };
    if (hasUsage(totals)) return totals;
  }
  if (manifest?.usage) {
    const totals = { ...ZERO_USAGE };
    addUsage(totals, manifest.usage);
    if (hasUsage(totals)) return totals;
  }
  return null;
}

function sameUsage(left: UsageTotals, right: UsageTotals): boolean {
  return (
    left.input_tokens === right.input_tokens &&
    left.output_tokens === right.output_tokens &&
    left.cached_input_tokens === right.cached_input_tokens &&
    left.cache_write_input_tokens === right.cache_write_input_tokens
  );
}

function unique(values: string[]): string[] {
  return Array.from(new Set(values.filter(Boolean)));
}

export function buildRunProvenance({
  report,
  summary,
  manifest,
  runId,
  durationSecs,
}: {
  report: PipelineReport;
  summary?: RunSummary | null;
  manifest?: ProvenanceManifest | null;
  runId?: string | null;
  durationSecs?: number | null;
}): RunProvenance {
  const paper = isPaperOrientation(report.orientation)
    ? report.orientation
    : null;
  const usage = aggregateProviderModelUsage(report);
  const stepUsage = aggregateStepModelUsage(report);
  const attributedTotals = totalsForRows(usage);
  const totals = authoritativeTotals(summary, manifest) ?? attributedTotals;
  const fallbackProvider = summary?.provider || manifest?.provider || "Default";
  const providers = unique(
    usage.length
      ? usage.map((row) => row.provider)
      : [displayProvider(fallbackProvider)],
  );
  const models = unique(usage.map((row) => row.model));
  const resolvedDuration =
    summary?.duration_secs || manifest?.duration_secs || durationSecs || null;

  // A paper-shaped survey may still omit metadata entirely (schema-less
  // profiles validate it only as a JSON object), so every sub-field access
  // must be guarded — one missing field must not crash the report view.
  return {
    subject:
      paper?.metadata?.title?.trim() ||
      summary?.title?.trim() ||
      manifest?.title?.trim() ||
      summary?.input_name?.trim() ||
      manifest?.input_path?.split(/[\\/]/).pop() ||
      "Pipeline report",
    authors: Array.isArray(paper?.metadata?.authors)
      ? paper.metadata.authors.filter(Boolean)
      : [],
    workflow:
      summary?.profile_name ||
      manifest?.profile_name ||
      summary?.profile_id ||
      manifest?.profile_id ||
      "Current review",
    started: summary?.created || manifest?.created || report.report_date || "",
    duration_secs:
      resolvedDuration &&
      Number.isFinite(resolvedDuration) &&
      resolvedDuration > 0
        ? resolvedDuration
        : null,
    run_id:
      runId || summary?.run_id || manifest?.run_id || report.paper_hash || "",
    status:
      summary?.status ||
      manifest?.status ||
      (report.failed_steps?.length ? "partial" : "done"),
    usage,
    step_usage: stepUsage,
    totals,
    usage_matches_total: sameUsage(attributedTotals, totals),
    provider_summary: providers.join(", ") || "Default",
    // Pangram read the text, so its version stands where a model's name does.
    model_summary:
      (report.products?.pangram &&
        `Pangram ${report.products.pangram.version}`.trim()) ||
      models.join(", ") ||
      (calledNoModel(report) ? "No model" : "Not recorded"),
  };
}

/**
 * Split the model summary for display. A CLI call that chose its own model and
 * did not report it has no model name, so it reads as a note beside named
 * models instead of as another entry in the list.
 */
export function namedModelSummary(provenance: RunProvenance): {
  models: string;
  usesProviderDefault: boolean;
} {
  const models = unique(provenance.usage.map((row) => row.model));
  const named = models.filter((model) => !isUnrecordedModelLabel(model));
  if (!named.length || named.length === models.length) {
    return {
      models: provenance.model_summary,
      usesProviderDefault: false,
    };
  }
  return { models: named.join(", "), usesProviderDefault: true };
}

export function formatRunDuration(seconds?: number | null): string {
  if (!seconds || seconds <= 0 || !Number.isFinite(seconds)) return "—";
  const roundedSeconds = Math.round(seconds);
  const minutes = Math.floor(roundedSeconds / 60);
  const remainder = roundedSeconds % 60;
  return minutes ? `${minutes}m ${remainder}s` : `${remainder}s`;
}

export function formatRunDate(value?: string | null): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

export function formatTokens(value: number): string {
  return count(value).toLocaleString();
}

function escapeMarkdown(value: string): string {
  return value
    .replace(/\\/g, "\\\\")
    .replace(/([|*_`])/g, "\\$1")
    .replace(/\s*\n\s*/g, " ")
    .trim();
}

function modelUsageLabel(row: ProviderModelUsage): string {
  const transport = row.transports.length
    ? ` (${row.transports.join(" + ")})`
    : "";
  const effort = row.efforts.length ? row.efforts.join(" + ") : "not recorded";
  return `${row.provider}${transport} / ${row.model} / effort ${effort}`;
}

function tokenSummary(provenance: RunProvenance): string {
  const parts = [
    `${formatTokens(provenance.totals.input_tokens)} input`,
    `${formatTokens(provenance.totals.output_tokens)} output`,
    `${formatTokens(provenance.totals.cached_input_tokens)} cached`,
  ];
  if (provenance.totals.cache_write_input_tokens > 0) {
    parts.push(
      `${formatTokens(provenance.totals.cache_write_input_tokens)} cache write`,
    );
  }
  return parts.join(" · ");
}

/** Build the compact provenance block prepended to the PDF export. */
export function provenanceMarkdown(provenance: RunProvenance): string {
  const modelSummary = provenance.usage.length
    ? provenance.usage.map(modelUsageLabel).join("; ")
    : `${provenance.provider_summary} / ${provenance.model_summary} / effort not recorded`;
  return [
    "# Pipeline",
    "",
    `**Document:** ${escapeMarkdown(provenance.subject)}`,
    "",
    `**Review:** ${escapeMarkdown(provenance.workflow)}`,
    "",
    `**Token usage:** ${escapeMarkdown(tokenSummary(provenance))}`,
    "",
    `**Models / providers:** ${escapeMarkdown(modelSummary)}`,
  ].join("\n");
}
