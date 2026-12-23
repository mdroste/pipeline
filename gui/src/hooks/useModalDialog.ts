import { useEffect, useRef, type RefObject } from "react";

const activeDialogs: HTMLElement[] = [];

/**
 * Marks the layer that holds the app's confirmations and notifications. They
 * can appear over any dialog, so one that makes the window inert skips it.
 */
export const ABOVE_DIALOGS = "data-above-dialogs";

/**
 * Puts a dialog on top of the stack, so the ones below leave Escape and Tab to
 * it. Returns how to take it off again.
 */
export function stackDialog(element: HTMLElement): () => void {
  activeDialogs.push(element);
  return () => {
    const position = activeDialogs.indexOf(element);
    if (position >= 0) activeDialogs.splice(position, 1);
  };
}

const FOCUSABLE = [
  "button:not([disabled])",
  "[href]",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "[tabindex]:not([tabindex='-1'])",
].join(",");

/**
 * Shared keyboard/focus behavior for blocking dialogs.
 *
 * The dialog component supplies the ARIA role and label. This hook focuses the
 * requested/first control, traps Tab within the dialog, closes on Escape, and
 * restores focus to the control that opened it.
 */
export default function useModalDialog<T extends HTMLElement>(
  onClose: () => void,
  active = true,
  inertBackground = false,
  /** A guided interaction can include a specific control outside the dialog. */
  externalFocusSelector?: string,
): RefObject<T | null> {
  const dialogRef = useRef<T>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  const externalFocusRef = useRef(externalFocusSelector);
  externalFocusRef.current = externalFocusSelector;

  useEffect(() => {
    const element = dialogRef.current;
    if (!active || !element) return;
    const unstack = stackDialog(element);
    const isTopmost = () => activeDialogs[activeDialogs.length - 1] === element;
    const previousFocus =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    const inertSiblings: Array<{ element: HTMLElement; wasInert: boolean }> =
      [];
    if (inertBackground) {
      // Inert siblings along the whole ancestor path, never the dialog itself.
      // Remember existing values so closing the modal does not enable content
      // that was already disabled by its owner.
      let branch: HTMLElement | null = dialogRef.current;
      while (branch?.parentElement) {
        for (const sibling of branch.parentElement.children) {
          if (sibling === branch || !(sibling instanceof HTMLElement)) continue;
          if (sibling.hasAttribute(ABOVE_DIALOGS)) continue;
          inertSiblings.push({
            element: sibling,
            wasInert: sibling.hasAttribute("inert"),
          });
          sibling.setAttribute("inert", "");
        }
        branch = branch.parentElement;
        if (branch === document.body) break;
      }
    }
    const externalTarget = () =>
      externalFocusRef.current
        ? document.querySelector<HTMLElement>(externalFocusRef.current)
        : null;
    const focusable = (dialog: HTMLElement) => {
      const external = externalTarget();
      return [
        ...(external && !dialog.contains(external) ? [external] : []),
        ...dialog.querySelectorAll<HTMLElement>(FOCUSABLE),
      ].filter(
        (control) =>
          !control.matches(":disabled") &&
          !control.closest('[hidden], [inert], [aria-hidden="true"]') &&
          getComputedStyle(control).display !== "none" &&
          getComputedStyle(control).visibility !== "hidden",
      );
    };
    const focusInitial = window.setTimeout(() => {
      const dialog = dialogRef.current;
      if (!dialog || !isTopmost()) return;
      const target =
        focusable(dialog).find((control) =>
          control.hasAttribute("data-autofocus"),
        ) ??
        focusable(dialog)[0] ??
        dialog;
      target.focus();
    }, 0);

    const onKeyDown = (event: KeyboardEvent) => {
      const dialog = dialogRef.current;
      if (!dialog || !isTopmost()) return;
      // That Escape belongs to the input method, cancelling its composition.
      if (event.isComposing || event.keyCode === 229) return;
      if (event.key === "Escape") {
        event.preventDefault();
        closeRef.current();
        return;
      }
      if (event.key !== "Tab") return;
      const controls = focusable(dialog);
      if (controls.length === 0) {
        event.preventDefault();
        dialog.focus();
        return;
      }
      const first = controls[0];
      const last = controls[controls.length - 1];
      const activeElement = document.activeElement;
      const outside =
        !dialog.contains(activeElement) && activeElement !== externalTarget();
      if (event.shiftKey && (activeElement === first || outside)) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && (activeElement === last || outside)) {
        event.preventDefault();
        first.focus();
      }
    };

    document.addEventListener("keydown", onKeyDown);
    return () => {
      const restoreFocus = isTopmost();
      unstack();
      window.clearTimeout(focusInitial);
      document.removeEventListener("keydown", onKeyDown);
      for (const { element, wasInert } of inertSiblings) {
        if (!wasInert) element.removeAttribute("inert");
      }
      if (restoreFocus && previousFocus?.isConnected) previousFocus.focus();
    };
  }, [active, inertBackground]);

  return dialogRef;
}
