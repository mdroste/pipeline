import { useCallback, useEffect, useState } from "react";
import useContainerWidth from "../../hooks/useContainerWidth";

/** Below this pane width the file list overlays the editor. A 1440 px window
 * with the conversation beside the project leaves about this much, and a
 * fixed list there would squeeze the editor into a fourth narrow column. */
const COMPACT_BELOW = 880;

/** A narrow pane borrows the explorer temporarily without changing its wide layout. */
export default function useFileExplorer(initialOpen: boolean) {
  const [root, width] = useContainerWidth<HTMLDivElement>();
  const compact = width !== null && width < COMPACT_BELOW;
  const [preferred, setPreferred] = useState(initialOpen);
  const [overlayOpen, setOverlayOpen] = useState(false);
  useEffect(() => setOverlayOpen(false), [compact]);
  const setOpen = useCallback(
    (open: boolean) => {
      if (compact) setOverlayOpen(open);
      else setPreferred(open);
    },
    [compact],
  );
  const closeOverlay = useCallback(() => setOverlayOpen(false), []);
  return {
    root,
    compact,
    preferred,
    open: compact ? overlayOpen : preferred,
    setOpen,
    closeOverlay,
  };
}
