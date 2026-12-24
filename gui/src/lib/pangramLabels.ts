// Pangram's labels beside a Deslopify reading of the same document: a second
// opinion from another reader. Both read the same paragraphs, so a label is
// matched to a paragraph by its text. The labels are only shown. Nothing that
// writes wording for the author sees them.
import type { PangramReport } from "./pangramReport";
import type { ReadParagraph, RunSummary } from "./reviewTypes";

export type SecondLabel = "AI-generated" | "AI-assisted";

const PANGRAM_CHECK = "pangram-check";
/** How a run that has a report ended: as planned, or with something missing. */
const FINISHED = ["done", "degraded"];

const fold = (text: string) => text.replace(/\s+/g, "");

/** The newest finished Pangram Check of the document that `runId` read. */
export function pangramCheckOf(
  runs: readonly RunSummary[],
  runId: string,
): string | undefined {
  const document = runs.find((run) => run.run_id === runId)?.input_identity
    ?.content_hash;
  if (!document) return undefined;
  return runs
    .filter(
      (run) =>
        run.profile_id === PANGRAM_CHECK &&
        FINISHED.includes(run.status) &&
        run.input_identity?.content_hash === document,
    )
    .sort((a, b) => b.created.localeCompare(a.created))[0]?.run_id;
}

/** The label of each paragraph that Pangram labeled for the most part, by the
 *  paragraph's number in the reading. */
export function pangramLabels(
  report: Pick<PangramReport, "segments" | "paragraphs">,
  paragraphs: readonly Pick<ReadParagraph, "number" | "text">[],
): Map<number, SecondLabel> {
  const labels = new Map<string, SecondLabel>();
  for (const { pieces } of report.paragraphs) {
    let all = 0;
    let generated = 0;
    let marked = 0;
    for (const { text, segment } of pieces) {
      const label =
        segment === undefined ? undefined : report.segments[segment]?.label;
      all += text.length;
      if (label === "generated") generated += text.length;
      if (label === "generated" || label === "assisted") marked += text.length;
    }
    if (marked * 2 <= all) continue;
    labels.set(
      fold(pieces.map(({ text }) => text).join("")),
      generated * 2 > all ? "AI-generated" : "AI-assisted",
    );
  }
  const found = new Map<number, SecondLabel>();
  for (const { number, text } of paragraphs) {
    const label = labels.get(fold(text));
    if (label) found.set(number, label);
  }
  return found;
}
