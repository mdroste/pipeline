// Text typed into a view of the open project that is saved only by that view's
// own Save button: a referee response, a note, a finding's note, a new action
// item. Each view reports its text while it is mounted and unsaved, so whatever
// would close the view can ask first. Another section or conversation of the
// same project keeps its views, and their text, so nothing is asked there.
import { useEffect } from "react";
import { confirmDialog } from "../components/DialogService";
import type { AppRoute } from "./router";

const held = new Map<object, string>();

/** Reports `what` as unsaved while `dirty` is true and the view is mounted. */
export function useUnsavedText(what: string, dirty: boolean) {
  useEffect(() => {
    if (!dirty) return;
    const entry = {};
    held.set(entry, what);
    return () => {
      held.delete(entry);
    };
  }, [what, dirty]);
}

/** What is unsaved now, each kind once, in the order it was first typed. */
export function unsavedText(): string[] {
  return [...new Set(held.values())];
}

export function hasUnsavedText(): boolean {
  return held.size > 0;
}

function joined(items: string[]): string {
  if (items.length < 2) return items.join("");
  return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}

/** Asks before the unsaved text is discarded. Resolves true when there is
 *  none, or when the researcher chose to discard it. */
export async function confirmDiscardUnsavedText(): Promise<boolean> {
  const kinds = unsavedText();
  if (!kinds.length) return true;
  return confirmDialog(
    `Your changes to ${joined(kinds.map((kind) => `this ${kind}`))} haven't been saved and will be lost.`,
    {
      title: "Discard unsaved changes?",
      confirmLabel: "Discard changes",
      cancelLabel: "Keep editing",
      destructive: true,
    },
  );
}

/**
 * Whether opening `next` closes the open project's views. No route means the
 * page is left for a place that has none yet, such as a conversation outside
 * any project that is still to be created. A route's conversation decides the
 * project, as it does when the route is entered: `conversationProject` is that
 * conversation's project, null outside any project, and undefined when it
 * could not be found.
 */
export function closesProjectViews(
  next: AppRoute | null | undefined,
  open: string | null,
  conversationProject?: string | null,
): boolean {
  if (!next || next.page !== "workspace") return true;
  if (next.sessionId) return conversationProject !== open;
  return next.projectId !== undefined && next.projectId !== open;
}
