import { useEffect, useState } from "react";
import { formatDuration } from "../../lib/format";

// One clock for every elapsed time on screen, so they all change together.
const listeners = new Set<(now: number) => void>();
let last = 0;
let timer: ReturnType<typeof setInterval> | undefined;

function tick() {
  last = Date.now();
  for (const listener of listeners) listener(last);
}

/** Ticks once a second while someone listens and the window is visible. */
function sync() {
  clearInterval(timer);
  timer = undefined;
  if (listeners.size === 0 || document.visibilityState === "hidden") return;
  tick();
  timer = setInterval(tick, 1000);
}

function listen(listener: (now: number) => void) {
  listeners.add(listener);
  if (listeners.size === 1) {
    document.addEventListener("visibilitychange", sync);
    sync();
  } else listener(timer === undefined ? Date.now() : last);
  return () => {
    listeners.delete(listener);
    if (listeners.size > 0) return;
    document.removeEventListener("visibilitychange", sync);
    sync();
  };
}

/**
 * The current time, refreshed once a second while `running` and the window is
 * visible. A hidden window stops ticking and catches up as soon as it shows.
 */
export function useNow(running: boolean): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => (running ? listen(setNow) : undefined), [running]);
  return now;
}

/**
 * Time from `start` to `end`, or to now while `running`. Only this text
 * redraws each second, not the page around it.
 */
export default function Elapsed({
  start,
  end,
  running,
}: {
  start: number;
  end?: number | null;
  running: boolean;
}) {
  const now = useNow(running && end == null);
  return <>{formatDuration(((end ?? now) - start) / 1000)}</>;
}
