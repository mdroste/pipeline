import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import ModelPicker from "./ModelPicker";
import type { ModelCatalog } from "../lib/reviewModelTypes";
const catalog = {
  provider: "codex",
  models: Array.from({ length: 8 }, (_, i) => ({
    id: `model-${i}`,
    display_name: `Model ${i}`,
    description: `Details for model ${i}`,
    deprecated: false,
    is_default: i === 0,
  })),
  roles: [],
} as unknown as ModelCatalog;
it("searches long catalogs, selects by keyboard, and returns focus to the trigger", async () => {
  const user = userEvent.setup();
  const change = vi.fn();
  render(
    <ModelPicker
      label="Review model"
      value="model-1"
      catalog={catalog}
      onChange={change}
    />,
  );
  const trigger = screen.getByRole("combobox", { name: "Review model" });
  await user.click(trigger);
  await user.type(
    screen.getByRole("textbox", { name: "Search models" }),
    "Model 7",
  );
  expect(
    screen.queryByRole("option", { name: "Model 1" }),
  ).not.toBeInTheDocument();
  await user.keyboard("{ArrowDown}{Enter}");
  expect(change).toHaveBeenCalledWith("model-7");
  expect(trigger).toHaveFocus();
  expect(trigger).toHaveAttribute("aria-expanded", "false");
  await user.click(trigger);
  await user.keyboard("{Escape}");
  expect(trigger).toHaveFocus();
});
