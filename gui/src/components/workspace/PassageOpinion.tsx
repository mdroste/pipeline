// Second opinion on a passage: text selected in one answer gets a small
// button beside it. Right-clicking selected text keeps the platform's own
// menu (Copy), so the action sits on the selection itself.
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import {
  SecondOpinionButton,
  type SecondModelView,
} from "./SecondModelControls";

/** The answers a passage can be taken from: not the second model's own. */
const ANSWER =
  "article.workspace-message--assistant:not([data-second]) .workspace-message-body";
const MESSAGE_ID = /^workspace-message-(.+)$/;
/** Room kept between the button and the selected line. */
const GAP = 6;

interface Selected {
  itemId: string;
  passage: string;
  /** Where the selection ends, in the viewport. */
  top: number;
  bottom: number;
  right: number;
}

/** The passage selected inside one answer in `container`, if there is one. */
export function selectedPassage(
  container: HTMLElement,
  selection: Selection | null,
): Selected | null {
  if (!selection?.rangeCount || selection.isCollapsed) return null;
  const passage = selection.toString().trim();
  if (!passage) return null;
  const range = selection.getRangeAt(0);
  const element = (node: Node) =>
    node.nodeType === Node.ELEMENT_NODE
      ? (node as Element)
      : node.parentElement;
  const body = element(range.startContainer)?.closest(ANSWER);
  if (
    !body ||
    !container.contains(body) ||
    element(range.endContainer)?.closest(ANSWER) !== body
  )
    return null;
  const itemId = MESSAGE_ID.exec(body.closest("article")?.id ?? "")?.[1];
  if (!itemId) return null;
  const lines = range.getClientRects();
  const end = lines.length
    ? lines[lines.length - 1]
    : range.getBoundingClientRect();
  return {
    itemId,
    passage,
    top: end.top,
    bottom: end.bottom,
    right: end.right,
  };
}

export default function PassageOpinion({
  second,
  container,
  disabled,
}: {
  second: SecondModelView;
  container: RefObject<HTMLElement | null>;
  disabled: boolean;
}) {
  const [selected, setSelected] = useState<Selected | null>(null);
  // While the choice of model is open, the selection may go; the passage stays.
  const choosing = useRef(false);
  const read = useCallback(() => {
    if (choosing.current || !container.current) return;
    setSelected(selectedPassage(container.current, document.getSelection()));
  }, [container]);
  // On the document: the transcript may be replaced while this stays, and a
  // drag can end outside it. `selectedPassage` keeps to the transcript.
  useEffect(() => {
    // Shown once the selection is made, not while it is being dragged.
    const settle = () => requestAnimationFrame(read);
    const changed = () => {
      if (choosing.current) return;
      const selection = document.getSelection();
      if (!selection || selection.isCollapsed) setSelected(null);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setSelected(null);
    };
    const scrolled = (event: Event) => {
      if (event.target === container.current) read();
    };
    document.addEventListener("pointerup", settle);
    document.addEventListener("keyup", settle);
    document.addEventListener("scroll", scrolled, {
      capture: true,
      passive: true,
    });
    document.addEventListener("selectionchange", changed);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerup", settle);
      document.removeEventListener("keyup", settle);
      document.removeEventListener("scroll", scrolled, { capture: true });
      document.removeEventListener("selectionchange", changed);
      document.removeEventListener("keydown", escape);
    };
  }, [container, read]);
  // Asking ends the selection, so the button does not return after the turn.
  const asking = useMemo<SecondModelView>(
    () => ({
      ...second,
      askOpinion: (itemId, passage) => {
        document.getSelection()?.removeAllRanges();
        setSelected(null);
        second.askOpinion(itemId, passage);
      },
    }),
    [second],
  );
  if (!selected || disabled || !container.current) return null;
  const bounds = container.current.getBoundingClientRect();
  // Above the selection's last line, or below it near the top of the view.
  const above = selected.top - bounds.top > 40;
  const left = Math.max(
    bounds.left + 8,
    Math.min(selected.right - 60, bounds.right - 140),
  );
  return createPortal(
    <div
      className="workspace-passage-opinion"
      style={{
        left,
        top: above ? selected.top - GAP : selected.bottom + GAP,
        transform: above ? "translateY(-100%)" : undefined,
      }}
      // Pressing the button must not clear the selection it acts on.
      onMouseDown={(event) => event.preventDefault()}
    >
      <SecondOpinionButton
        second={asking}
        disabled={disabled}
        selected={selected}
        className="workspace-copy-button"
        onMenu={(open) => {
          choosing.current = open;
          if (!open) read();
        }}
      />
    </div>,
    document.body,
  );
}
