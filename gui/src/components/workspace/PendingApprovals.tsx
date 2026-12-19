// Approvals the response is waiting on. The cards sit at the end of the
// transcript, under the message that asked, so a long diff scrolls with the
// conversation instead of a capped strip. When the researcher has scrolled
// away, a small pill above the message box jumps back and focuses the first
// card.
import { useEffect, useState, type ReactNode, type RefObject } from "react";
import { Icon } from "../../ui/icons";

/** The approvals block at the end of the transcript. */
export function ApprovalsBlock({
  blockRef,
  children,
}: {
  blockRef: RefObject<HTMLElement | null>;
  children: ReactNode;
}) {
  return (
    <section
      ref={blockRef}
      className="workspace-approvals"
      aria-label="Waiting for your approval"
    >
      {children}
    </section>
  );
}

/**
 * Whether the block is on screen. Null where the browser cannot say, so the
 * caller falls back to whether the transcript follows the latest message.
 */
export function useOnScreen(
  ref: RefObject<HTMLElement | null>,
  root: RefObject<HTMLElement | null>,
  watching: boolean,
) {
  const [visible, setVisible] = useState<boolean | null>(null);
  useEffect(() => {
    const node = ref.current;
    if (!watching || !node || typeof IntersectionObserver === "undefined") {
      setVisible(null);
      return;
    }
    const observer = new IntersectionObserver(
      ([entry]) => setVisible(Boolean(entry?.isIntersecting)),
      { root: root.current, threshold: 0.01 },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [ref, root, watching]);
  return visible;
}

/**
 * Brings the first approval card into view and focuses it, so a screen reader
 * reads its question first and Tab continues to its choices.
 */
export function revealApprovals(block: HTMLElement | null) {
  const card = block?.querySelector<HTMLElement>('[role="group"]');
  if (!card) return false;
  card.scrollIntoView({ block: "nearest" });
  card.focus({ preventScroll: true });
  return true;
}

/** "1 approval waiting · Review", shown only while the cards are out of view. */
export function ApprovalPill({
  count,
  onReview,
}: {
  count: number;
  onReview: () => void;
}) {
  const waiting =
    count === 1 ? "1 approval waiting" : `${count} approvals waiting`;
  return (
    <div className="workspace-approval-pill-row">
      <button
        type="button"
        className="workspace-approval-pill"
        aria-label={`${waiting}. Review`}
        onClick={onReview}
      >
        <Icon name="warning" className="h-3.5 w-3.5 text-warning" />
        <span>{waiting}</span>
        <span aria-hidden="true">·</span>
        <span className="font-medium">Review</span>
      </button>
    </div>
  );
}
