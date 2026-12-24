/** Making the window inert around something, such as an open dialog. */

/** The window's own caption buttons, which must work over everything. */
export const WINDOW_CONTROLS = "[data-window-chrome]";
/** Title bars that move the window. Their own controls stay inert, so a press
 * on one falls through to the bar and still moves the window. */
const DRAG_REGIONS = "[data-tauri-drag-region]";

/**
 * Marks the layer that holds the app's confirmations and notifications. They
 * can appear over any dialog, so one that makes the window inert skips it.
 */
export const ABOVE_DIALOGS = "data-above-dialogs";

/** How many callers hold each element inert. One stays inert until the last of
 * them lets go, in whatever order dialogs close. */
const holds = new Map<HTMLElement, number>();

/**
 * Makes everything in the page inert except `kept`, the caption buttons, and
 * the confirmations layer. What an element holds is left alone when the
 * element is already inert. Returns how to undo it.
 */
export function isolate(kept: Array<HTMLElement | null>): () => void {
  const query = (selector: string) => [
    ...document.querySelectorAll<HTMLElement>(selector),
  ];
  const allowed = [
    ...kept.filter((element) => element !== null),
    ...query(`${WINDOW_CONTROLS}, [${ABOVE_DIALOGS}]`),
  ];
  const dragRegions = query(DRAG_REGIONS);
  const changed: HTMLElement[] = [];
  const visit = (branch: HTMLElement) => {
    if (allowed.includes(branch)) return;
    if (
      allowed.some((element) => branch.contains(element)) ||
      dragRegions.some((element) => branch.contains(element))
    ) {
      for (const child of branch.children)
        if (child instanceof HTMLElement) visit(child);
    } else if (holds.has(branch) || !branch.hasAttribute("inert")) {
      holds.set(branch, (holds.get(branch) ?? 0) + 1);
      branch.setAttribute("inert", "");
      changed.push(branch);
    }
  };
  visit(document.body);
  return () => {
    for (const element of changed.splice(0)) {
      const left = (holds.get(element) ?? 1) - 1;
      if (left > 0) {
        holds.set(element, left);
        continue;
      }
      holds.delete(element);
      element.removeAttribute("inert");
    }
  };
}
