// A native file drop belongs only to the picker under the pointer. Dropping
// reference files must leave the document under review alone, and vice versa.
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { useReviewSetupEnvironment } from "../reviewSetupEnvironment";

export function useReviewDrop(
  receive: (paths: string[]) => void,
  disabled: boolean,
) {
  const environment = useReviewSetupEnvironment();
  const root = useRef<HTMLDivElement>(null);
  const [over, setOver] = useState(false);
  const drop = useEffectEvent((paths: string[]) => {
    if (!disabled && paths.length) receive(paths);
  });
  useEffect(() => {
    let disposed = false;
    let unsubscribe: (() => void) | undefined;
    void environment
      .onFileDrop((event) => {
        if (disposed) return;
        const here =
          event.type !== "leave" &&
          !!root.current?.contains(
            document.elementFromPoint?.(event.x, event.y) ?? null,
          );
        setOver(here && event.type === "over");
        if (here && event.type === "drop") drop(event.paths);
      })
      .then((stop) => {
        if (disposed) stop();
        else unsubscribe = stop;
      });
    return () => {
      disposed = true;
      unsubscribe?.();
    };
  }, [environment]);
  return { root, over: over && !disabled };
}
