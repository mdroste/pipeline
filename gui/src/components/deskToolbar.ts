import { createContext, useContext } from "react";

/**
 * The desk's top bar, as the project pane sees it. A project page inside a
 * desk puts its section's name and that section's view tabs in the bar, after
 * the project switcher. The sidebar chooses sections; the bar has no picker.
 */
export interface DeskToolbar {
  /** Where the section name and tabs go. Null while the project pane is hidden. */
  slot: HTMLElement | null;
  /** True while the project may not change view. */
  disabled: boolean;
  /** The open conversation is on screen beside the project. */
  conversationShown?: boolean;
}

export const DeskToolbarContext = createContext<DeskToolbar | null>(null);

/** Null outside a desk: the page then keeps its own tab row and heading. */
export const useDeskToolbar = () => useContext(DeskToolbarContext);
