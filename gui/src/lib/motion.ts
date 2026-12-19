// Motion preferences for scrolling and animation started from script. The
// CSS reduced-motion rule in App.css covers stylesheet animation and
// scroll-behavior, but not scrollIntoView or scrollTo calls that pass
// behavior: "smooth" themselves; those use scrollBehavior() instead.

/** True when the researcher asked the system for reduced motion. */
export function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false)
  );
}

/** "smooth", or "auto" (an instant jump) under reduced motion. */
export function scrollBehavior(): ScrollBehavior {
  return prefersReducedMotion() ? "auto" : "smooth";
}
