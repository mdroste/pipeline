import { render, screen, fireEvent } from "@testing-library/react";
import { createRef } from "react";
import { expect, it, vi } from "vitest";
import ReadingArea from "./ConversationReadingArea";
const size = vi.hoisted(() => ({ width: 1100 }));
vi.mock("../../hooks/useContainerWidth", () => ({
  default: () => [createRef(), size.width],
}));
it("keeps the transcript mounted across inspector and width changes and returns focus", () => {
  const close = vi.fn();
  const transcript = <div data-testid="transcript">Answer text</div>;
  const inspector = <input aria-label="Inspector search" />;
  const page = render(
    <>
      <button>Open inspector</button>
      <ReadingArea
        open={false}
        title="Outline"
        inspector={inspector}
        onClose={close}
      >
        {transcript}
      </ReadingArea>
    </>,
  );
  const trigger = screen.getByRole("button", { name: "Open inspector" });
  trigger.focus();
  const node = screen.getByTestId("transcript");
  node.scrollTop = 120;
  const view = (open: boolean) => (
    <>
      <button>Open inspector</button>
      <ReadingArea
        open={open}
        title="Outline"
        inspector={inspector}
        onClose={close}
      >
        {transcript}
      </ReadingArea>
    </>
  );
  page.rerender(view(true));
  expect(node).toBeVisible();
  expect(screen.getByLabelText("Inspector search")).toBeVisible();
  const handle = screen.getByRole("separator", { name: "Resize inspector" });
  fireEvent.keyDown(handle, { key: "ArrowLeft" });
  expect(screen.getByRole("complementary")).toHaveStyle({ width: "368px" });
  size.width = 500;
  page.rerender(view(true));
  expect(node).not.toBeVisible();
  expect(
    screen.getByRole("button", { name: "Return to conversation" }),
  ).toBeVisible();
  page.rerender(view(false));
  expect(screen.getByTestId("transcript")).toBe(node);
  expect(node.scrollTop).toBe(120);
  expect(trigger).toHaveFocus();
});
