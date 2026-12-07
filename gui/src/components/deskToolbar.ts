import { createContext, useContext } from "react";

/**
 * The desk's top bar, as the project pane sees it. A project page inside a
 * desk puts its section tabs in the bar, beside the project's name, and drops
 * its own copy of that name.
 */
export interface DeskToolbar {
  /** Where the section tabs go. Null while the project pane is hidden. */
  slot: HTMLElement | null;
  /** True while the project may not change view. */
  disabled: boolean;
}

export const DeskToolbarContext = createContext<DeskToolbar | null>(null);

/** Null outside a desk: the page then keeps its own tab row and heading. */
export const useDeskToolbar = () => useContext(DeskToolbarContext);
