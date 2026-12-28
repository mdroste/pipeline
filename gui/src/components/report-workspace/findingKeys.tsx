// Keyboard triage in Findings. Up and Down (or J and K) move between findings,
// Enter opens one, E shows its first evidence, N goes to its note, and in a
// project A adds it to the revision list and D dismisses it. Keys typed into
// a field, or with a modifier, are left alone.
import type { KeyboardEvent } from "react";
import { moveFocusInList } from "../../ui/listKeys";

const FINDING_TOGGLE = "[data-finding-toggle]";

export interface FindingKeyActions {
  /** The finding a key acts on: the focused row, or the one on show. */
  current: (target: Element) => string | undefined;
  /** Enter on a row beside the detail pane moves into the finding. */
  enter?: (id: string) => void;
  evidence: (id: string) => boolean;
  note: (id: string) => void;
  add?: (id: string) => boolean;
  dismiss?: (id: string) => boolean;
}

const MOVES: Record<string, string> = {
  ArrowDown: "ArrowDown",
  ArrowUp: "ArrowUp",
  Home: "Home",
  End: "End",
  j: "ArrowDown",
  k: "ArrowUp",
};

function toggleOf(root: HTMLElement, id: string): HTMLElement | null {
  return (
    Array.from(root.querySelectorAll<HTMLElement>("[data-review-issue]"))
      .find((row) => row.dataset.reviewIssue === id)
      ?.querySelector<HTMLElement>(FINDING_TOGGLE) ?? null
  );
}

/** Handles a key pressed anywhere in Findings; true when it did something. */
export function handleFindingKey(
  event: KeyboardEvent<HTMLElement>,
  actions: FindingKeyActions,
): boolean {
  if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey)
    return false;
  const target = event.target as Element;
  if (
    !event.currentTarget.contains(target) ||
    target.closest(
      ".finding-toolbar, input, textarea, select, [contenteditable]:not([contenteditable=false]), [role=menu], [role=listbox], [role=combobox], [role=radiogroup]",
    )
  )
    return false;
  const id = actions.current(target);
  const move = MOVES[event.key];
  if (move) {
    // From inside a finding, move relative to its row.
    if (!target.matches(FINDING_TOGGLE) && id)
      toggleOf(event.currentTarget, id)?.focus({ preventScroll: true });
    return moveFocusInList(
      {
        nativeEvent: event.nativeEvent,
        keyCode: event.keyCode,
        target: event.target,
        currentTarget: event.currentTarget,
        key: move,
        metaKey: false,
        ctrlKey: false,
        altKey: false,
        preventDefault: () => event.preventDefault(),
      } as KeyboardEvent<HTMLElement>,
      FINDING_TOGGLE,
    );
  }
  if (!id) return false;
  const done = (handled: boolean | void) => {
    if (handled === false) return false;
    event.preventDefault();
    return true;
  };
  switch (event.key.toLowerCase()) {
    case "enter":
      return actions.enter && target.matches(FINDING_TOGGLE)
        ? done(actions.enter(id))
        : false;
    case "e":
      return done(actions.evidence(id));
    case "n":
      return done(actions.note(id));
    case "a":
      return actions.add ? done(actions.add(id)) : false;
    case "d":
      return actions.dismiss ? done(actions.dismiss(id)) : false;
    default:
      return false;
  }
}

/** The keyboard help in the Findings toolbar. */
export function FindingKeyHint({ revisions }: { revisions: boolean }) {
  return (
    <p className="finding-keys" aria-label="Keyboard shortcuts">
      <span>
        <kbd>↑</kbd>
        <kbd>↓</kbd>or <kbd>J</kbd>
        <kbd>K</kbd>move
      </span>
      <span>
        <kbd>Enter</kbd>open
      </span>
      <span>
        <kbd>E</kbd>evidence
      </span>
      <span>
        <kbd>N</kbd>note
      </span>
      {revisions && (
        <>
          <span>
            <kbd>A</kbd>add to revision list
          </span>
          <span>
            <kbd>D</kbd>dismiss
          </span>
        </>
      )}
    </p>
  );
}
