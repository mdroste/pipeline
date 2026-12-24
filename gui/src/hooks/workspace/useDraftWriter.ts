import { useMemo, useRef, type RefObject } from "react";
import type { DraftStore } from "./draftStore";

/** `text` as a paragraph of its own after what the draft already says. */
export const addParagraph = (draft: string, text: string) =>
  draft.trim() ? `${draft.trimEnd()}\n\n${text}` : text;

/** Puts the cursor after the draft, once a menu has handed focus back. */
export const focusDraftEnd = (field: RefObject<HTMLTextAreaElement | null>) =>
  requestAnimationFrame(() => {
    const box = field.current;
    if (!box) return;
    box.focus();
    box.setSelectionRange(box.value.length, box.value.length);
  });

export interface DraftWriter {
  /** Adds a paragraph to the draft. */
  append: (text: string) => void;
  replace: (text: string) => void;
}

/**
 * Writes to the open conversation's draft from outside the message box. The
 * writer keeps its identity, so handing it to every message draws none again.
 */
export default function useDraftWriter(
  store: DraftStore,
  sessionId: string | null,
  field: RefObject<HTMLTextAreaElement | null>,
  onDraft: (text: string) => void,
): DraftWriter {
  const latest = useRef({ sessionId, onDraft });
  latest.current = { sessionId, onDraft };
  return useMemo(() => {
    const replace = (text: string) => {
      latest.current.onDraft(text);
      focusDraftEnd(field);
    };
    return {
      replace,
      append: (text) =>
        replace(addParagraph(store.get(latest.current.sessionId), text)),
    };
  }, [store, field]);
}
