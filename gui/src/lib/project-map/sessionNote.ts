// Session notes: a short record of one working day, drafted on request from
// that day's journal entries. The researcher edits it before it is saved as a
// handoff note; nothing is written unasked and nothing calls a model.

import { listed } from "./catchup";
import type { JournalDay } from "./journal";

const MAX_LINES = 12;

export function sessionNote(day: JournalDay): string {
  const entries = [...day.entries].reverse();
  const by = (kind: string) => entries.filter((entry) => entry.kind === kind);
  const date = new Date(day.entries[0]?.at ?? Date.now()).toLocaleDateString(
    undefined,
    { weekday: "long", month: "long", day: "numeric" },
  );
  const lines: string[] = [`Session note for ${date}.`];
  const commits = by("commit");
  if (commits.length) {
    const people = [...new Set(commits.map((entry) => entry.who))];
    lines.push(
      `Commits (${listed(people)}): ${commits
        .slice(0, 5)
        .map((entry) => entry.title)
        .join(
          "; ",
        )}${commits.length > 5 ? `; and ${commits.length - 5} more` : ""}.`,
    );
  }
  const runs = by("run");
  if (runs.length) {
    const failed = runs.filter((entry) => entry.attention);
    lines.push(
      `Ran ${listed([...new Set(runs.map((entry) => entry.title.replace(/^Ran /, "")))].slice(0, 4))}${failed.length ? `; ${failed.length} did not finish` : ""}.`,
    );
  }
  for (const entry of by("decision").slice(0, 4)) lines.push(`${entry.title}`);
  const edits = by("edit");
  if (edits.length)
    lines.push(
      `The assistant proposed ${edits.length === 1 ? "an edit" : `${edits.length} edits`}: ${edits
        .slice(0, 3)
        .map((entry) => entry.title.replace(/^Proposed an edit: /, ""))
        .join("; ")}.`,
    );
  const versions = by("version");
  if (versions.length)
    lines.push(
      `Captured ${listed(versions.map((entry) => entry.title.replace(/^Captured a version of /, "")).slice(0, 3))}.`,
    );
  lines.push("Next: ");
  return lines.slice(0, MAX_LINES).join("\n");
}
