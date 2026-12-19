// A round button that floats above the message box while the newest message
// is out of view. It sits outside the scrolling, selectable transcript, and a
// dot (also in its name) says new text arrived since it appeared.
import { useEffect, useRef, useState } from "react";
import type { StreamStore } from "../../hooks/workspace/streamStore";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";

export default function JumpToLatest({
  stream,
  total,
  onJump,
}: {
  stream: StreamStore;
  /** Messages in the conversation; a larger count means a new one arrived. */
  total: number;
  onJump: () => void;
}) {
  const [fresh, setFresh] = useState(false);
  const shown = useRef(total);
  useEffect(
    () =>
      stream.subscribe(() => {
        if (stream.get()) setFresh(true);
      }),
    [stream],
  );
  useEffect(() => {
    if (total > shown.current) setFresh(true);
  }, [total]);
  return (
    <div className="workspace-latest-control">
      <IconButton
        label={fresh ? "Jump to latest (new text)" : "Jump to latest"}
        size="sm"
        className="workspace-latest-button"
        onClick={onJump}
      >
        <Icon name="chevron-down" />
        {fresh && <span className="workspace-latest-dot" aria-hidden="true" />}
      </IconButton>
    </div>
  );
}
