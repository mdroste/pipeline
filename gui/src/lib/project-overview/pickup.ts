// Keep the working source and a saved copy as separate destinations.
// The preview shares its four rows with the pinned documents below it.

import type { RecentWork } from "./continuation";
import type { LeftOff } from "./conversations";

export interface PickUpTile {
  id: "conversation" | "code" | "paper" | "file" | "version";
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
    ? `${work.location.path}${work.location.page ? ` · page ${work.location.page}` : work.location.line ? ` · line ${work.location.line}` : ""}`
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
    (item) =>
      !item.revisionId && item.location && CODE.test(item.location.path),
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
      item !== code &&
      !item.revisionId &&
      (item.tab === "writing" ||
        (item.location && PAPER.test(item.location.path))),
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
  const version = work.find(
    (item) => item.revisionId || item.tab === "documents",
  );
  const file = work.find(
    (item) =>
      item !== version &&
      item !== code &&
      item !== paper &&
      !item.revisionId &&
      item.location &&
      !PAPER.test(item.location.path) &&
      !CODE.test(item.location.path),
  );
  if (version && version !== paper && version !== code)
    tiles.push({
      id: "version",
      label: "Saved version",
      title: version.title,
      where: placeOf(version),
      at: version.at,
      work: version,
    });
  if (file)
    tiles.push({
      id: "file",
      label: "File",
      title: file.title,
      where: placeOf(file),
      at: file.at,
      work: file,
    });
  const rank = (tile: PickUpTile) => (tile.work ? work.indexOf(tile.work) : -1);
  return tiles.sort((a, b) => rank(a) - rank(b)).slice(0, 4);
}
