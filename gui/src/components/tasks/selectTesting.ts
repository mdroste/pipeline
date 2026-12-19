/** Test helpers for ui/Select in automation tests: open a choice and pick
 * an option by its visible name, as a researcher would. */
import { fireEvent, screen } from "@testing-library/react";

/** Opens `trigger` and clicks the option named `option`. */
export async function choose(trigger: HTMLElement, option: string | RegExp) {
  fireEvent.click(trigger);
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

/** The value a ui/Select shows, for assertions. */
export const selectedValue = (trigger: HTMLElement) =>
  trigger.getAttribute("data-value");

/** The names of a ui/Select's options, read by opening and closing it. */
export function optionNames(trigger: HTMLElement) {
  fireEvent.click(trigger);
  const names = screen
    .getAllByRole("option")
    .map((option) => option.getAttribute("data-label"));
  fireEvent.click(trigger);
  return names;
}
