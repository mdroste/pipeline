// What Pipeline's own check of a finding's quotations found, in the words the
// Findings list, its Quote check filter and the evidence labels share.
import type { EvidenceVerificationStatus, Issue } from "../../lib/issues";

export type QuoteCheck = "found" | "partial" | "not_found";

export const QUOTE_CHECK_LABELS: Record<QuoteCheck, string> = {
  found: "Quote found",
  partial: "Partial match",
  not_found: "Quote not found",
};

export function quoteCheck(
  status: EvidenceVerificationStatus | undefined,
): QuoteCheck | null {
  switch (status) {
    case "verified":
    case "verified_with_normalization":
      return "found";
    case "partially_verified":
      return "partial";
    case "not_found":
      return "not_found";
    default:
      return null;
  }
}

/** The finding's weakest checked quotation, or null when none was checked. */
export function findingQuoteCheck(issue: Issue): QuoteCheck | null {
  const checks = (issue.evidence ?? []).map((item) =>
    quoteCheck(item.verificationStatus),
  );
  if (checks.includes("not_found")) return "not_found";
  if (checks.includes("partial")) return "partial";
  if (checks.includes("found")) return "found";
  return null;
}

/** The Quote check filter: every finding, those to check, or one result. */
export type QuoteFilter = "all" | "needs" | QuoteCheck;

export function matchesQuoteFilter(
  check: QuoteCheck | null,
  filter: QuoteFilter,
): boolean {
  if (filter === "all") return true;
  if (filter === "needs") return check === "partial" || check === "not_found";
  return check === filter;
}
