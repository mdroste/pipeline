import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { markedPieces } from "../../lib/editPresentation";
import { flushDrafts } from "../../lib/flushDrafts";
import type { DocumentEdit, EditSet } from "../../lib/reviewTypes";
import { editDecisions } from "../report-workspace/findingNotes";
import EditsReader from "./EditsReader";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
// Every card asks for its sentence's marked words when it draws.
vi.mock("../../lib/editPresentation", async (load) => {
  const actual = await load<typeof import("../../lib/editPresentation")>();
  return { ...actual, markedPieces: vi.fn(actual.markedPieces) };
});

let saved = "{}";
let run = 0;
beforeEach(() => {
  vi.clearAllMocks();
  saved = "{}";
  run++;
  invoke.mockImplementation(async (command: string, args) => {
    if (command === "get_annotations") return saved;
    if (command === "save_annotations") saved = args.content;
    return undefined;
  });
  HTMLElement.prototype.scrollIntoView = vi.fn();
});
afterEach(() => vi.useRealTimers());

const mark = (fields: Partial<DocumentEdit>): DocumentEdit => ({
  id: "M1",
  kind: "Stranded caveat",
  page: 2,
  section: "1. Data",
  location: "1. Data, p. 2",
  original: "Attendance  also reflects illness, weather, and transport.",
  words: ["also reflects illness"],
  reason: "It never says what follows.",
  check: "",
  versions: [
    { id: "1", kind: "say it", text: "Illness also keeps children home." },
    { id: "3", kind: "cut" },
  ],
  ...fields,
});

const set = (fields: Partial<EditSet> = {}): EditSet => ({
  schema_version: 2,
  source_step_id: "declaude_list",
  source_hash: "",
  edits: [
    mark({}),
    mark({
      id: "M2",
      optional: true,
      original: "The enrollment margin governs the response.",
      words: ["margin governs"],
      versions: [],
      question: "Which schools respond?",
    }),
  ],
  repeats: [{ text: "Attendance rises.", count: 2, edit: "M2" }],
  sections: [
    { name: "1. Data", strong: 1, likely: 0 },
    { name: "2. Results", strong: 0, likely: 1 },
    { name: "3. Conclusion", strong: 0, likely: 0 },
  ],
  brief: {},
  ...fields,
});

const card = (number: number) =>
  screen.getByRole("article", { name: new RegExp(`^Edit ${number},`) });

async function open(value = set()) {
  const user = userEvent.setup();
  const view = render(<EditsReader set={value} runId={`marks-${run}`} />);
  await act(async () => undefined);
  return Object.assign(user, { leave: view.unmount });
}

/** Own wording typed for the second mark, and not used. */
async function begin(user: Awaited<ReturnType<typeof open>>) {
  await user.click(screen.getByRole("radio", { name: /^All/ }));
  await user.click(
    within(card(2)).getByRole("button", { name: "Write my own" }),
  );
  const box = own(2);
  expect(box).toHaveFocus();
  await user.clear(box);
  await user.type(box, "Larger schools respond");
}

const own = (number: number) =>
  within(card(number)).getByRole("textbox", { name: "Your own wording" });

