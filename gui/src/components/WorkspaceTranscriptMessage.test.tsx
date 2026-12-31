import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import TranscriptMessage, {
  TranscriptMarkdown,
} from "./WorkspaceTranscriptMessage";

const footnoted = (id: string) => (
  <TranscriptMessage
    id={id}
    text={"A claim[^1]\n\n[^1]: The source."}
    role="ChatGPT"
    selected={false}
  />
);

it("keeps each message’s footnotes to itself", () => {
  const scroll = vi.fn();
  Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
    configurable: true,
    value: scroll,
  });
  const { container } = render(
    <>
      {footnoted("first")}
      {footnoted("second")}
    </>,
  );
  const ids = [...container.querySelectorAll("[id*='fn-1']")].map(
    (element) => element.id,
  );
  expect(ids.length).toBeGreaterThanOrEqual(2);
  expect(new Set(ids).size).toBe(ids.length);

  // The note in view is this message's, and the app's route stays in the hash.
  const hash = window.location.hash;
  const second = container.querySelector("#workspace-message-second")!;
  fireEvent.click(second.querySelector("a[data-footnote-ref]")!);
  expect(scroll).toHaveBeenCalledOnce();
  expect(second).toContainElement(scroll.mock.contexts[0] as HTMLElement);
  expect(window.location.hash).toBe(hash);
});

it("renders each math form and leaves dollar amounts as text", () => {
  const math = render(
    <TranscriptMarkdown
      text={"Inline \\( \\beta_1 \\) and $x_i$.\n\n\\[ y = \\E[x] \\]"}
    />,
  );
  expect(math.container.querySelectorAll(".katex")).toHaveLength(3);
  const money = render(
    <TranscriptMarkdown text="Costs were $5 to $8 per unit." />,
  );
  expect(money.container.querySelector(".katex")).toBeNull();
  expect(money.container.textContent).toBe("Costs were $5 to $8 per unit.");
});

it("reuses live inline equations without changing the saved rendering", () => {
  const { container, rerender } = render(
    <TranscriptMarkdown text="Start $x^2$" />,
  );
  const expected = render(
    <TranscriptMarkdown text="Start $x^2$" messageId="saved" />,
  );
  for (const text of [
    "Start $x^2$ and $y_i$",
    "Start $x^2$ and $y_i$\n\n$$\nx=z\n$$",
    "$x^2$ and $\\frac{1}{2}$ and $x^2$",
  ]) {
    rerender(<TranscriptMarkdown text={text} />);
    expected.rerender(<TranscriptMarkdown text={text} messageId="saved" />);
    expect(container.innerHTML).toBe(expected.container.innerHTML);
  }
});

it("keeps lists, autolinks and math when a plain reply becomes Markdown", () => {
  const { container, rerender } = render(
    <TranscriptMarkdown text="I found it. Here’s why!" />,
  );
  expect(container.innerHTML).toBe("<p>I found it. Here’s why!</p>");
  rerender(<TranscriptMarkdown text="See www.example.org." />);
  expect(container.querySelector("a")?.textContent).toBe("www.example.org");
  rerender(<TranscriptMarkdown text="1. First" />);
  expect(container.querySelector("ol li")?.textContent).toBe("First");
  rerender(<TranscriptMarkdown text="An estimate of $x$" />);
  expect(container.querySelector(".katex")).not.toBeNull();
  rerender(<TranscriptMarkdown text="All done." />);
  expect(container.innerHTML).toBe("<p>All done.</p>");
});

it("opens Remember this decision from More and gives the focus back", async () => {
  render(
    <TranscriptMessage
      id="answer"
      text="Use the balanced sample."
      role="ChatGPT"
      selected={false}
      workspaceId="p"
      conversationId="c"
      conversationTitle="Sample choice"
    />,
  );
  const more = screen.getByRole("button", { name: "More answer actions" });
  fireEvent.click(more);
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Remember this decision…" }),
  );
  const field = await screen.findByLabelText("Decision to remember");
  await waitFor(() => expect(field).toHaveFocus());
  expect(field).toHaveValue("Use the balanced sample.");
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(more).toHaveFocus());
  expect(screen.queryByLabelText("Decision to remember")).toBeNull();
});
