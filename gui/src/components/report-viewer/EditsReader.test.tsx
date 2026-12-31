import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DocumentEdit, EditSet } from "../../lib/reviewTypes";
import EditsReader from "./EditsReader";

const invoke = vi.hoisted(() => vi.fn());
const notify = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../DialogService", async (original) => ({
  ...(await original<typeof import("../DialogService")>()),
  notify,
}));

const writeText = vi.fn(async (_text: string) => undefined);
let saved = "{}";
beforeEach(() => {
  vi.clearAllMocks();
  saved = "{}";
  invoke.mockImplementation(async (command: string) =>
    command === "get_annotations" ? saved : undefined,
  );
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText },
  });
  HTMLElement.prototype.scrollIntoView = vi.fn();
});

const edit = (fields: Partial<DocumentEdit>): DocumentEdit => ({
  id: "e1",
  location: "Section 1, p. 5",
  page: 5,
  section: "Section 1",
  original: "The estimates that we find are large in size.",
  replacement: "The estimates are large.",
  reason: "Two phrases add nothing.",
  check: "",
  ...fields,
});

const set = (fields: Partial<EditSet> = {}): EditSet => ({
  schema_version: 1,
  source_step_id: "declaude_report",
  source_hash: "",
  edits: [
    edit({ title: "Pads the result", kind: "Packed sentence" }),
    edit({
      id: "e2",
      page: 9,
      section: "Section 3",
      original: "This repeats the claim.",
      replacement: undefined,
      optional: true,
      requires: ["e1"],
      retained: [{ page: 4, text: "The claim." }],
    }),
  ],
  repeats: [{ text: "Owners bear the tax.", count: 3, pages: [1, 4, 4] }],
  questions: [
    {
      page: 2,
      section: "Introduction",
      original: "Shares rose.",
      question: "Which shares?",
    },
  ],
  brief: { style: "Internal style brief" },
  ...fields,
});

const card = (number: number) =>
  screen.getByRole("article", { name: new RegExp(`^Edit ${number},`) });

