import type { CSSProperties } from "react";

/** How long a loading indicator waits before it shows. Most local reads
 *  finish sooner, so a fast pane switch never flashes a spinner. */
export const LOADING_DELAY_MS = 300;

/**
 * Props that keep a loading indicator invisible for `delay` milliseconds and
 * then fade it in, with CSS only. The element is in the page from the first
 * frame: it holds its space (no layout jump), its role="status" and label
 * reach assistive technology at once, and tests find it immediately. A delay
 * of 0 shows it at once.
 */
export function revealAfter(delay: number = LOADING_DELAY_MS): {
  className: string;
  style?: CSSProperties;
  "data-reveal-delay": number;
} {
  if (delay <= 0) return { className: "", "data-reveal-delay": 0 };
  return {
    className: "animate-ui-reveal",
    style: { animationDelay: `${delay}ms` },
    "data-reveal-delay": delay,
  };
}
