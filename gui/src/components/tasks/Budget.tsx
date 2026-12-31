import useLoaded from "../../hooks/useLoaded";
import { useState } from "react";
import { plural } from "../../lib/format";
import { taskClient } from "../../lib/taskClient";
import { formatTokens, formatUsd } from "../../lib/usageEstimate";
import type { Chain, Step } from "../../lib/taskTypes";
import Fold from "../../ui/Fold";
import { Fact, Facts } from "../../ui/Facts";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import { API_ALLOWANCE, NO_LIMIT } from "./limits";

export function AllowanceField({
  cents,
  onChange,
}: {
  cents?: number;
  onChange: (v: number | undefined) => void;
}) {
  return (
    <TextField
      label={API_ALLOWANCE}
      help={
        cents !== undefined &&
        "Includes API use for reviews and retries. Calls with unknown prices cannot run."
      }
      type="number"
      min="0"
      max="42949672.95"
      step="0.01"
      placeholder={NO_LIMIT}
      value={cents === undefined ? "" : cents / 100}
      onChange={(e) =>
        onChange(
          e.target.value === ""
            ? undefined
            : Math.round(e.target.valueAsNumber * 100),
        )
      }
    />
  );
}

export function ReviewEstimate({
  profile,
  taskId,
}: {
  profile?: string | null;
  taskId?: string;
}) {
  const { value: result, error } = useLoaded(
    profile ? JSON.stringify([profile, taskId]) : null,
    () => taskClient.reviewEstimate(profile!, taskId ?? null),
  );
  if (!profile) return null;
  return (
    <div className="space-y-1">
      {result ? (
        <>
          <Facts>
            <Fact label="Per review">
              {result.callsLow}–{result.callsHigh} model calls
            </Fact>
            <Fact label="Subscription">
              Up to {plural(result.subscriptionCallsHigh, "call")}
            </Fact>
            <Fact label="Local">
              Up to {plural(result.localCallsHigh ?? 0, "call")}
            </Fact>
            {result.apiCostHigh != null && (
              <Fact label="Estimated API cost">
                {formatUsd(result.apiCostLow ?? 0)}–
                {formatUsd(result.apiCostHigh)}
              </Fact>
            )}
          </Facts>
          {result.unpricedCalls > 0 && (
            <p>
              {result.unpricedCalls === 1
                ? "1 call has an unknown price."
                : `${result.unpricedCalls} calls have unknown prices.`}
            </p>
          )}
          <p>Manuscript length is not known yet.</p>
        </>
      ) : error ? (
        <Notice variant="inline" tone="error">
          Couldn’t estimate the review. {error}
        </Notice>
      ) : (
        <Spinner inline label="Estimating the review…" />
      )}
    </div>
  );
}

export function RecordedUsage({
  id,
  revision,
}: {
  id: string;
  revision: number;
}) {
  const [open, setOpen] = useState(false);
  const { value: usage, error } = useLoaded(
    open ? `${id}:${revision}` : null,
    () => taskClient.usage(id),
  );
  return (
    <Fold title="Usage" onToggle={setOpen}>
      {usage ? (
        <Facts>
          <Fact label="API requests">
            {usage.pricedCalls} with a known price · {usage.unpricedCalls}{" "}
            without
          </Fact>
          <Fact label="API charges at list price">
            {formatUsd(usage.chargedMicroUsd / 1e6)}, including{" "}
            {formatUsd(usage.heldMicroUsd / 1e6)} reserved for unconfirmed usage
          </Fact>
          <Fact label="Subscription">
            {plural(
              usage.subscriptionUnits,
              "turn or review call",
              "turns or review calls",
            )}
          </Fact>
          <Fact label="Local">{plural(usage.localCalls, "call")}</Fact>
          <Fact label="Reported tokens">
            {formatTokens(usage.inputTokens)} in ·{" "}
            {formatTokens(usage.outputTokens)} out
          </Fact>
        </Facts>
      ) : error ? (
        <Notice variant="inline" tone="error">
          {error}
        </Notice>
      ) : (
        <Spinner inline label="Reading usage…" />
      )}
    </Fold>
  );
}

