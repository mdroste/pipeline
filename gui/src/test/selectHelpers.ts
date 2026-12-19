import { screen, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";

/** The value a ui/Select holds; its trigger keeps it in data-value. */
export const selectValue = (combobox: HTMLElement) =>
  combobox.getAttribute("data-value");

/** Opens a ui/Select, reads its option labels in order, and closes it. */
export async function selectOptionLabels(
  user: UserEvent,
  combobox: HTMLElement,
): Promise<string[]> {
  await user.click(combobox);
  const list = await screen.findByRole("listbox");
  const labels = within(list)
    .getAllByRole("option")
    .map((option) => option.getAttribute("data-label") ?? "");
  await user.keyboard("{Escape}");
  return labels;
}

/** Chooses the option of a ui/Select whose visible label matches. */
export async function chooseOption(
  user: UserEvent,
  combobox: HTMLElement,
  label: string | RegExp,
) {
  await user.click(combobox);
  const list = await screen.findByRole("listbox");
  const option = within(list)
    .getAllByRole("option")
    .find((candidate) => {
      const text = candidate.getAttribute("data-label") ?? "";
      return typeof label === "string" ? text === label : label.test(text);
    });
  if (!option) throw new Error(`No option labelled ${String(label)}`);
  await user.click(option);
}
