// Continuous loading at either end of the transcript window. A sentinel
// that scrolls into view extends the window; a skeleton row stands in while
// an older page is read. Where the browser cannot watch the sentinel, a small
// button does the same.
import { useEffect, useRef, useState, type RefObject } from "react";
import Button from "../../ui/Button";
import Skeleton from "../../ui/Skeleton";

/** Extends the window early enough that the reader rarely waits. */
const PREFETCH_MARGIN = "320px 0px";

export default function TranscriptPager({
  direction,
  root,
  loading = false,
  position,
  onLoad,
}: {
  direction: "earlier" | "newer";
  /** The transcript's scroll container. */
  root: RefObject<HTMLElement | null>;
  loading?: boolean;
  /** Changes whenever the window moves, so a sentinel still in view loads again. */
  position: number;
  onLoad: () => void;
}) {
  const sentinel = useRef<HTMLDivElement>(null);
  const [watched] = useState(() => typeof IntersectionObserver !== "undefined");
  const load = useRef(onLoad);
  load.current = onLoad;
  useEffect(() => {
    const node = sentinel.current;
    if (!watched || !node || loading) return;
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (entry?.isIntersecting) load.current();
      },
      { root: root.current, rootMargin: PREFETCH_MARGIN },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [watched, root, loading, position]);
  const label =
    direction === "earlier"
      ? loading
        ? "Loading earlier messages…"
        : "Show earlier messages"
      : "Show newer messages";
  return (
    <div ref={sentinel} className="workspace-transcript-pager">
      {loading ? (
        <Skeleton label="Loading earlier messages" lines={2} />
      ) : (
        !watched && (
          <Button size="sm" onClick={onLoad}>
            {label}
          </Button>
        )
      )}
    </div>
  );
}
