// What the names in a Deslopify report mean: the habit a sentence has, and the
// kind of wording offered in its place. The words are the guide's
// (docs/reviews.md). The names are the ones the review writes
// (prompts/declaude/habits.json and rewrite.md, and the chat leftover the host
// finds itself).
const HABITS: Readonly<Record<string, string>> = {
  "Empty caveat":
    "States a limit or a defense that changes nothing for the reader",
  "Unasked contrast":
    "Rejects something nobody claimed, or sets short sentences against each other for effect",
  "Said already": "Repeats the sentence before it, or another page",
  "Dressed-up wording":
    "Uses an abstract noun, a stack of nouns, or a made-up name where a plain word says the same",
  "Trailing comment": "Adds a clause that says why a result matters",
  "Closing verdict": "Ends a paragraph by pronouncing on it without a new fact",
  "Chat leftover": "A line that a chat window added",
};

const KINDS: Readonly<Record<string, string>> = {
  trim: "Takes out the words that show the habit",
  "say it": "Says who does what, or gives the number",
  join: "Folds what is worth keeping into the sentence beside it",
  "finish it":
    "Says what a caveat changes, when your document says so elsewhere",
};

export const HABIT_NAMES = Object.keys(HABITS);

/** What a habit means; undefined for a pattern of an earlier workflow. */
export const habitMeaning = (name?: string): string | undefined =>
  name ? HABITS[name] : undefined;

/** What a kind of suggested wording does. */
export const kindMeaning = (kind?: string): string | undefined =>
  kind ? KINDS[kind] : undefined;
