import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import RunUsageEstimate from "./RunUsageEstimate";
import type { UsageEstimate } from "../lib/usageEstimate";

const base: UsageEstimate = {
  documentTokens: 20_000,
  callsLow: 8,
  callsHigh: 12,
  inputTokensLow: 180_000,
  inputTokensHigh: 400_000,
  outputTokensLow: 30_000,
  outputTokensHigh: 110_000,
  apiCostLow: 0.85,
  apiCostHigh: 2.4,
  unpricedCalls: 0,
  subscriptionCallsHigh: 0,
  maxCostUsd: null,
  maxCalls: null,
  maxMinutes: null,
  exceedsCostLimit: false,
  exceedsCallLimit: false,
};

describe("RunUsageEstimate", () => {
  it("does not present wholly unpriced API work as a zero-dollar estimate", () => {
    render(
      <RunUsageEstimate
        estimate={{ ...base, apiCostLow: 0, apiCostHigh: 0, unpricedCalls: 2 }}
      />,
    );
    expect(screen.queryByText(/at API list price/)).not.toBeInTheDocument();
    expect(screen.getByText(/no bounded price estimate/)).toBeVisible();
  });
  it("explains before launch that a cost cap stops unpriced native API calls", () => {
    render(
      <RunUsageEstimate
        estimate={{ ...base, unpricedCalls: 2, maxCostUsd: 5 }}
      />,
    );
    expect(
      screen.getByText(
        /Your cost limit will stop unpriced API calls before they start/,
      ),
    ).toBeVisible();
    expect(
      screen.queryByText(/Subscription calls count/),
    ).not.toBeInTheDocument();
  });
  it("shows ranges and list price, and omits limits that are not set", () => {
    render(<RunUsageEstimate estimate={base} />);
    expect(
      screen.getByText(/8–12 model calls · \$0\.850–\$2\.40 at API list price/),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/180k–400k tokens in · 30k–110k out/),
    ).toBeVisible();
    expect(screen.queryByText("Limits")).not.toBeInTheDocument();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("warns when the estimate exceeds a limit and explains subscriptions", () => {
    render(
      <RunUsageEstimate
        estimate={{
          ...base,
          apiCostLow: null,
          apiCostHigh: null,
          subscriptionCallsHigh: 12,
          maxCalls: 10,
          maxMinutes: 30,
          exceedsCallLimit: true,
        }}
        batchCount={3}
      />,
    );
    expect(
      screen.getByText(/8–12 model calls per document/),
    ).toBeInTheDocument();
    expect(screen.queryByText(/API list price/)).not.toBeInTheDocument();
    expect(screen.getByText("10 model calls · 30 minutes")).toBeInTheDocument();
    expect(screen.getByText(/not billed per token/)).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent(
      "saves completed results as a partial report",
    );
  });

  it("renders nothing without an estimate", () => {
    const { container } = render(<RunUsageEstimate />);
    expect(container).toBeEmptyDOMElement();
  });
});
