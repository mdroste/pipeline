// Keys in the reading of a paper, as Findings has them: J and K move between
// cards, and Enter takes the first choice of the one that has the keyboard.
// Keys typed into a field, or with a modifier, are left alone. The arrow keys
// scroll, because a paragraph can be taller than the window. The View control
// uses only those, so J and K go on from there too.
import type { KeyboardEvent } from "react";

/** A card or a cut that J and K stop at. */
export const READING_CARD = "[data-reading-card]";
/** Marks a card's choices; the first in the page is the one Enter takes. */
const CHOICE = "[data-choice]:not(:disabled)";

/** The card after or before `from`, which can be a card, something in one, or a
 *  heading between two. */
function move(root: HTMLElement, from: HTMLElement, by: 1 | -1) {
  const cards = Array.from(root.querySelectorAll<HTMLElement>(READING_CARD));
  const at = cards.findIndex((card) => card.contains(from));
  const beyond = (card: HTMLElement) =>
    from.compareDocumentPosition(card) &
    (by === 1
      ? Node.DOCUMENT_POSITION_FOLLOWING
      : Node.DOCUMENT_POSITION_PRECEDING);
  const next =
    at >= 0
      ? cards[at + by]
      : by === 1
        ? cards.find(beyond)
        : cards.reverse().find(beyond);
  next?.focus({ preventScroll: true });
  next?.scrollIntoView?.({ block: "nearest" });
}

/** Handles a key pressed anywhere in the report; true when it did something.
 *  `step` replaces moving through the cards on the page. */
export function handleReadingKey(
  event: KeyboardEvent<HTMLElement>,
  step?: (by: 1 | -1) => void,
): boolean {
  if (
    event.defaultPrevented ||
    event.nativeEvent.isComposing ||
    event.metaKey ||
    event.ctrlKey ||
    event.altKey
  )
    return false;
  const target = event.target as HTMLElement;
  if (
    target.closest(
      "input, textarea, select, [contenteditable]:not([contenteditable=false]), [role=menu], [role=listbox], [role=combobox], [role=dialog]",
    )
  )
    return false;
  const key = event.key.toLowerCase();
  if (key === "j" || key === "k") {
    const by = key === "j" ? 1 : -1;
    event.preventDefault();
    if (step) step(by);
    else move(event.currentTarget, target, by);
    return true;
  }
  if (key !== "enter" || !target.matches(READING_CARD)) return false;
  const choice = target.querySelector<HTMLElement>(CHOICE);
  if (!choice) return false;
  event.preventDefault();
  choice.click();
  return true;
}

/** Puts the keyboard on the card `id`, once a decision has redrawn it. The
 *  pressed button is gone by then. */
export function focusCard(id: string, scroll = false) {
  requestAnimationFrame(() => {
    const card = document.getElementById(id);
    if (!card || card.contains(document.activeElement)) return;
    card.focus({ preventScroll: true });
    if (scroll) card.scrollIntoView?.({ block: "nearest" });
  });
}
