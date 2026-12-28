import {
  assistantLabel,
  OPINION_REQUEST,
  secondTurns,
  type SecondKind,
} from "./secondModel";
import type {
  ConversationTurn,
  TranscriptItem,
} from "./workbench/sessionTypes";

/**
 * Messages mounted when a conversation opens. Time and memory grow with this,
 * mostly from math: an answer full of formulas takes about 5 MB.
 */
export const TRANSCRIPT_OPENING = 12;
/**
 * The step the window grows by as the reader scrolls toward either end, and
 * the messages mounted around one that a search or the outline opens.
 */
export const TRANSCRIPT_WINDOW = 24;
/** The most messages mounted at once; the far end is trimmed past it. */
export const TRANSCRIPT_LIMIT = TRANSCRIPT_WINDOW * 3;

export function payloadText(item: TranscriptItem): string {
  const payload = item.payload;
  if (!payload) return "";
  for (const key of ["text", "message", "content"]) {
    const value = payload[key];
    if (typeof value === "string") return value;
    if (Array.isArray(value)) {
      const joined = value
        .map((part) => {
          if (typeof part === "string") return part;
          if (
            part &&
            typeof part === "object" &&
            "text" in part &&
            typeof part.text === "string"
          )
            return part.text;
          return "";
        })
        .filter(Boolean)
        .join("\n");
      if (joined) return joined;
    }
  }
  return "";
}

export function isMessage(item: TranscriptItem) {
  return item.itemKind.toLowerCase().includes("message");
}

export function fromResearcher(item: TranscriptItem) {
  return item.itemKind.toLowerCase().includes("user");
}

/**
 * The message in which a failed Claude Code or API turn saved its reason. The
 * host names it after its turn, so its text is never what identifies it.
 */
export function savedFailure(item: TranscriptItem) {
  return (
    !fromResearcher(item) &&
    isMessage(item) &&
    item.providerItemId.endsWith("-error")
  );
}

/**
 * The messages a transcript shows. A request for a second opinion is a button
 * press, and an independent answer repeats a message already on screen, so
 * neither turn's saved request is shown as something the researcher wrote. A
 * failed turn's saved reason is shown as its failure line, with what to do next.
 * Tool steps are not messages; workspaceActivity folds them into each answer.
 */
export function shownMessages(
  items: readonly TranscriptItem[],
  turns: readonly ConversationTurn[],
): TranscriptItem[] {
  const kinds = secondTurns(turns);
  const failed = new Set(
    turns
      .filter((turn) => turn.error && turn.terminalAt)
      .map((turn) => turn.id),
  );
  return items.filter((item) => {
    if (item.itemKind === "pipelineOmission") return true;
    if (!isMessage(item)) return false;
    if (item.turnId && failed.has(item.turnId) && savedFailure(item))
      return false;
    if (!fromResearcher(item)) return true;
    const kind: SecondKind | undefined = item.turnId
      ? kinds.get(item.turnId)
      : undefined;
    if (kind === "independent") return false;
    // Turns older than the snapshot's are known only by the request's text.
    // A request about a selected passage is shown: it says what was checked.
    return payloadText(item).trim() !== OPINION_REQUEST;
  });
}

export function roleFor(item: TranscriptItem): string {
  if (item.itemKind === "pipelineOmission") return "Pipeline";
  return fromResearcher(item) ? "You" : assistantLabel(item.payload?.runtime);
}

/** Markdown quoted for a reply, with a blank line after it. */
export function quotedReply(text: string) {
  const quote = text
    .trim()
    .split("\n")
    .map((line) => (line.trim() ? `> ${line}` : ">"))
    .join("\n");
  return `${quote}\n\n`;
}
