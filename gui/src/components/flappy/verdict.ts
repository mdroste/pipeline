/** The journal's decision on a run, shown as the game-over card's title. */
export interface Verdict {
  /** Sentence case; the card draws it in capitals. */
  label: string;
  /** Title colour, chosen to read on the dark card. */
  colour: string;
}

const REJECT = "#ffa08c";
const REVISE = "#ffc978";
const ACCEPT = "#9be3b4";
const AWARD = "#ffe566";

// Arbitrary thresholds, lowest first. Revise and resubmit is the middling
// result: a decent run, with plenty of room above it.
const VERDICTS: readonly (Verdict & { from: number })[] = [
  { from: 0, label: "Desk reject", colour: REJECT },
  { from: 1, label: "Reject", colour: REJECT },
  { from: 10, label: "Reject and resubmit", colour: REJECT },
  { from: 25, label: "Revise and resubmit", colour: REVISE },
  { from: 50, label: "Conditional accept", colour: ACCEPT },
  { from: 100, label: "Accepted", colour: ACCEPT },
  { from: 150, label: "Best paper award", colour: AWARD },
];

export function verdictFor(score: number): Verdict {
  let verdict = VERDICTS[0];
  for (const tier of VERDICTS) if (score >= tier.from) verdict = tier;
  return { label: verdict.label, colour: verdict.colour };
}
