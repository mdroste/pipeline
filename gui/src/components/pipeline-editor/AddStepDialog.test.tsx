import { describe, it, expect, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import AddStepDialog from "./AddStepDialog";
import { chooseOption, selectValue } from "../../test/selectHelpers";
import type { AutoReviewCatalog } from "../../lib/reviewCatalogTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

describe("AddStepDialog backdrop", () => {
  it("closes on a press that starts on the backdrop", () => {
    const onCancel = vi.fn();
    render(<AddStepDialog onCreate={vi.fn()} onCancel={onCancel} />);
    const overlay = screen.getByRole("dialog", { name: "Add review step" })
      .parentElement as HTMLElement;

    fireEvent.mouseDown(overlay);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("keeps the draft when a drag started inside the dialog releases over the backdrop", () => {
    const onCancel = vi.fn();
    render(<AddStepDialog onCreate={vi.fn()} onCancel={onCancel} />);
    const overlay = screen.getByRole("dialog", { name: "Add review step" })
      .parentElement as HTMLElement;
    const nameField = screen.getByRole("textbox", { name: "Step name" });

    // A text-selection drag: press inside a field, release over the backdrop.
    // The browser then dispatches click on the overlay (their common ancestor).
    fireEvent.mouseDown(nameField);
    fireEvent.mouseUp(overlay);
    fireEvent.click(overlay);
    expect(onCancel).not.toHaveBeenCalled();
  });
});

const role = (id: string, label: string) => ({
  id,
  label,
  level: "subfield" as const,
  description: `${label} description.`,
  exclusions: "out of scope.",
});
const catalog: AutoReviewCatalog = {
  contract: "auto-review-v2",
  revision: "sha256:test",
  subjectCount: 2,
  methodCount: 0,
  genreCount: 0,
  disciplines: [
    {
      id: "economics",
      label: "Economics",
      roles: [role("macro", "Macroeconomics")],
    },
    { id: "history", label: "History", roles: [role("archives", "Archives")] },
  ],
  methodFamilies: [],
};

describe("AddStepDialog adaptive agents", () => {
  it("chooses a discipline and marks the chosen specialist", async () => {
    invoke.mockResolvedValue(catalog);
    const user = userEvent.setup();
    const onCreate = vi.fn();
    render(<AddStepDialog onCreate={onCreate} onCancel={vi.fn()} />);
    await user.click(screen.getByRole("tab", { name: "Adaptive agent" }));
    const discipline = await screen.findByRole("combobox", {
      name: "Subject discipline",
    });
    expect(selectValue(discipline)).toBe("economics");
    await chooseOption(user, discipline, "History (1)");
    expect(
      screen.queryByRole("button", { name: "Macroeconomics" }),
    ).not.toBeInTheDocument();
    const card = screen.getByRole("button", { name: "Archives" });
    expect(card).toHaveAttribute("aria-pressed", "false");
    await user.click(card);
    expect(card).toHaveAttribute("aria-pressed", "true");
    await user.click(screen.getByRole("button", { name: "Copy step" }));
    expect(onCreate).toHaveBeenCalledWith(
      expect.objectContaining({ mode: "adaptive", templateId: "archives" }),
    );
  });
});
