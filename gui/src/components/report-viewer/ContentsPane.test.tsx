import { useState } from "react";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";
import ContentsPane from "./ContentsPane";

function Host({ compact = false }: { compact?: boolean }) {
  const [open, setOpen] = useState(true);
  return (
    <ContentsPane
      compact={compact}
      open={open}
      setOpen={setOpen}
      summary="1 of 4 decided"
    >
      <button type="button">Introduction</button>
    </ContentsPane>
  );
}
const list = () =>
  screen.queryByRole("navigation", { name: "Table of contents" });

it("closes to a rail beside the text, which takes the focus and opens it again", async () => {
  const user = userEvent.setup();
  render(<Host />);
  expect(list()).toHaveTextContent("Contents1 of 4 decided");
  expect(
    screen.getByRole("separator", { name: "Resize contents" }),
  ).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Hide contents" }));
  expect(list()).toBeNull();
  const rail = screen.getByRole("button", { name: "Show contents" });
  await waitFor(() => expect(rail).toHaveFocus());
  await user.keyboard("{Enter}");
  expect(list()).toHaveTextContent("Introduction");
});

it("folds under its own name in a narrow pane", async () => {
  const user = userEvent.setup();
  render(<Host compact />);
  const toggle = screen.getByRole("button", {
    name: "Contents 1 of 4 decided",
  });
  expect(toggle).toHaveAttribute("aria-expanded", "true");
  expect(list()?.id).toBe(toggle.getAttribute("aria-controls"));
  expect(screen.queryByRole("separator")).toBeNull();
  await user.click(toggle);
  expect(list()).toBeNull();
  expect(toggle).toHaveAttribute("aria-expanded", "false");
  expect(screen.queryByRole("button", { name: "Show contents" })).toBeNull();
});
