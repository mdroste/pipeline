// The one thing Overview suggests doing next, picked from what the page
// already knows. What the researcher decided comes before what Pipeline
// noticed: a blocker or an item they pinned, edits waiting for their decision,
// the next step they saved, and their action items; then outputs that are out
// of date, the work they left off, and what the project still lacks. A note
// the assistant suggests waits under Needs attention, since it is something
// to accept or decline rather than something to do. The card is a pointer to
// existing work and actions; it starts nothing on its own.
import type {
  OverviewAction,
  OverviewRow,
} from "../../../lib/project-overview/types";
import { priorityPinned } from "../../../lib/project-overview/attention";
import { clip } from "../../../lib/project-overview/presentation";
import type { PickUpTile } from "../../../lib/project-overview/pickup";
import type { OverviewData } from "./useOverviewData";

export type NextStepAction =
  | { kind: "action"; action: OverviewAction }
  | { kind: "resume"; tile: PickUpTile }
  | { kind: "attach" }
  | { kind: "add-document" }
  | { kind: "ask" };

export interface NextStep {
  title: string;
  detail?: string;
  /** The one primary button's label. */
  button: string;
  run: NextStepAction;
  /** The attention row or pick-up tile it came from, so the sections below
   * do not list it again. */
  rowId?: string;
  tileId?: string;
}

const suggestedNote = (row: OverviewRow) => row.action.kind === "notes";
const editToReview = (row: OverviewRow) =>
  row.action.kind === "tab" && row.action.tab === "edits";

const fromRow = (row: OverviewRow): NextStep => ({
  title: row.text,
  detail: row.detail,
  button: row.action.label,
  run: { kind: "action", action: row.action },
  rowId: row.id,
});

export function nextStep(
  model: Pick<
    OverviewData,
    "due" | "tiles" | "documents" | "nextStepNote" | "preferences"
  >,
  hasFolder: boolean,
  /** The conversation already on screen beside the page, if any. */
  openSessionId?: string,
): NextStep {
  const rows = model.due.filter(
    (row) => !suggestedNote(row) || priorityPinned(row, model.preferences),
  );
  const urgent =
    rows.find((row) => row.category === "blocker") ??
    rows.find((row) => priorityPinned(row, model.preferences)) ??
    rows.find(editToReview);
  if (urgent) return fromRow(urgent);
  const note = model.nextStepNote;
  if (note)
    return {
      title: clip(note.body, 140),
      button: "Open note",
      run: {
        kind: "action",
        action: { kind: "notes", label: "Open note", noteId: note.id },
      },
    };
  const planned =
    rows.find((row) => row.category === "task") ??
    rows.find((row) => row.category === "decision");
  if (planned) return fromRow(planned);
  const tile = model.tiles.find(
    (item) => !item.sessionId || item.sessionId !== openSessionId,
  );
  if (tile)
    return {
      title: tile.title,
      detail: ["Pick up where you left off", tile.where]
        .filter(Boolean)
        .join(" · "),
      button: tile.sessionId ? "Resume" : "Continue",
      run: { kind: "resume", tile },
      tileId: tile.id,
    };
  if (rows[0]) return fromRow(rows[0]);
  if (!hasFolder)
    return {
      title: "Attach the project folder",
      detail:
        "Pipeline can then show the paper's outline, its tables and figures, and checks on the files.",
      button: "Attach folder",
      run: { kind: "attach" },
    };
  if (!model.documents.length)
    return {
      title: "Add the paper or another document",
      detail: "Saved documents can be read, compared and reviewed.",
      button: "Add document",
      run: { kind: "add-document" },
    };
  return {
    // Suggested notes may still be waiting below.
    title: model.due.length
      ? "Plan what to do next."
      : "Nothing needs your attention.",
    detail: "Ask the assistant to plan the next step.",
    button: "Ask",
    run: { kind: "ask" },
  };
}
