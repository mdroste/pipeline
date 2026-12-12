/** Opt in with VITE_PIPELINE_PERF_TRACE=1. Keep only the most recent
 * measurements in the WebView performance timeline, never request data. */
type Operation =
  | "send-pending"
  | "stop-pending"
  | "hydrate"
  | "session-list"
  | "stream-paint"
  | "workspace-entry"
  | "search";

export function startTiming(operation: Operation) {
  if (import.meta.env.VITE_PIPELINE_PERF_TRACE !== "1") return;
  const start = performance.now();
  const name = `pipeline-${operation}`;
  return () => {
    if (performance.getEntriesByName(name, "measure").length >= 256)
      performance.clearMeasures(name);
    performance.measure(name, { start });
  };
}
