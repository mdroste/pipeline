import { LOADING_DELAY_MS, revealAfter } from "./loadingDelay";

const WIDTHS = ["92%", "78%", "86%", "64%"];

/** A placeholder for content that is loading, labeled with what is loading.
 * Like Spinner, it fades in after `delay` and holds its space until then. */
export default function Skeleton({
  label,
  lines = 3,
  className = "",
  delay = LOADING_DELAY_MS,
}: {
  label: string;
  lines?: number;
  className?: string;
  /** Milliseconds before it shows; 0 shows it at once. */
  delay?: number;
}) {
  const reveal = revealAfter(delay);
  return (
    <div
      role="status"
      aria-label={label}
      data-reveal-delay={reveal["data-reveal-delay"]}
      style={reveal.style}
      className={`space-y-2 ${reveal.className} ${className}`}
    >
      {Array.from({ length: lines }, (_, index) => (
        <div
          key={index}
          aria-hidden="true"
          style={{ width: WIDTHS[index % WIDTHS.length] }}
          className="h-3 animate-ui-shimmer rounded-ui-sm bg-[linear-gradient(90deg,var(--ui-sunken)_25%,var(--ui-border)_45%,var(--ui-sunken)_65%)] bg-[length:200%_100%]"
        />
      ))}
    </div>
  );
}
