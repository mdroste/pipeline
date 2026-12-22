/**
 * Which workflow the designer should open next, for links such as the
 * Gallery's "Open in designer" that name a workflow New review is not using.
 * The designer reads the request when it loads and clears it once that
 * workflow is open; without one it opens the workflow New review uses.
 */
let requested: string | null = null;

export function requestDesign(id: string) {
  requested = id;
}

export function requestedDesign(): string | null {
  return requested;
}

/** Forget the request once it has been honored. */
export function clearRequestedDesign(id: string) {
  if (requested === id) requested = null;
}
