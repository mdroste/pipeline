import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import ConversationNotices from "./ConversationNotices";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const REFUSED =
  "Confirm the Claude plan notice before Pipeline uses your Claude plan. Open Settings → Models → Anthropic and select the box that begins “I understand”. No request was sent.";

function show(error: string) {
  const onDismissError = vi.fn();
  render(
    <ConversationNotices
      notice={null}
      warnings={[]}
      error={error}
      onDismissError={onDismissError}
    />,
  );
  return onDismissError;
}
const notice = () =>
  screen.findByRole("dialog", {
    name: "Before Pipeline uses your Claude plan",
  });

beforeEach(() => {
  invoke.mockReset().mockResolvedValue(undefined);
});

it("lets a message refused for the Claude plan notice confirm it in place", async () => {
  const user = userEvent.setup();
  const dismissed = show(REFUSED);
  await user.click(screen.getByRole("button", { name: "Review notice" }));
  await user.click(
    within(await notice()).getByRole("button", { name: "I understand" }),
  );
  await waitFor(() => expect(dismissed).toHaveBeenCalledOnce());
  expect(invoke).toHaveBeenCalledWith("save_settings", {
    settings: { claude_plan_notice: 1 },
  });
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("saves nothing for Not now and keeps the refusal", async () => {
  const user = userEvent.setup();
  const dismissed = show(REFUSED);
  await user.click(screen.getByRole("button", { name: "Review notice" }));
  await user.click(
    within(await notice()).getByRole("button", { name: "Not now" }),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole("alert")).toHaveTextContent("Confirm the Claude");
  expect(invoke).not.toHaveBeenCalled();
  expect(dismissed).not.toHaveBeenCalled();
});

it("keeps the notice open when the answer could not be saved", async () => {
  const user = userEvent.setup();
  invoke.mockRejectedValue(new Error("The disk is full."));
  const dismissed = show(REFUSED);
  await user.click(screen.getByRole("button", { name: "Review notice" }));
  const dialog = await notice();
  await user.click(
    within(dialog).getByRole("button", { name: "I understand" }),
  );
  expect(await within(dialog).findByRole("alert")).toHaveTextContent(
    "Couldn’t save your answer. The disk is full.",
  );
  expect(dismissed).not.toHaveBeenCalled();
});

it("offers no notice beside another error", () => {
  show("Claude could not complete this turn");
  expect(screen.queryByRole("button", { name: "Review notice" })).toBeNull();
});
