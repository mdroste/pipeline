/**
 * Rows for the Details tab's "Time and usage by step" table and its Run
 * facts: preparation stages first, then steps grouped by how they ran, each
 * naming the model, thinking level, and provider that served it. Pure data;
 * the report-workspace components only render it.
 */
import { isUnrecordedModelLabel } from "./modelChoice";
import type {
  ProviderModelUsage,
  RunProvenance,
  StepModelUsage,
} from "./runProvenance";
import type { PipelineReport } from "./reviewTypes";

export interface UsageCounts {
  seconds?: number;
  requests?: number;
  tools?: number;
  uncached?: number;
  cached?: number;
  cacheWrite?: number;
  peak?: number;
  output?: number;
}

export interface UsageRow extends UsageCounts {
  key: string;
  label: string;
  /** Model and thinking level, such as "gpt-6.3-astra-xhigh". Empty when
   * the row called no model, as local extraction does. */
  model: string;
  /** Provider and connection, such as "ChatGPT CLI". */
  provider: string;
  longContext?: boolean;
}

export interface UsageGroup {
  id: "preparation" | "parallel" | "sequential";
  label: string;
  rows: UsageRow[];
}

export interface UsageTable {
  groups: UsageGroup[];
  /** Run-wide totals: the run's own time and the saved usage totals. */
  total: UsageCounts;
  /** Summed time of the rows that called a model. */
  modelSeconds: number;
  showCacheWrite: boolean;
}

const STAGE_PREFIX = "stage:";

/** "gpt-6.3-astra" at thinking level "xhigh" reads "gpt-6.3-astra-xhigh".
 * A provider default adds nothing. */
export function modelWithThinking(model: string, efforts: string[]): string {
  const levels = efforts.filter(
    (effort) => effort.trim() && !/\sdefault$/.test(effort),
  );
  if (!levels.length) return model;
  if (levels.length > 1 || isUnrecordedModelLabel(model))
    return `${model} · ${levels.join(", ")}`;
  return `${model}-${levels[0]}`;
}

export function providerLabel(
  row: Pick<ProviderModelUsage, "provider" | "transports">,
): string {
  return [row.provider, row.transports.join(" + ")].filter(Boolean).join(" ");
}

/** Each model the run used, once. A model the CLI chose without reporting it
 * is left out when named models exist, and flagged instead. */
export function runModels(provenance: RunProvenance): {
  lines: { model: string; provider: string }[];
  usesProviderDefault: boolean;
} {
  const named = provenance.usage.filter(
    (row) => !isUnrecordedModelLabel(row.model),
  );
  const shown = named.length ? named : provenance.usage;
  return {
    lines: shown.map((row) => ({
      model: modelWithThinking(row.model, row.efforts),
      provider: providerLabel(row),
    })),
    usesProviderDefault:
      named.length > 0 && named.length < provenance.usage.length,
  };
}

function usageRow(row: StepModelUsage, showCacheWrite: boolean): UsageRow {
  const written = showCacheWrite ? row.cache_write_input_tokens : 0;
  return {
    key: [row.step_id, row.provider, row.model].join("\u0000"),
    label: row.step_label,
    model: modelWithThinking(row.model, row.efforts),
    provider: providerLabel(row),
    seconds: row.duration_secs,
    requests: row.requests,
    tools: row.tools,
    uncached: Math.max(0, row.input_tokens - row.cached_input_tokens - written),
    cached: row.cached_input_tokens,
    cacheWrite: row.cache_write_input_tokens,
    peak: row.peak_input_tokens,
    output: row.output_tokens,
    longContext: row.long_context_api,
  };
}

function preparationRows(
  provenance: RunProvenance,
  report: PipelineReport | null | undefined,
  showCacheWrite: boolean,
): UsageRow[] {
  const called = provenance.step_usage.filter((row) =>
    row.step_id.startsWith(STAGE_PREFIX),
  );
  if (!report?.stage_usage?.length)
    return called.map((row) => usageRow(row, showCacheWrite));
  return report.stage_usage.flatMap((stage) => {
    const rows = called.filter(
      (row) => row.step_id === STAGE_PREFIX + stage.stage,
    );
    if (rows.length) return rows.map((row) => usageRow(row, showCacheWrite));
    // A stage that called no model, such as local extraction, keeps its time.
    return stage.duration_secs
      ? [
          {
            key: STAGE_PREFIX + stage.stage,
            label: stage.label || stage.stage,
            model: "",
            provider: "",
            seconds: stage.duration_secs,
          },
        ]
      : [];
  });
}

export function buildUsageTable(
  provenance: RunProvenance,
  report?: PipelineReport | null,
): UsageTable {
  const totals = provenance.totals;
  const showCacheWrite = totals.cache_write_input_tokens > 0;
  const parallel: UsageRow[] = [];
  const ordered: UsageRow[] = [];
  for (const row of provenance.step_usage) {
    if (row.step_id.startsWith(STAGE_PREFIX)) continue;
    // Saved steps without a phase ran in parallel, as the backend defaults.
    ((row.phase ?? "parallel") === "parallel" ? parallel : ordered).push(
      usageRow(row, showCacheWrite),
    );
  }
  const parallelSteps = new Set(parallel.map((row) => row.label)).size;
  const groups: UsageGroup[] = [
    {
      id: "preparation" as const,
      label: "Preparation",
      rows: preparationRows(provenance, report, showCacheWrite),
    },
    {
      id: "parallel" as const,
      label: `Ran in parallel · ${parallelSteps} ${parallelSteps === 1 ? "step" : "steps"}`,
      rows: parallel,
    },
    { id: "sequential" as const, label: "Ran in order", rows: ordered },
  ].filter((group) => group.rows.length);

  const rows = groups.flatMap((group) => group.rows);
  const sum = (pick: (row: UsageRow) => number | undefined) =>
    rows.reduce((total, row) => total + (pick(row) ?? 0), 0);
  const peak = Math.max(0, ...rows.map((row) => row.peak ?? 0));
  const written = showCacheWrite ? totals.cache_write_input_tokens : 0;
  return {
    groups,
    total: {
      seconds: provenance.duration_secs ?? undefined,
      requests: sum((row) => row.requests) || undefined,
      tools: sum((row) => row.tools) || undefined,
      uncached: Math.max(
        0,
        totals.input_tokens - totals.cached_input_tokens - written,
      ),
      cached: totals.cached_input_tokens,
      cacheWrite: totals.cache_write_input_tokens,
      peak: peak || undefined,
      output: totals.output_tokens,
    },
    modelSeconds: sum((row) => (row.model ? row.seconds : 0)),
    showCacheWrite,
  };
}

/** Three significant digits: 1_141_904 → "1.14M", 142_944 → "143k". */
export function compactCount(value: number): string {
  if (Math.abs(value) < 1_000) return String(Math.round(value));
  for (const [unit, size] of [
    ["k", 1e3],
    ["M", 1e6],
    ["B", 1e9],
  ] as const) {
    const scaled = Number((value / size).toPrecision(3));
    if (Math.abs(scaled) < 1_000 || unit === "B") return `${scaled}${unit}`;
  }
  return String(value);
}

/** Elapsed time as m:ss, or h:mm:ss past an hour, as in the Run log. */
export function clock(seconds: number): string {
  const total = Math.max(0, Math.round(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = String(total % 60).padStart(2, "0");
  return hours
    ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}`
    : `${minutes}:${rest}`;
}