describe("EditsReader", () => {
  it("shows each edit with its changes, place and reason, and no internal brief", () => {
    render(<EditsReader set={set()} runId={null} />);
    const first = card(1);
    expect(first).toHaveTextContent("Edit 1");
    expect(
      within(first).getByRole("heading", { name: "Pads the result" }),
    ).toBeVisible();
    expect(first.querySelector("del")).toHaveTextContent("that we find");
    expect(first).toHaveTextContent("Two phrases add nothing.");
    // An edit without a title is named by its place and has no empty heading.
    const second = card(2);
    expect(within(second).queryByRole("heading")).toBeNull();
    expect(second).toHaveTextContent("Optional");
    expect(second.querySelector("del")).toHaveTextContent(
      "This repeats the claim.",
    );
    expect(
      within(second).queryByRole("button", { name: "Copy new text" }),
    ).toBeNull();
    expect(screen.queryByText("Internal style brief")).toBeNull();
    expect(screen.getByText("Which shares?")).toBeVisible();
  });

  it("opens passages, repeats and questions where they are", async () => {
    const onOpen = vi.fn();
    render(<EditsReader set={set()} runId={null} onOpen={onOpen} />);
    const user = userEvent.setup();
    await user.click(
      within(card(1)).getByRole("button", { name: "p. 5 · Section 1" }),
    );
    expect(onOpen).toHaveBeenLastCalledWith(
      { page: 5, quote: edit({}).original },
      1,
    );
    await user.click(within(card(2)).getByRole("button", { name: "p. 4" }));
    expect(onOpen).toHaveBeenLastCalledWith(
      { page: 4, quote: "The claim." },
      2,
    );
    const repeats = screen.getByRole("region", { name: "Repeated sentences" });
    expect(repeats).toHaveTextContent("3 times");
    // Two on one page share a link.
    expect(within(repeats).getAllByRole("button")).toHaveLength(2);
    await user.click(
      screen.getByRole("button", { name: "p. 2 · Introduction" }),
    );
    expect(onOpen).toHaveBeenLastCalledWith({ page: 2, quote: "Shares rose." });
  });

  it("shows every place one edit changes, under one decision", async () => {
    const onOpen = vi.fn();
    render(
      <EditsReader
        runId={null}
        onOpen={onOpen}
        set={set({
          edits: [
            edit({
              title: "Repeats the result",
              more: [
                {
                  page: 7,
                  section: "Section 4",
                  original: "The estimates are, again, large.",
                  replacement: "They exceed those in Table 1.",
                },
                { page: 9, original: "As noted, they are large." },
              ],
            }),
          ],
          repeats: [
            {
              text: "The estimates are large.",
              count: 2,
              following: 3,
              pages: [5, 7],
              edit: "e1",
            },
          ],
        })}
      />,
    );
    const only = card(1);
    expect(only.querySelectorAll("blockquote").length).toBeGreaterThanOrEqual(
      3,
    );
    expect(within(only).getAllByRole("button", { name: "Use" })).toHaveLength(
      1,
    );
    fireEvent.click(
      within(only).getByRole("button", {
        name: "Copy new text for p. 7 · Section 4",
      }),
    );
    await vi.waitFor(() =>
      expect(writeText).toHaveBeenCalledWith("They exceed those in Table 1."),
    );
    fireEvent.click(within(only).getByRole("button", { name: "p. 9" }));
    expect(onOpen).toHaveBeenLastCalledWith(
      { page: 9, quote: "As noted, they are large." },
      1,
    );
    const repeats = screen.getByRole("region", { name: "Repeated sentences" });
    expect(repeats).toHaveTextContent("and the next 3 sentences");
    expect(
      within(repeats).getByRole("link", { name: "Edit 1" }),
    ).toHaveAttribute("href", expect.stringMatching(/-1$/));
    fireEvent.click(within(only).getByRole("button", { name: "Use" }));
    // Every place shows the text that decision keeps.
    expect(only).toHaveTextContent("They exceed those in Table 1.");
    expect(only).not.toHaveTextContent("again");
  });

  it("copies the exact replacement", async () => {
    render(<EditsReader set={set()} runId={null} />);
    fireEvent.click(
      within(card(1)).getByRole("button", { name: "Copy new text" }),
    );
    await vi.waitFor(() =>
      expect(writeText).toHaveBeenCalledWith("The estimates are large."),
    );
  });

  it("saves decisions with the run, and brings companion edits along", async () => {
    vi.useFakeTimers();
    try {
      render(<EditsReader set={set()} runId="run-1" />);
      const cut = () => within(card(2)).getByRole("button", { name: "Cut" });
      const change = (number: number) =>
        within(card(number)).getByRole("button", { name: "Change" });
      expect(cut()).toBeDisabled();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(0);
      });
      fireEvent.click(cut());
      expect(within(card(2)).getByText("Cut")).toBeVisible();
      expect(within(card(1)).getByText("Reworded by AI")).toBeVisible();
      // The keyboard stays on the card, at the choice's own control.
      act(() => {
        vi.advanceTimersToNextFrame();
      });
      expect(change(2)).toHaveFocus();
      // A chosen change reads as the text that stays.
      expect(card(1).querySelector("del")).toBeNull();
      expect(
        screen.getByRole("navigation", { name: "Table of contents" }),
      ).toHaveTextContent("2 of 2 decided");
      await act(async () => {
        await vi.advanceTimersByTimeAsync(700);
      });
      const save = invoke.mock.calls.find(
        ([command]) => command === "save_annotations",
      );
      expect(JSON.parse(save![1].content)).toEqual({
        e1: { status: "accept", note: "" },
        e2: { status: "accept", note: "" },
      });

      // Reopening the edit another needs takes that one back too.
      fireEvent.click(change(1));
      expect(cut()).toBeVisible();
      fireEvent.click(
        within(card(1)).getByRole("button", { name: "Keep mine" }),
      );
      expect(within(card(1)).getByText("Kept as it is")).toBeVisible();
    } finally {
      vi.useRealTimers();
    }
  });

  it("restores saved decisions", async () => {
    saved = JSON.stringify({ e1: { status: "reject", note: "" } });
    render(<EditsReader set={set()} runId="run-2" />);
    expect(await within(card(1)).findByText("Kept as it is")).toBeVisible();
    expect(card(1).querySelector("del")).toBeNull();
    expect(card(1)).toHaveTextContent("that we find");
  });

  it("keeps working after Find has marked the page", async () => {
    const user = userEvent.setup();
    render(<EditsReader set={set()} runId={null} />);
    fireEvent.keyDown(document, { key: "f", metaKey: true, ctrlKey: true });
    const find = await screen.findByRole("textbox", { name: "Find in report" });
    await user.type(find, "estimates");
    expect(document.querySelectorAll("mark.search-hit").length).toBeGreaterThan(
      0,
    );
    await user.click(within(card(1)).getByRole("button", { name: "Use" }));
    expect(card(1)).toHaveTextContent("The estimates are large.");
    expect(card(1).querySelector("del")).toBeNull();
  });

  it("says so when the editors found nothing", () => {
    render(
      <EditsReader
        set={set({ edits: [], repeats: [], questions: [] })}
        runId={null}
      />,
    );
    expect(screen.getByText(/found no edits worth making/)).toBeVisible();
  });
});
