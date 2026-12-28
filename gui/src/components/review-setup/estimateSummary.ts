/**
 * Plain-language summaries of a prepared review plan for New review's summary
 * bar and the Review details sheet. They only present what the host computed
 * (the usage estimate, providers, notices); none of them changes how the
 * estimate is calculated.
 */
import type { ExecutionPlanEnvelope } from "../../lib/appRunPreparation";
import { PROVIDER_LABELS, type Provider } from "../../lib/providers";
import type { RosterEntry } from "../../lib/reviewModelTypes";
import { matchingColumns, type ColumnAliases } from "./modelColumns";
import {
  formatDuration,
  formatTokens,
  formatUsd,
  limitSummary,
  type UsageEstimate,
} from "../../lib/usageEstimate";

export function range(
  low: number,
  high: number,
  format: (value: number) => string = String,
): string {
  return low === high ? format(low) : `${format(low)}–${format(high)}`;
}

function joinWords(words: string[]): string {
  if (words.length <= 1) return words[0] ?? "";
  return `${words.slice(0, -1).join(", ")} and ${words[words.length - 1]}`;
}

function providerName(provider: string): string {
  return PROVIDER_LABELS[provider as Provider] ?? provider.replaceAll("_", " ");
}

/** "ChatGPT, Claude and Gemini", for the providers a review sends to. */
export function providerNames(providers: string[]): string {
  return joinWords([...new Set(providers.map(providerName))]);
}

/** Whether the estimate has a usable list-price range. */
export function hasApiCost(estimate: UsageEstimate): boolean {
  return (
    estimate.apiCostLow != null &&
    estimate.apiCostHigh != null &&
    (estimate.unpricedCalls === 0 || estimate.apiCostHigh > 0)
  );
}

/** "your ChatGPT plan", from the account (subscription) models a run calls. */
export function subscriptionPlans(roster?: RosterEntry[]): string {
  const names = [
    ...new Set(
      (roster ?? [])
        .filter((entry) => entry.stage !== "fallback")
        .filter((entry) => entry.transport !== "api" && entry.provider)
        .filter((entry) => entry.provider !== "local")
        .map((entry) => providerName(entry.provider)),
    ),
  ];
  if (names.length === 0) return "your plan";
  return `your ${joinWords(names)} ${names.length === 1 ? "plan" : "plans"}`;
}

/** The figure a researcher decides on: calls, then cost or whose plan. */
export function estimateHeadline(
  estimate: UsageEstimate,
  roster?: RosterEntry[],
  { perDocument = false }: { perDocument?: boolean } = {},
): string {
  if (estimate.callsHigh === 0) return "No model calls";
  const calls = `About ${range(estimate.callsLow, estimate.callsHigh)} model ${
    estimate.callsHigh === 1 ? "call" : "calls"
  }${perDocument ? " per document" : ""}`;
  const parts = [calls];
  const priced = hasApiCost(estimate);
  if (priced)
    parts.push(
      `${range(estimate.apiCostLow!, estimate.apiCostHigh!, formatUsd)} at API list price`,
    );
  if (estimate.subscriptionCallsHigh > 0)
    parts.push(
      `${priced ? "some calls count" : "counts"} toward ${subscriptionPlans(roster)}`,
    );
  if (estimate.localSecondsHigh != null)
    parts.push(
      `about ${formatDuration(estimate.localSecondsLow ?? 0, estimate.localSecondsHigh)} on your local model`,
    );
  else if (
    !priced &&
    estimate.localCallsHigh &&
    estimate.subscriptionCallsHigh === 0
  )
    parts.push("runs on your local model");
  return parts.join(" · ");
}

function mostlyCached(estimate: UsageEstimate): boolean {
  return estimate.cachedInputTokensHigh * 2 > estimate.inputTokensHigh;
}

/** One line of tokens under the headline. */
export function tokenLine(estimate: UsageEstimate): string {
  return `${range(estimate.inputTokensLow, estimate.inputTokensHigh, formatTokens)} tokens in${
    mostlyCached(estimate) ? ", most of it cached" : ""
  } · ${range(estimate.outputTokensLow, estimate.outputTokensHigh, formatTokens)} out`;
}

/** The caveats behind "How this is estimated", one sentence each. */
export function estimateCaveats(estimate: UsageEstimate): string[] {
  const notes = [
    "Retries, how much each reviewer reads, and the specialists chosen change actual use.",
  ];
  if (mostlyCached(estimate))
    notes.push(
      "Reviewers that read the document or search the web send it again with each request.",
    );
  if (estimate.subscriptionCallsHigh > 0)
    notes.push(
      "Subscription calls count against your plan's limits and are not billed per token.",
    );
  if (estimate.localCallsHigh)
    notes.push(
      estimate.localSecondsHigh != null
        ? `Up to ${estimate.localCallsHigh} calls use your local model, one at a time. The time comes from its last replies on this computer.`
        : `Up to ${estimate.localCallsHigh} calls use your local model, one at a time. Pipeline can estimate the time once it has used the model.`,
    );
  if (estimate.unpricedCalls > 0)
    notes.push(
      `${estimate.unpricedCalls} API ${
        estimate.unpricedCalls === 1 ? "call has" : "calls have"
      } no bounded price estimate, including native API calls whose internal usage can't be predicted.`,
    );
  return notes;
}

