// Dragging a file row out of the tree, for a conversation to pick it up: the
// file's name follows the pointer, and the drag reports move, drop or cancel.
import type { PointerEvent } from "react";
import type { ProjectFileDrag } from "../../lib/appEvents";
import { baseName } from "../../lib/fileTree";
import { followPointerDrag } from "../../lib/pointerDrag";

export function dragFileOut(
  path: string,
  event: PointerEvent<HTMLElement>,
  onFileDrag: ((drag: ProjectFileDrag) => void) | undefined,
) {
  if (
    !onFileDrag ||
    event.button !== 0 ||
    !event.isPrimary ||
    event.ctrlKey ||
    event.metaKey ||
    event.shiftKey
  )
    return;
  if ((event.target as Element).closest(".file-browser-row-menu")) return;
  const tag = document.createElement("div");
  tag.className = "file-drag-label";
  tag.textContent = baseName(path);
  const report = (phase: ProjectFileDrag["phase"], x = 0, y = 0) =>
    onFileDrag({ paths: [path], phase, x, y });
  followPointerDrag(event, {
    start: () => {
      document.body.append(tag);
      return true;
    },
    move: (e) => {
      tag.style.transform = `translate(${e.clientX + 14}px, ${e.clientY + 10}px)`;
      report("move", e.clientX, e.clientY);
    },
    end: (drop, e) => {
      tag.remove();
      if (drop && e) report("drop", e.clientX, e.clientY);
      else report("cancel");
    },
  });
}
