import { LOADING_DELAY_MS, revealAfter } from "./loadingDelay";

/** The one loading indicator. Always labeled with what is loading. The ring
 * and its label use the muted text color, which passes 4.5:1 in every theme;
 * the track is the hairline color. It fades in after `delay` (300 ms by
 * default), so reads that finish sooner never flash; until then it holds its
 * space and its label is already announced. */
export default function Spinner({
  label = "Loading…",
  inline = false,
  delay = LOADING_DELAY_MS,
}: {
  /** Action-specific ("Loading report…"), never a bare spinner. The default
   * is only a fallback; name what is loading. */
  label?: string;
  /** Inline chip next to content instead of a centered block. */
  inline?: boolean;
  /** Milliseconds before it shows; 0 shows it at once (work the researcher
   * just started, where an immediate sign helps). */
  delay?: number;
}) {
  const reveal = revealAfter(delay);
  const ring =
    "inline-block shrink-0 animate-spin rounded-full border-2 border-line border-t-ink-muted motion-reduce:animate-none";
  if (inline) {
    return (
      <span
        role="status"
        data-reveal-delay={reveal["data-reveal-delay"]}
        style={reveal.style}
        className={`inline-flex items-center gap-2 text-ui-meta text-ink-muted ${reveal.className}`}
      >
        <span aria-hidden="true" className={`h-4 w-4 ${ring}`} />
        {label}
      </span>
    );
  }
  return (
    <div
      role="status"
      data-reveal-delay={reveal["data-reveal-delay"]}
      style={reveal.style}
      className={`flex h-full min-h-24 flex-col items-center justify-center gap-3 text-ink-muted ${reveal.className}`}
    >
      <span aria-hidden="true" className={`h-6 w-6 ${ring}`} />
      <span className="text-ui-meta">{label}</span>
    </div>
  );
}