/** A cost limit stops unpriced API calls before they start. */
export function unpricedStopped(estimate: UsageEstimate): boolean {
  return estimate.unpricedCalls > 0 && estimate.maxCostUsd != null;
}

export function overLimit(estimate: UsageEstimate): boolean {
  return estimate.exceedsCostLimit || estimate.exceedsCallLimit;
}

/** Why a prepared start should be confirmed in Review details first. An empty
 *  list starts the review directly from the summary bar. */
export function confirmationReasons(plans: ExecutionPlanEnvelope[]): string[] {
  const reasons = new Set<string>();
  for (const plan of plans) {
    const estimate = plan.usageEstimate;
    if (estimate && overLimit(estimate))
      reasons.add(
        "This estimate may exceed your limit. At the limit, Pipeline skips steps that have not started and saves completed results as a partial report.",
      );
    if (
      estimate?.exceedsCallLimit &&
      estimate.maxCalls &&
      (estimate.requestsHigh ?? 0) > estimate.callsHigh
    )
      reasons.add(
        `On an API or local connection, a reviewer sends a request each time it reads or searches, and each one counts toward your limit of ${estimate.maxCalls} model calls. This review may send up to ${estimate.requestsHigh}.`,
      );
    if (estimate && unpricedStopped(estimate))
      reasons.add(
        "Your cost limit will stop unpriced API calls before they start.",
      );
    for (const notice of plan.inputNotices ?? []) reasons.add(notice);
  }
  return [...reasons];
}

/** "Document", "LaTeX project", and so on, for an input interpretation. */
export function inputKindLabel(interpretation: string): string {
  switch (interpretation) {
    case "document":
      return "Document";
    case "latex_project":
      return "LaTeX project";
    case "source_tree":
    case "folder":
      return "Source folder";
    case "batch":
      return "Several documents";
    case "none":
      return "No document";
    default: {
      const words = interpretation.replaceAll("_", " ").trim();
      return words ? words.charAt(0).toUpperCase() + words.slice(1) : "Input";
    }
  }
}

/** "$5.00 · 60 minutes", or null without limits. */
export function planLimits(plan: ExecutionPlanEnvelope): string | null {
  return plan.usageEstimate ? limitSummary(plan.usageEstimate) : null;
}

/** "ChatGPT gpt-5.2 (high)", the models a prepared plan calls. */
export function modelSummary(
  roster?: RosterEntry[],
  columnAliases?: ColumnAliases,
): string | null {
  const calls = (roster ?? []).filter((entry) => entry.stage !== "fallback");
  if (!calls.length) return null;
  const models = [
    ...new Set(
      calls.flatMap((entry) => {
        const columns = matchingColumns(entry, columnAliases);
        if (columns.length) return columns;
        const name = providerName(entry.provider);
        const model =
          entry.model.mode === "pinned" && entry.model.model
            ? ` ${entry.model.model}`
            : "";
        const effort = entry.effort ? ` (${entry.effort})` : "";
        return `${name}${model}${effort}`;
      }),
    ),
  ];
  return models.length > 2
    ? `${models.slice(0, 2).join(" · ")} · ${models.length - 2} more`
    : models.join(" · ");
}

/** A batch's headline: documents, total calls, then cost or whose plan. */
export function batchHeadline(plans: ExecutionPlanEnvelope[]): string {
  const estimates = plans.flatMap((plan) =>
    plan.usageEstimate ? [plan.usageEstimate] : [],
  );
  const documents = `${plans.length} ${plans.length === 1 ? "document" : "documents"}`;
  if (estimates.length === 0) return documents;
  const sum = (pick: (estimate: UsageEstimate) => number) =>
    estimates.reduce((total, estimate) => total + pick(estimate), 0);
  const parts = [
    documents,
    `About ${range(
      sum((e) => e.callsLow),
      sum((e) => e.callsHigh),
    )} model calls in total`,
  ];
  const priced = estimates.filter(hasApiCost);
  if (priced.length)
    parts.push(
      `${range(
        priced.reduce((total, e) => total + e.apiCostLow!, 0),
        priced.reduce((total, e) => total + e.apiCostHigh!, 0),
        formatUsd,
      )} at API list price`,
    );
  if (estimates.some((e) => e.subscriptionCallsHigh > 0))
    parts.push(
      `${priced.length ? "some calls count" : "counts"} toward ${subscriptionPlans(
        plans.flatMap((plan) => plan.modelRoster ?? []),
      )}`,
    );
  return parts.join(" · ");
}
