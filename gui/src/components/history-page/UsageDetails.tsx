import type { RunSummary } from "../../lib/reviewTypes";
import { hasReportedUsage } from "./presentation";

function Count({
  label,
  value,
  operator,
}: {
  label: string;
  value: number;
  operator?: "+" | "=";
}) {
  return (
    <div className={operator ? "relative pl-7" : undefined}>
      <dt>{label}</dt>
      <dd className="text-sm font-medium text-ink">
        {operator && (
          <span aria-hidden="true" className="absolute left-0 text-ink-muted">
            {operator}
          </span>
        )}
        {value.toLocaleString()}
      </dd>
    </div>
  );
}

export default function UsageDetails({ run }: { run: RunSummary }) {
  const tokens = hasReportedUsage(run);
  const calls = run.model_round_trips ?? 0;
  if (!tokens && !calls) return null;

  // Only cache hits reuse input. Tokens first saved on this call are uncached.
  const cached = Math.min(run.cached_input_tokens ?? 0, run.input_tokens);

  return (
    <div className="flex w-full flex-wrap gap-x-8 gap-y-2 border-t border-line pt-2 text-ui-meta text-ink-muted tabular-nums">
      {tokens && (
        <>
          <dl
            aria-label="Input tokens"
            className="flex flex-wrap gap-x-4 gap-y-2"
          >
            <Count label="Uncached Input" value={run.input_tokens - cached} />
            <Count operator="+" label="Cached Input" value={cached} />
            <Count operator="=" label="Total Input" value={run.input_tokens} />
          </dl>
          <dl aria-label="Output tokens">
            <Count label="Total Output" value={run.output_tokens} />
          </dl>
        </>
      )}
      {calls > 0 && (
        <dl>
          <Count label="Model calls" value={calls} />
        </dl>
      )}
    </div>
  );
}
