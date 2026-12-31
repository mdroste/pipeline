import { describe, it, expect, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import AddStepDialog from "./AddStepDialog";
import type { AutoReviewCatalog } from "../../lib/reviewCatalogTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

describe("AddStepDialog backdrop", () => {
  it("closes on a press that starts on the backdrop", () => {
    const onCancel = vi.fn();
    render(<AddStepDialog onCreate={vi.fn()} onCancel={onCancel} />);
    const overlay = screen.getByRole("dialog", { name: "Add step" })
      .parentElement as HTMLElement;

    fireEvent.mouseDown(overlay);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("keeps the draft when a drag started inside the dialog releases over the backdrop", () => {
    const onCancel = vi.fn();
    render(<AddStepDialog onCreate={vi.fn()} onCancel={onCancel} />);
    const overlay = screen.getByRole("dialog", { name: "Add step" })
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
    { id: "art", label: "Art", roles: [role("prints", "Prints")] },
    {
      id: "economics",
      label: "Economics",
      roles: [role("macro", "Macroeconomics")],
    },
    { id: "history", label: "History", roles: [role("archives", "Archives")] },
  ],
  methodFamilies: [],
};

describe("AddStepDialog specialists", () => {
  it("chooses a discipline and marks the chosen specialist", async () => {
    invoke.mockResolvedValue(catalog);
    const user = userEvent.setup();
    const onCreate = vi.fn();
    render(<AddStepDialog onCreate={onCreate} onCancel={vi.fn()} />);
    await user.click(screen.getByRole("tab", { name: "Specialist" }));
    const discipline = (name: RegExp) => screen.getByRole("button", { name });
    expect(
      await screen.findByRole("button", { name: "Macroeconomics" }),
    ).toBeInTheDocument();
    expect(discipline(/^Economics/)).toHaveAttribute("aria-current", "true");
    await user.click(discipline(/^History/));
    expect(
      screen.queryByRole("button", { name: "Macroeconomics" }),
    ).not.toBeInTheDocument();
    const card = screen.getByRole("button", { name: "Archives" });
    expect(card).toHaveAttribute("aria-pressed", "false");
    await user.click(card);
    expect(card).toHaveAttribute("aria-pressed", "true");
    expect(card).toHaveTextContent("Out of scope: out of scope.");
    await user.click(screen.getByRole("button", { name: "Copy step" }));
    expect(onCreate).toHaveBeenCalledWith(
      expect.objectContaining({ mode: "adaptive", templateId: "archives" }),
    );
  });
  it("offers Retry when the catalog does not load", async () => {
    invoke.mockRejectedValueOnce(new Error("no catalog"));
    invoke.mockResolvedValue(catalog);
    const user = userEvent.setup();
    render(<AddStepDialog onCreate={vi.fn()} onCancel={vi.fn()} />);
    await user.click(screen.getByRole("tab", { name: "Specialist" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("no catalog");
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(
      await screen.findByRole("button", { name: "Macroeconomics" }),
    ).toBeInTheDocument();
  });
});
