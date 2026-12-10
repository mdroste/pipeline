import type { MessageSearchHit } from "./workbench/messageSearchClient";
import { assistantLabel } from "./secondModel";

/** A conversation message in the search palette's results. */
export interface MessageSearchEntry {
  id: string;
  group: "Messages";
  label: string;
  hint: string;
  text: string;
  matchedQuery: string;
  projectId: string | null;
  sessionId: string;
  messageId: string;
  /** Its place in the search, newest first. The palette keeps this order. */
  order: number;
}

const day = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

/** The date a message was written; an unreadable timestamp is left out. */
function writtenOn(createdAt: string) {
  const parsed = new Date(createdAt);
  return Number.isNaN(parsed.getTime()) ? "" : day.format(parsed);
}

/**
 * One result for each matching message: the conversation's title, the text
 * around the phrase, then who wrote it, its project, and the date.
 */
export function messageSearchEntries(
  hits: readonly MessageSearchHit[],
  phrase: string,
): MessageSearchEntry[] {
  return hits.map((hit, index) => ({
    id: `message:${hit.itemId}`,
    group: "Messages",
    label: hit.sessionTitle,
    hint: [
      hit.speaker === "you" ? "You" : assistantLabel(hit.runtime),
      hit.projectName ?? "No project",
      writtenOn(hit.createdAt),
    ]
      .filter(Boolean)
      .join(" · "),
    text: hit.excerpt,
    matchedQuery: phrase.toLocaleLowerCase(),
    projectId: hit.workspaceId,
    sessionId: hit.sessionId,
    messageId: hit.itemId,
    order: index + 1,
  }));
}
