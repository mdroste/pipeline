import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { chooseOption } from "../test/selectHelpers";
import WorkspaceConversationOutline, {
  type ConversationEntry,
} from "./WorkspaceConversationOutline";

it("distinguishes unread pages from a completed search and preserves the query on loading them", () => {
  const older = vi.fn();
  const props = {
    entries: [],
    selectedId: null,
    onJump: vi.fn(),
    onClose: vi.fn(),
  };
  const view = render(
    <WorkspaceConversationOutline {...props} onOlder={older} />,
  );
  fireEvent.change(screen.getByLabelText("Search prompts and responses"), {
    target: { value: "unique" },
  });
  expect(screen.getByText("No matches in loaded history.")).toBeInTheDocument();
  fireEvent.click(
    screen.getByRole("button", { name: "Search older messages" }),
  );
  expect(older).toHaveBeenCalledOnce();
  view.rerender(
    <WorkspaceConversationOutline
      {...props}
      entries={[{ id: "old", role: "You", text: "unique" }]}
    />,
  );
  expect(
    screen.getByRole("button", { name: /Prompt.*unique/ }),
  ).toBeInTheDocument();
});

it("pages a large outline and searches response bodies beyond the visible page", async () => {
  const user = userEvent.setup();
  const entries: ConversationEntry[] = Array.from(
    { length: 302 },
    (_, index) => ({
      id: String(index),
      text:
        index === 301
          ? "A distinctive comparative static"
          : `Discussion ${index}`,
      role: index % 2 ? "ChatGPT" : "You",
    }),
  );
  const jump = vi.fn();
  render(
    <WorkspaceConversationOutline
      entries={entries}
      selectedId={null}
      onJump={jump}
      onClose={vi.fn()}
    />,
  );
  const nav = within(
    screen.getByRole("navigation", { name: "Prompts and responses" }),
  );
  expect(nav.getAllByRole("button")).toHaveLength(100);
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  expect(nav.getAllByRole("button")).toHaveLength(100);
  const messageType = () =>
    screen.getByRole("combobox", { name: "Outline message type" });
  await chooseOption(user, messageType(), "Responses only");
  fireEvent.change(screen.getByLabelText("Search prompts and responses"), {
    target: { value: "DISTINCTIVE" },
  });
  fireEvent.click(nav.getByRole("button", { name: /302 · Response/ }));
  expect(jump).toHaveBeenCalledWith("301");
  await chooseOption(user, messageType(), "Prompts only");
  expect(screen.getByText("No matches.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Clear filters" }));
  expect(screen.getByLabelText("Search prompts and responses")).toHaveValue("");
  expect(nav.getAllByRole("button")).toHaveLength(100);
});
