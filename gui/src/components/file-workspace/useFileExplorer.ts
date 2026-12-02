import { useCallback, useEffect, useState } from "react";
import useContainerWidth from "../../hooks/useContainerWidth";

/** A narrow pane borrows the explorer temporarily without changing its wide layout. */
export default function useFileExplorer(initialOpen: boolean) {
  const [root, width] = useContainerWidth<HTMLDivElement>();
  const compact = width !== null && width < 680;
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
