import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import RememberDecision from "./RememberDecision";
const createNote = vi.hoisted(() => vi.fn().mockResolvedValue({}));
vi.mock("../lib/workbench/researchClient", () => ({
  researchClient: { createNote },
}));
it("saves an explicitly edited decision as a proposal with transcript provenance", async () => {
  const form = (openRequest: number) => (
    <RememberDecision
      workspaceId="p"
      conversationTitle="Sample choice"
      text="Long response"
      openRequest={openRequest}
    />
  );
  const { rerender } = render(form(0));
  expect(screen.queryByLabelText("Decision to remember")).toBeNull();
  rerender(form(1));
  expect(createNote).not.toHaveBeenCalled();
  fireEvent.change(screen.getByLabelText("Decision to remember"), {
    target: { value: "Use the balanced sample" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save proposed note" }));
  await waitFor(() =>
    expect(createNote).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: "p",
        state: "proposed",
        pinned: false,
        body: "Use the balanced sample\n\nFrom the conversation “Sample choice”.",
      }),
    ),
  );
  expect(await screen.findByRole("status")).toHaveTextContent(
    "Saved to suggested project notes for your review.",
  );
});
