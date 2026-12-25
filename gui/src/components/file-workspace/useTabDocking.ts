import {
  useRef,
  useState,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";
import {
  moveTab,
  splitOff,
  type FileLayout,
  type SplitDirection,
} from "./fileGroups";
import type { TabDock } from "./useTabReorder";

/** Where a tab dragged off its strip would land. */
type DockTarget =
  | { kind: "group"; group: number; index?: number }
  | { kind: "split"; direction: SplitDirection };
/** The area that lights up under a dragged tab. */
export interface DropHint {
  group: number;
  zone: "strip" | "all" | "right" | "bottom";
}

/** What a file tab does when it is dragged off its strip, and the area to light
 *  up while it is over one. `dockFor` gives one pane's tabs their part of it. */
export function useTabDocking({
  allowSplit,
  shown,
  setFiles,
}: {
  allowSplit: boolean;
  /** The layout on screen, read while a drag moves. */
  shown: RefObject<FileLayout>;
  setFiles: Dispatch<SetStateAction<FileLayout>>;
}) {
  // Dragging a tab off its strip: onto the other pane, or to the right or
  // bottom of the only pane to split it.
  const dockTarget = useRef<DockTarget | null>(null);
  const [dropHint, setDropHint] = useState<DropHint | null>(null);
  const dockAt = (from: number, x: number, y: number): DockTarget | null => {
    const hit = document.elementFromPoint?.(x, y);
    const strip = hit?.closest<HTMLElement>(".file-tabs[data-group]");
    if (strip) {
      const group = Number(strip.dataset.group);
      if (group === from) return null;
      const index = [
        ...strip.querySelectorAll<HTMLElement>(":scope > .file-tab"),
      ].filter((tab) => {
        const box = tab.getBoundingClientRect();
        return box.left + box.width / 2 < x;
      }).length;
      return { kind: "group", group, index };
    }
    const body = hit?.closest<HTMLElement>(".file-group-body[data-group]");
    if (!body) return null;
    const group = Number(body.dataset.group);
    if (shown.current.groups.length > 1)
      return group === from ? null : { kind: "group", group };
    const box = body.getBoundingClientRect();
    const right = (box.right - x) / box.width;
    const bottom = (box.bottom - y) / box.height;
    if (right > 0.5 && bottom > 0.5) return null;
    return {
      kind: "split",
      direction: right <= bottom ? "horizontal" : "vertical",
    };
  };
  const dockFor = (from: number): TabDock | undefined =>
    allowSplit
      ? {
          move: (_, x, y) => {
            const target = dockAt(from, x, y);
            dockTarget.current = target;
            const hint: DropHint | null = !target
              ? null
              : target.kind === "split"
                ? {
                    group: 0,
                    zone:
                      target.direction === "horizontal" ? "right" : "bottom",
                  }
                : {
                    group: target.group,
                    zone: target.index === undefined ? "all" : "strip",
                  };
            setDropHint((old) =>
              old?.group === hint?.group && old?.zone === hint?.zone
                ? old
                : hint,
            );
          },
          end: (path, drop) => {
            const target = dockTarget.current;
            dockTarget.current = null;
            setDropHint(null);
            if (!drop || !target) return;
            setFiles((old) =>
              target.kind === "split"
                ? splitOff(old, path, target.direction)
                : moveTab(old, path, from, target.group, target.index),
            );
          },
        }
      : undefined;
  return { dropHint, dockFor };
}
