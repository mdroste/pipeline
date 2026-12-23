import { conversationClient } from "./workbench/conversationClient";
import type { Recipient, savedSecondModel } from "./secondModel";
import type {
  ConversationSnapshot,
  SessionSnapshot,
  WorkbenchSession,
} from "./workbench/sessionTypes";

// Metadata saves must not replace transcript pages or active-turn state.
export function mergeSessionSnapshot(
  current: ConversationSnapshot | null,
  next: SessionSnapshot,
): ConversationSnapshot | null {
  if (
    !current ||
    current.session.id !== next.session.id ||
    current.session.revision > next.session.revision
  )
    return current;
  return {
    ...current,
    session: next.session,
    workspace: next.workspace,
    folder: next.folder,
    inheritedMode: next.inheritedMode,
    sequence: Math.max(current.sequence, next.sequence),
  };
}

/**
 * Lands a conversation read on the snapshot it replaces. Only these reads carry
 * a transcript, so a read's items and turns are always the newest there are. A
 * session save that lands during the read raises the revision and sequence on
 * screen, which says only that the session fields are newer: those stay.
 * A read carries only the newest page, so earlier pages already loaded stay in
 * front of it when the two overlap.
 */
export function keepNewerSession(
  current: ConversationSnapshot | null,
  next: ConversationSnapshot,
): ConversationSnapshot {
  if (current?.session.id !== next.session.id) return next;
  const sequence = Math.max(current.sequence, next.sequence);
  const merged =
    current.session.revision > next.session.revision
      ? {
          ...next,
          session: current.session,
          workspace: current.workspace,
          folder: current.folder,
          inheritedMode: current.inheritedMode,
          sequence,
        }
      : { ...next, sequence };
  const first = next.items[0];
  const overlap = first
    ? current.items.findIndex((item) => item.id === first.id)
    : -1;
  return overlap > 0
    ? {
        ...merged,
        items: [...current.items.slice(0, overlap), ...next.items],
        olderCursor: current.olderCursor,
      }
    : merged;
}

/**
 * The conversations a list shows. One that was opened and never used stays
 * out, as every conversation list leaves it out. `inUse` names conversations
 * known to have started since the list was read, such as the open one after
 * its first message, so they show without waiting for the next read.
 */
export function listedSessions<
  T extends Pick<WorkbenchSession, "id" | "started">,
>(sessions: readonly T[], inUse: readonly (string | null | undefined)[]): T[] {
  return sessions.filter(
    (session) => session.started !== false || inUse.includes(session.id),
  );
}

// The caller serializes this write with other session mutations.
export function newOperation(prefix: string) {
  return `${prefix}-${crypto.randomUUID()}`;
}

export interface DraftRecipient {
  to: Recipient;
  expected: ReturnType<typeof savedSecondModel>;
  primary?: string;
}

export function addressChanged(
  current: WorkbenchSession,
  address: DraftRecipient | null,
) {
  const prior = current.overrides.draftRecipient as DraftRecipient | undefined;
  return (
    prior?.to !== address?.to ||
    prior?.primary !== address?.primary ||
    prior?.expected?.runtime !== address?.expected?.runtime ||
    prior?.expected?.model !== address?.expected?.model ||
    prior?.expected?.effort !== address?.expected?.effort
  );
}

export async function saveWorkspaceDraft(
  selectedSession: string,
  text: string,
  expectedSent?: string,
  retainLocal = false,
  address: DraftRecipient | null = null,
): Promise<SessionSnapshot> {
  const latest = await conversationClient.sessionSnapshot(selectedSession);
  if (
    expectedSent !== undefined &&
    latest.session.draft.trim() !== expectedSent.trim()
  )
    return latest;
  let result = latest;
  const recipient = text ? address : null;
  const changeAddress = addressChanged(latest.session, recipient);
  if (latest.session.draft !== text || changeAddress) {
    const overrides = { ...latest.session.overrides };
    if (recipient) overrides.draftRecipient = recipient;
    else delete overrides.draftRecipient;
    const updated = await conversationClient.updateSession({
      sessionId: selectedSession,
      expectedRevision: latest.session.revision,
      operationId: `save-draft-${crypto.randomUUID()}`,
      draft: text,
      ...(changeAddress || recipient ? { overrides } : {}),
    });
    result = { ...latest, session: updated.record, sequence: updated.sequence };
  }
  try {
    if (
      !retainLocal &&
      localStorage.getItem(`pipeline.pendingDraft.${selectedSession}`) === text
    )
      localStorage.removeItem(`pipeline.pendingDraft.${selectedSession}`);
  } catch {
    /* The server save remains authoritative. */
  }
  return result;
}
