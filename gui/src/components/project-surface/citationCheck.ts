// What a saved citation check found, in the words the Checks page and Project
// settings share. The check itself runs in workbench/project/checks.rs.
import { plural } from "../../lib/format";
import { plainLabel } from "../research-panel/format";

/** One saved result. */
export interface CitationResult {
  sourcePath: string;
  outcome: string;
  details: {
    /** The files that were read, by path. */
    versions?: Record<string, string> | null;
    missing?: string[] | null;
    warnings?: string[] | null;
    error?: string;
  };
}

/** What the check found, a line each. With `shown`, at most that many keys and
 * warnings, and how many more there are. */
export function checkFindings(
  { outcome, details }: CitationResult,
  shown = Infinity,
): string[] {
  if (details.error) return [details.error];
  const missing = details.missing ?? [];
  const warnings = details.warnings ?? [];
  const more = (count: number) => (count > shown ? count - shown : 0);
  const found = [
    ...(missing.length
      ? [
          `${plural(missing.length, "key")} not in your bibliographies: ${missing.slice(0, shown).join(", ")}${more(missing.length) ? ` and ${more(missing.length)} more` : ""}.`,
        ]
      : []),
    ...warnings.slice(0, shown),
    ...(more(warnings.length)
      ? [`And ${plural(more(warnings.length), "more warning")}.`]
      : []),
  ];
  if (found.length) return found;
  return [
    outcome === "passed"
      ? "Every key read is in your bibliographies."
      : "Needs a look.",
  ];
}

export const checkOutcome = (outcome: string) =>
  outcome === "passed"
    ? "Passed"
    : outcome === "needs_attention"
      ? "Needs a look"
      : plainLabel(outcome);
