export type ProgressTone = "running" | "attention" | "neutral";
const tones: Record<ProgressTone, string> = {
  running: "ui-bar-fill--running",
  attention: "ui-bar-fill--attention",
  neutral: "",
};

/**
 * The one progress bar. Without a `value` it pulses, for work whose end is not
 * known. `running` is for work under way, `attention` for work that is held up,
 * and `neutral` for an amount, such as what is left of an allowance. The number
 * belongs in text beside it.
 */
export default function Progress({
  label,
  value,
  max = 100,
  tone = "running",
  className = "",
}: {
  /** What is progressing, for screen readers. */
  label: string;
  /** Leave out, or null, when the end is not known. */
  value?: number | null;
  max?: number;
  tone?: ProgressTone;
  className?: string;
}) {
  const known = value ?? null;
  const share =
    known === null
      ? 100
      : max > 0
        ? Math.min(100, Math.max(0, (known / max) * 100))
        : 0;
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={known === null ? undefined : 0}
      aria-valuemax={known === null ? undefined : max}
      aria-valuenow={known ?? undefined}
      className={`ui-bar ${className}`}
    >
      <div
        className={`ui-bar-fill ${tones[tone]} ${
          known === null ? "animate-pulse motion-reduce:animate-none" : ""
        }`}
        style={{ width: `${share}%` }}
      />
    </div>
  );
}
