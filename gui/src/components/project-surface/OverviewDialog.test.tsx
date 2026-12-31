import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import OverviewDialog from "./OverviewDialog";

afterEach(cleanup);

it("keeps a closed panel in the page without reading as an open modal", () => {
  const panel = (open: boolean) => (
    <OverviewDialog title="Brief" open={open} onClose={() => {}}>
      <textarea aria-label="Draft" defaultValue="kept" />
    </OverviewDialog>
  );
  const { rerender } = render(panel(true));
  expect(screen.getByRole("dialog", { name: "Brief" })).toHaveAttribute(
    "aria-modal",
    "true",
  );
  rerender(panel(false));
  // The draft survives closing, but shortcut and background-sync guards that
  // look for an open modal must not find this one.
  expect(screen.getByDisplayValue("kept")).not.toBeVisible();
  expect(
    document.querySelector('[role="dialog"], [aria-modal="true"]'),
  ).toBeNull();
});

it("describes the dialog under its title and disables its actions while busy", () => {
  const panel = (busy: boolean) => (
    <OverviewDialog
      title="Theory"
      description="2 lemmas"
      footer={<button>Save</button>}
      open
      busy={busy}
      onClose={() => {}}
    >
      <p>Body</p>
    </OverviewDialog>
  );
  const { rerender } = render(panel(false));
  expect(
    screen.getByRole("dialog", { name: "Theory" }),
  ).toHaveAccessibleDescription("2 lemmas");
  expect(screen.getByRole("button", { name: "Save" })).toBeEnabled();
  rerender(panel(true));
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Close panel" })).toBeEnabled();
});
