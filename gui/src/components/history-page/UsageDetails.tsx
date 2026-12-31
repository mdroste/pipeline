import type { ReactNode } from "react";
import { Fact, Facts } from "../../ui";
import type { RunSummary } from "../../lib/reviewTypes";
import { hasReportedUsage } from "./presentation";

/** A sign that shows how the input counts add up; the labels say it too. */
const Sign = ({ children }: { children: ReactNode }) => (
  <span aria-hidden="true" className="mr-0.5 text-ink-muted">
    {children}
  </span>
);

export default function UsageDetails({ run }: { run: RunSummary }) {
  const tokens = hasReportedUsage(run);
  const calls = run.model_round_trips ?? 0;
  if (!tokens && !calls) return null;

  // Only cache hits reuse input. Tokens first saved on this call are uncached.
  const cached = Math.min(run.cached_input_tokens ?? 0, run.input_tokens);

  return (
    <div className="flex w-full flex-wrap gap-x-8 gap-y-1 tabular-nums">
      {tokens && (
        <>
          <Facts layout="inline" aria-label="Input tokens">
            <Fact label="Uncached input">
              {(run.input_tokens - cached).toLocaleString()}
            </Fact>
            <Fact label="Cached input">
              <Sign>+</Sign>
              {cached.toLocaleString()}
            </Fact>
            <Fact label="Total input">
              <Sign>=</Sign>
              {run.input_tokens.toLocaleString()}
            </Fact>
          </Facts>
          <Facts layout="inline" aria-label="Output tokens">
            <Fact label="Total output">
              {run.output_tokens.toLocaleString()}
            </Fact>
          </Facts>
        </>
      )}
      {calls > 0 && (
        <Facts layout="inline">
          <Fact label="Model calls">{calls.toLocaleString()}</Fact>
        </Facts>
      )}
    </div>
  );
}