describe("marked sentences", () => {
  it("opens on the strong ones, with the words that give each away", async () => {
    const user = await open();
    const first = card(1);
    expect(first.querySelector("mark")).toHaveTextContent(
      "also reflects illness",
    );
    expect(first).toHaveTextContent("It never says what follows.");
    expect(first).not.toHaveTextContent("Likely");
    expect(screen.queryByRole("article", { name: /^Edit 2/ })).toBeNull();
    // A link to a hidden card would go nowhere.
    expect(screen.queryByRole("link", { name: "Edit 2" })).toBeNull();
    const table = screen.getByRole("table");
    expect(
      within(table).getByRole("row", { name: "2. Results 0 1" }),
    ).toBeVisible();

    await user.click(screen.getByRole("radio", { name: "All (2)" }));
    expect(card(2)).toHaveTextContent("Stranded caveat · Likely");
    expect(card(2)).toHaveTextContent("Which schools respond?");
    expect(within(card(2)).queryByRole("button", { name: /^Use/ })).toBeNull();
  });

  it("puts the chosen version in one press and can take it back", async () => {
    const user = await open();
    await user.click(
      within(card(1)).getByRole("button", { name: "Use “Say it”" }),
    );
    expect(card(1)).toHaveTextContent("Illness also keeps children home.");
    // The keyboard stays on the card the choice was made in.
    await vi.waitFor(() =>
      expect(
        within(card(1)).getByRole("button", { name: "Change" }),
      ).toHaveFocus(),
    );
    expect(card(1)).not.toHaveTextContent("Attendance");
    expect(await editDecisions(`marks-${run}`, set())).toMatchObject({
      accepted: [{ edit: "M1", version: "1" }],
    });
    await user.click(within(card(1)).getByRole("button", { name: "Change" }));
    await user.click(
      within(card(1)).getByRole("button", { name: "Use “Cut”" }),
    );
    // A deletion still shows what goes.
    expect(card(1).querySelector("del")).toHaveTextContent("Attendance");
  });

  it("saves the choice for the LaTeX and the exports", async () => {
    const user = await open();
    await user.click(
      within(card(1)).getByRole("button", { name: "Use “Cut”" }),
    );
    await user.click(screen.getByRole("radio", { name: "All (2)" }));
    await user.click(
      within(card(2)).getByRole("button", { name: "Write my own" }),
    );
    const own = within(card(2)).getByRole("textbox", {
      name: "Your own wording",
    });
    expect(own).toHaveValue("The enrollment margin governs the response.");
    expect(own).toHaveAccessibleDescription("Which schools respond?");
    await user.clear(own);
    expect(
      within(card(2)).getByRole("button", { name: "Use your own wording" }),
    ).toBeDisabled();
    await user.type(own, "Larger schools respond most.");
    await user.click(
      within(card(2)).getByRole("button", { name: "Use your own wording" }),
    );
    expect(card(2)).toHaveTextContent("Larger schools respond most.");
    await vi.waitFor(() => expect(saved).toContain("Larger schools"));
    expect(await editDecisions(`marks-${run}`, set())).toEqual({
      accepted: [
        { edit: "M1", version: "3" },
        { edit: "M2", text: "Larger schools respond most." },
      ],
      undecided: [],
    });
  });

  it("keeps unfinished wording while its card is out of sight", async () => {
    const user = await open();
    await begin(user);
    await user.click(screen.getByRole("radio", { name: /^Strong/ }));
    await user.click(screen.getByRole("radio", { name: /^All/ }));
    expect(own(2)).toHaveValue("Larger schools respond");
    // Coming back doesn't move the keyboard into it.
    expect(own(2)).not.toHaveFocus();

    // A decision after a search draws every card afresh.
    await user.keyboard("{Meta>}f{/Meta}");
    await user.type(screen.getByPlaceholderText(/find/i), "Attendance");
    await user.click(
      within(card(1)).getByRole("button", { name: "Keep mine" }),
    );
    expect(own(2)).toHaveValue("Larger schools respond");
  });

  it("keeps unfinished wording when its card closes", async () => {
    const user = await open();
    await begin(user);
    const press = (name: string) =>
      user.click(within(card(2)).getByRole("button", { name }));
    await press("Keep mine");
    expect(card(2)).toHaveTextContent("Kept as it is");
    await press("Change");
    expect(own(2)).toHaveValue("Larger schools respond");
    await press("Cancel");
    expect(within(card(2)).queryByRole("textbox")).toBeNull();
    await press("Write my own");
    expect(own(2)).toHaveValue("Larger schools respond");
    await press("Use your own wording");
    await press("Change");
    expect(own(2)).toHaveValue("Larger schools respond");
  });

  it("saves unfinished wording as no decision", async () => {
    const user = await open();
    await user.click(
      within(card(1)).getByRole("button", { name: "Write my own" }),
    );
    await user.type(own(1), " Also this");
    await begin(user);
    user.leave();
    await vi.waitFor(() => expect(saved).toContain("Larger schools"));
    const written = "Attendance also reflects illness, weather, and transport.";
    // `text` is what earlier versions of the app would export.
    expect(JSON.parse(saved)).toEqual({
      M1: { status: "", note: "", draft: { text: `${written} Also this` } },
      M2: { status: "", note: "", draft: { text: "Larger schools respond" } },
    });
    expect(await editDecisions(`marks-${run}`, set())).toEqual({
      accepted: [],
      undecided: [{ edit: "M1" }],
    });

    await open();
    expect(own(1)).toHaveValue(`${written} Also this`);
    expect(own(1)).not.toHaveFocus();
    expect(screen.queryByText(/decided/)).toBeNull();
    expect(card(1)).not.toHaveAttribute("data-verdict");
  });

  it("retains the active wording field on a quit before blur", async () => {
    const user = await open();
    await begin(user);
    expect(own(2)).toHaveFocus();
    act(flushDrafts);
    const copy = localStorage.getItem(`pipeline.reportDraft.marks-${run}`);
    expect(JSON.parse(copy!)).toMatchObject({
      value: { M2: { draft: { text: "Larger schools respond" } } },
      base: { text: "{}" },
    });
  });

  it("saves nothing for a box nobody typed in", async () => {
    const user = await open();
    const press = (name: string) =>
      user.click(within(card(1)).getByRole("button", { name }));
    await press("Write my own");
    // The box stays open all the same.
    await user.click(screen.getByRole("radio", { name: /^All/ }));
    await user.click(screen.getByRole("radio", { name: /^Strong/ }));
    expect(own(1)).toHaveValue(
      "Attendance also reflects illness, weather, and transport.",
    );
    await press("Use “Cut”");
    await press("Change");
    expect(within(card(1)).queryByRole("textbox")).toBeNull();
    await press("Write my own");
    user.leave();
    await vi.waitFor(() => expect(saved).toBe("{}"));
    await open();
    expect(within(card(1)).queryByRole("textbox")).toBeNull();
    expect(JSON.stringify(invoke.mock.calls)).not.toContain("draft");
  });

  it("leaves no empty entry behind for canceled or cleared wording", async () => {
    const user = await open();
    await begin(user);
    await vi.waitFor(() => expect(saved).toContain("Larger schools"));
    await user.click(within(card(2)).getByRole("button", { name: "Cancel" }));
    // Only a review with something in this file is kept from cleanup.
    await vi.waitFor(() => expect(saved).toBe("{}"));

    await user.click(
      within(card(2)).getByRole("button", { name: "Write my own" }),
    );
    await vi.waitFor(() => expect(saved).toContain("Larger schools"));
    await user.clear(own(2));
    expect(own(2)).toHaveValue("");
    expect(own(2)).toHaveFocus();
    await vi.waitFor(() => expect(saved).toBe("{}"));

    // A decision taken back leaves nothing either.
    await user.click(
      within(card(1)).getByRole("button", { name: "Keep mine" }),
    );
    await vi.waitFor(() => expect(saved).toContain("reject"));
    await user.click(within(card(1)).getByRole("button", { name: "Change" }));
    await vi.waitFor(() => expect(saved).toBe("{}"));
  });

  it("draws only the card being typed in", async () => {
    const user = await open();
    await begin(user);
    vi.mocked(markedPieces).mockClear();
    await user.type(own(2), " most");
    const drawn = vi.mocked(markedPieces).mock.calls.map(([text]) => text);
    expect(new Set(drawn)).toEqual(
      new Set(["The enrollment margin governs the response."]),
    );
  });

  it("takes no wording from a mark that isn’t accepted", async () => {
    saved = JSON.stringify({
      M1: { status: "", note: "", text: "Unused.", version: "3" },
      M2: { status: "", note: "", text: "Unused." },
    });
    expect(await editDecisions(`marks-${run}`, set())).toEqual({
      accepted: [],
      undecided: [{ edit: "M1" }],
    });
  });

  it("keeps a sentence, and offers nothing for one without versions", async () => {
    const user = await open();
    // Nothing decided: only what has a suggestion goes on a manuscript copy.
    expect((await editDecisions(`marks-${run}`, set())).undecided).toEqual([
      { edit: "M1" },
    ]);
    await user.click(
      within(card(1)).getByRole("button", { name: "Keep mine" }),
    );
    expect(card(1)).toHaveTextContent("Kept as it is");
    expect(card(1)).toHaveTextContent("Attendance");
  });

  it("says when a version also replaces the sentence beside it", async () => {
    const original = mark({}).original;
    await open(
      set({
        edits: [
          mark({
            versions: [
              {
                id: "1",
                kind: "join",
                text: "Both.",
                original: `We link records. ${original}`,
              },
              {
                id: "2",
                kind: "join",
                text: "Both again.",
                original: `${original} We drop some.`,
              },
            ],
          }),
        ],
      }),
    );
    expect(card(1)).toHaveTextContent("replaces the sentence before it");
    expect(card(1)).toHaveTextContent("replaces the sentence after it");
    // One kind of mark needs no filter.
    expect(screen.queryByRole("radiogroup")).toBeNull();
  });

  it("says so when nothing was marked", async () => {
    await open(set({ edits: [], repeats: [] }));
    expect(
      screen.getByText("No sentence sounded like a language model wrote it."),
    ).toBeVisible();
  });
});
