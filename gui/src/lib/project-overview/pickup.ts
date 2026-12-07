// Pick up where you left off: the last conversation, the last place in the
// code, and the last place in the paper, each from what the researcher last
// opened. Nothing is stored for this beyond the recent-work list itself.

import type { RecentWork } from "./continuation";
import type { LeftOff } from "./conversations";

export interface PickUpTile {
  id: "conversation" | "code" | "paper";
  label: string;
  title: string;
  /** A line, a file, or what was last asked. */
  where: string;
  at: string;
  work?: RecentWork;
  sessionId?: string;
  draft?: boolean;
}

const PAPER = /\.(tex|bib|md|qmd|rmd|txt|bst|cls|sty)$/i;
const CODE =
  /\.(do|ado|r|py|jl|m|sas|sh|ipynb|sql|js|ts|c|cpp|f90|stan|toml|ya?ml)$/i;

const placeOf = (work: RecentWork) =>
  work.location
    ? `${work.location.path}${work.location.line ? ` · line ${work.location.line}` : ""}`
    : work.tab === "writing"
      ? "In the editor"
      : "Saved document";

export function pickUpTiles(
  work: RecentWork[],
  conversation: LeftOff | null,
): PickUpTile[] {
  const tiles: PickUpTile[] = [];
  if (conversation)
    tiles.push({
      id: "conversation",
      label: "Conversation",
      title: conversation.session.title,
      where:
        conversation.draft ??
        conversation.lastAsk ??
        "Where the conversation stopped",
      at: conversation.session.updatedAt,
      sessionId: conversation.session.id,
      draft: Boolean(conversation.draft),
    });
  const code = work.find(
    (item) => item.location && CODE.test(item.location.path),
  );
  if (code)
    tiles.push({
      id: "code",
      label: "Code",
      title: code.title,
      where: placeOf(code),
      at: code.at,
      work: code,
    });
  const paper = work.find(
    (item) =>
      item.revisionId ||
      item.tab === "documents" ||
      item.tab === "writing" ||
      (item.location && PAPER.test(item.location.path)),
  );
  if (paper)
    tiles.push({
      id: "paper",
      label: "Paper",
      title: paper.title,
      where: placeOf(paper),
      at: paper.at,
      work: paper,
    });
  return tiles;
}
