// The one thing Overview suggests doing next, picked from what the page
// already knows, in a fixed order: the first open item, then the work the
// researcher left off, then what the project still lacks. It is a pointer to
// existing work and actions; it starts nothing on its own.
import type { OverviewAction } from "../../../lib/project-overview/types";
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

export function nextStep(
  model: Pick<OverviewData, "due" | "tiles" | "documents">,
  hasFolder: boolean,
): NextStep {
  const [first] = model.due;
  if (first)
    return {
      title: first.text,
      detail: first.detail,
      button: first.action.label,
      run: { kind: "action", action: first.action },
      rowId: first.id,
    };
  const [tile] = model.tiles;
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
    title: "Nothing needs your attention.",
    detail: "Ask the assistant to plan the next step.",
    button: "Ask",
    run: { kind: "ask" },
  };
}