// Ranges are conditional on branches and iterations. Sum parallel branches:
// execution slots change elapsed time but never discount actions.
type Range = [number, number];
const add = (a: number, b: number) => Math.min(Number.MAX_SAFE_INTEGER, a + b);
const mul = (a: number, b: number) => Math.min(Number.MAX_SAFE_INTEGER, a * b);
function range(steps: Step[]): Range {
  return steps.reduce<Range>(
    ([low, high], s) => {
      let r: Range;
      switch (s.kind) {
        case "if": {
          const a = range(s.thenSteps),
            b = range(s.elseSteps ?? []);
          r = [Math.min(a[0], b[0]), Math.max(a[1], b[1])];
          break;
        }
        case "repeat":
        case "while": {
          const body = range(s.steps);
          r = [
            s.kind === "repeat" ? body[0] : 0,
            mul(body[1], s.maxIterations),
          ];
          break;
        }
        case "forEach": {
          const body = range(s.steps);
          const n =
            s.input.kind === "literal" && Array.isArray(s.input.value)
              ? s.input.value.length
              : null;
          r = [mul(body[0], n ?? 0), mul(body[1], n ?? s.maxItems)];
          break;
        }
        case "chain":
          r = range(s.chain.steps);
          break;
        // Steps that only wait count toward no limit.
        case "delay":
        case "until":
        case "input":
          r = [0, 0];
          break;
        case "parallel":
          r = range(s.branches.flat());
          break;
        default:
          r = [1, 1];
      }
      return [add(low, r[0]), add(high, r[1])];
    },
    [0, 0],
  );
}
/** The fewest and most actions a chain takes before retries. The span depends
 * on its conditions and on how often its loops run. */
export const expectedActions = (chain: Chain) => range(chain.steps);

/** Each group's own limits, with its parents' where those are lower. */
export function groupLimits(chain: Chain) {
  const rows: {
    id: string;
    label: string;
    limits: Chain["limits"];
    range: Range;
  }[] = [];
  function visit(steps: Step[], limits: Chain["limits"]) {
    for (const s of steps) {
      if (s.kind === "chain") {
        const l = s.chain.limits;
        const c = [limits.maxApiCostCents, l.maxApiCostCents].filter(
          (x): x is number => x !== undefined,
        );
        const next = {
          maxActions: Math.min(limits.maxActions, l.maxActions),
          actionTimeoutSecs: Math.min(
            limits.actionTimeoutSecs,
            l.actionTimeoutSecs,
          ),
          deadlineHours: Math.min(limits.deadlineHours, l.deadlineHours),
          maxApiCostCents: c.length ? Math.min(...c) : undefined,
        };
        rows.push({
          id: s.id,
          label: s.label,
          limits: next,
          range: range(s.chain.steps),
        });
        visit(s.chain.steps, next);
      } else if (s.kind === "if") {
        visit(s.thenSteps, limits);
        visit(s.elseSteps ?? [], limits);
      } else if (s.kind === "parallel") {
        s.branches.forEach((b) => visit(b, limits));
      } else if ("steps" in s) visit(s.steps, limits);
    }
  }
  visit(chain.steps, chain.limits);
  return rows;
}

/** One warning for each action limit that can stop the automation short. */
export function actionLimitWarnings(chain: Chain): string[] {
  const [low, high] = expectedActions(chain);
  const most = chain.limits.maxActions;
  return [
    ...(low > most
      ? ["The automation cannot finish within its action limit."]
      : high > most
        ? ["Some paths can exceed the action limit."]
        : []),
    ...groupLimits(chain)
      .filter(({ limits, range: [min] }) => min > limits.maxActions)
      .map(({ label }) => `“${label}” cannot finish within its action limit.`),
  ];
}
