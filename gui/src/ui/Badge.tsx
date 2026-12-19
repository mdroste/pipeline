/** Status dot with the app-wide attention vocabulary:
 * running = accent (blue in light, gray in dark), needs-you = amber,
 * ok = emerald, error = red.
 *
 * Color is never the only signal. With showLabel the status word sits beside
 * the dot. Without it the dot is an image named by `label`, so screen readers
 * announce it; pass an empty label only when visible text next to the dot
 * already says the same thing, and the dot is then hidden from them. */
export type StatusTone = "running" | "attention" | "ok" | "error" | "idle";
const tones: Record<StatusTone, string> = {
  running: "ui-status--running",
  attention: "ui-status--attention",
  ok: "ui-status--ok",
  error: "ui-status--error",
  idle: "ui-status--idle",
};

export default function Badge({
  kind,
  label,
  showLabel = false,
  className = "",
}: {
  kind: StatusTone;
  label: string;
  /** Runtime owners supply the label and tone; this component owns no state. */
  showLabel?: boolean;
  className?: string;
}) {
  if (showLabel)
    return (
      <span className={`ui-status ${tones[kind]} ${className}`}>
        <i aria-hidden="true" className="ui-status-dot" />
        {label}
      </span>
    );
  const name = label.trim();
  return name ? (
    <span
      role="img"
      aria-label={name}
      className={`ui-status-dot ${tones[kind]} ${className}`}
    />
  ) : (
    <span
      aria-hidden="true"
      className={`ui-status-dot ${tones[kind]} ${className}`}
    />
  );
}
