// What Details says about how a Deslopify review was made: whether its reader
// can tell AI writing from human writing, and a sentence for journals that ask
// how AI was used. Only wording the model wrote counts there: a cut, an earlier
// draft, and the author's own text leave the author's words. Their own text can
// still hold a suggestion they started from, and then that counts.
import { isUnrecordedModelLabel } from "./modelChoice";
import { hasWording } from "./ownWording";
import { chosenVersion, type Decisions } from "./reading";
import type { DocumentEdit, EditReading } from "./reviewTypes";
import type { RunProvenance } from "./runProvenance";

/** The step that writes the wording. Copies of the workflow keep its ID. */
const WRITER = "declaude_rewrite";

/** What journals say about writing with AI. */
export const JOURNAL_RULES = [
  { name: "AEA", url: "https://www.aeaweb.org/journals/aer/submissions" },
  {
    name: "Elsevier",
    url: "https://www.elsevier.com/about/policies-and-standards/generative-ai-policies-for-journals",
  },
  {
    name: "Springer Nature",
    url: "https://group.springernature.com/gp/group/ai/ai-guidance-for-our-researchers-and-communities",
  },
] as const;

/** The reader test in one line. Human passages come first, because a false
 *  alarm is the worse mistake. */
export function readerTestLine(test: EditReading["test"]): string {
  if (!test.finished) return "The reader test didn’t finish.";
  const human = test.human_wrong
    ? `${test.human_wrong} of ${test.human} human passages read as AI.`
    : `All ${test.human} human passages read as human.`;
  return `${human} ${test.ai - test.ai_missed} of ${test.ai} AI passages read as AI.`;
}

/** How many sentences have wording the model wrote. */
export function modelSentences(
  edits: readonly DocumentEdit[],
  decisions: Decisions,
): number {
  // The paragraphs the author wrote themselves, by number.
  const own = new Map(
    edits.flatMap((edit) => {
      const decision = decisions[edit.id];
      return edit.whole && decision?.status === "accept"
        ? [[edit.paragraph, decision.text ?? ""] as const]
        : [];
    }),
  );
  return edits.filter((edit) => {
    if (edit.whole) return false;
    const written = own.get(edit.paragraph);
    if (written !== undefined)
      // In a project's LaTeX, a suggestion went in as LaTeX.
      return !!edit.versions?.some(
        ({ text }) => text && hasWording(written, text),
      );
    const decision = decisions[edit.id];
    return (
      decision?.status === "accept" &&
      !decision.text &&
      !!chosenVersion(edit, decision)?.text
    );
  }).length;
}

/** The model that wrote the wording, as the run recorded it; "" without one. */
export function writingModel(
  provenance: Pick<RunProvenance, "usage" | "step_usage">,
): string {
  const writers = provenance.step_usage.filter(
    (row) => row.step_id.split("/")[0] === WRITER,
  );
  const models = (writers.length ? writers : provenance.usage)
    .map((row) => row.model)
    .filter((model) => model && !isUnrecordedModelLabel(model))
    // A model the run expected to get, without the note that says so.
    .map((model) => model.replace(/ \(expected\)$/, ""));
  return [...new Set(models)].join(" and ");
}

/** "14 sentences use wording the model wrote." */
export function usedLine(sentences: number): string {
  return sentences === 1
    ? "1 sentence uses wording the model wrote."
    : `${sentences} sentences use wording the model wrote.`;
}

/** A sentence for the paper or the submission form. */
export function disclosureSentence(sentences: number, model: string): string {
  const what =
    sentences === 1
      ? "one sentence and reviewed it"
      : `${sentences} sentences and reviewed each one`;
  return `We used ${model || "a language model"} through Pipeline to suggest wording for ${what}.`;
}
