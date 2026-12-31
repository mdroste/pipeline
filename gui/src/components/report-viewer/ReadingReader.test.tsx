import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  DocumentEdit,
  EditReading,
  EditSet,
  ReadParagraph,
} from "../../lib/reviewTypes";
import { editDecisions } from "../report-workspace/findingNotes";
import { flushDrafts } from "../../lib/flushDrafts";
import EditsReader from "./EditsReader";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

let saved = "{}";
let run = 0;
const runId = () => `reading-${run}`;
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

const CAVEAT = "Attendance also reflects illness and transport.";
const row = (
  number: number,
  chapter: string,
  fields: Partial<ReadParagraph> = {},
): ReadParagraph => ({
  number,
  chapter,
  page: number,
  verdict: "ai",
  quote: `class of ${number + 10}`,
  reason: "It lists without saying why.",
  text: `A class of ${number + 10} pupils meets daily. ${CAVEAT} Paragraph ${number} ends here.`,
  ...fields,
});
const PARAGRAPHS = [
  row(1, "Abstract and introduction"),
  row(2, "Abstract and introduction", { verdict: "clear", quote: "" }),
  row(3, "1. Data"),
  row(4, "1. Data", { verdict: "short", text: "Too short to say." }),
  row(5, "2. Conclusion"),
  row(6, "Appendix", { behind: true }),
];
const whole = ({ number, text, page }: ReadParagraph): DocumentEdit => ({
  id: `P${number}`,
  location: "",
  page,
  original: text,
  reason: "",
  check: "",
  versions: [],
  whole: true,
  paragraph: number,
  keep: [`${number + 10} pupils`, "daily"],
});
const sentence = (
  id: string,
  paragraph: number,
  fields: Partial<DocumentEdit> = {},
): DocumentEdit => ({
  id,
  kind: "Empty caveat",
  location: "",
  page: paragraph,
  original: CAVEAT,
  words: ["also reflects illness"],
  reason: "Nothing follows from it.",
  check: "",
  versions: [
    { id: "1", kind: "cut" },
    { id: "2", kind: "trim", text: "Illness keeps some at home." },
  ],
  paragraph,
  ...fields,
});
const TEST: EditReading["test"] = {
  finished: true,
  passed: true,
  human: 24,
  human_wrong: 0,
  ai: 24,
  ai_missed: 1,
};
const set = (fields: Partial<EditSet> = {}): EditSet => ({
  schema_version: 2,
  source_step_id: "",
  source_hash: "",
  edits: [
    whole(PARAGRAPHS[0]),
    sentence("M1", 1),
    whole(PARAGRAPHS[2]),
    sentence("M2", 3),
    whole(PARAGRAPHS[4]),
    whole(PARAGRAPHS[5]),
  ],
  reading: { test: TEST, paragraphs: PARAGRAPHS },
  sections: [],
  brief: {},
  ...fields,
});

let leave: () => void;
async function open(
  value = set(),
  props: Partial<Parameters<typeof EditsReader>[0]> = {},
) {
  const user = userEvent.setup();
  ({ unmount: leave } = render(
    <EditsReader set={value} runId={runId()} {...props} />,
  ));
  await screen.findByText(/paragraphs? reads? as AI|test/);
  await act(async () => undefined);
  return user;
}
const card = (number: number) =>
  screen.getByRole("article", { name: new RegExp(`^Edit ${number},`) });
const order = () =>
  screen
    .getAllByRole("article")
    .map((item) => item.getAttribute("aria-label")!.split(",")[0]);
const contents = () =>
  screen.getByRole("navigation", { name: "Table of contents" });

describe("the reader test", () => {
  it("is all there is to say when the model failed it", async () => {
    await open(
      set({
        edits: [],
        reading: {
          test: { ...TEST, passed: false, human_wrong: 2, ai_missed: 12 },
          paragraphs: [],
        },
      }),
    );
    expect(
      screen.getByText("This model can’t tell AI writing from human writing"),
    ).toBeVisible();
    expect(
      screen.getByText(
        "It got 14 of 48 test passages wrong. Choose a stronger model and run the review again.",
      ),
    ).toBeVisible();
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(screen.queryByRole("table")).toBeNull();
  });

  it("can be tried again when it didn’t finish", async () => {
    await open(
      set({
        edits: [],
        reading: {
          test: { ...TEST, finished: false, passed: false },
          paragraphs: [],
        },
      }),
    );
    expect(screen.getByText("The reader test didn’t finish")).toBeVisible();
    expect(
      screen.getByText("Resume this review to try it again."),
    ).toBeVisible();
  });
});

describe("edits", () => {
  it("opens on the count, the sections, and the cards in working order", async () => {
    await open();
    expect(screen.getByText("4 of 5 paragraphs read as AI.")).toBeVisible();
    const table = screen.getByRole("table");
    expect(
      within(table)
        .getAllByRole("row")
        .map((item) => item.textContent),
    ).toEqual([
      "SectionReads as AISentences to editNo clear signsDecided",
      "Abstract and introduction1110",
      "1. Data1100",
      "2. Conclusion1000",
      "Notes and appendices1000",
    ]);
    expect(
      screen.getByText("Not judged: 1 passage under 40 words."),
    ).toBeVisible();
    // Numbered by paragraph through the paper, worked through front first.
    // What is behind it is closed.
    expect(order()).toEqual(["Edit 1", "Edit 3", "Edit 2"]);
    expect(contents()).toHaveTextContent("0 of 4 decided");
    expect(
      within(contents()).getByRole("button", { name: "1. Data 0 of 1" }),
    ).toBeVisible();
  });

  it("says how many paragraphs had their sentences checked", async () => {
    const paragraphs = PARAGRAPHS.map((item) =>
      item.verdict === "ai" ? { ...item, checked: item.number < 4 } : item,
    );
    await open(set({ reading: { test: TEST, paragraphs } }));
    expect(
      screen.getByText(
        "Sentences checked in 2 of the 4 paragraphs that read as AI. Not judged: 1 passage under 40 words.",
      ),
    ).toBeVisible();
    const fact = (number: number) =>
      within(card(number)).getByText("Sentences").nextSibling;
    expect(fact(1)).toHaveTextContent("1 to edit");
    expect(fact(3)).toHaveTextContent("Not checked");
  });

  it("names a paragraph in a reason by its edit, and goes there", async () => {
    const named = (reason: string, text?: string) =>
      PARAGRAPHS.map((item) =>
        item.number === 1
          ? { ...item, reason, ...(text ? { text } : {}) }
          : item,
      );
    const user = await open(
      set({
        reading: {
          test: TEST,
          paragraphs: named("Says what P3 says, P2 too, and P6."),
        },
      }),
    );
    const reason = () => within(card(1)).getAllByRole("definition")[0];
    expect(reason()).toHaveTextContent(
      "Says what Edit 2 says, the passage on p. 2 too, and Edit 4.",
    );
    const link = within(card(1)).getByRole("link", { name: "Edit 2" });
    expect(link).toHaveAttribute("href", `#${card(2).id}`);
    await user.click(link);
    expect(card(2)).toHaveFocus();
    // One behind the paper opens what it is in.
    await user.click(within(card(1)).getByRole("link", { name: "Edit 4" }));
    expect(card(4)).toHaveFocus();
    leave();

    // A paragraph that writes such names itself keeps its reason as it is.
    const text = `${PARAGRAPHS[0].text} The P90 share rose.`;
    await open(
      set({
        reading: {
          test: TEST,
          paragraphs: named("Says what P3 says.", text),
        },
      }),
    );
    expect(reason()).toHaveTextContent("Says what P3 says.");
    leave();

    // One elsewhere in the paper leaves the other names to be followed, and
    // its own as the paper writes them.
    const paragraphs = named("Says what P3 says of P5 and P90.").map((item) =>
      item.number === 2
        ? { ...item, text: `${item.text} The P5 and P90 shares rose.` }
        : item,
    );
    await open(set({ reading: { test: TEST, paragraphs } }));
    expect(reason()).toHaveTextContent("Says what Edit 2 says of P5 and P90.");
    expect(within(card(1)).getAllByRole("link")).toHaveLength(1);
  });

  it("opens a paragraph in the project’s files", async () => {
    const onSource = vi.fn();
    const user = await open(set(), { onSource });
    await user.click(
      within(card(2)).getByRole("button", { name: "Open in Files" }),
    );
    expect(onSource).toHaveBeenCalledWith(
      expect.objectContaining({ id: "P3" }),
    );
  });

  it("returns to an appendix paragraph with the saved decision intact", async () => {
    saved = JSON.stringify({ P6: { status: "reject", note: "" } });
    await open(set(), { initialEditId: "P6" });
    expect(card(4)).toHaveFocus();
    expect(card(4)).toHaveAttribute("data-decided", "true");
    expect(
      within(card(4)).getByRole("button", { name: "Change" }),
    ).toBeVisible();
    expect(invoke.mock.calls.map(([command]) => command)).not.toContain(
      "save_annotations",
    );
  });

  it("returns to a card that only has sentence edits", async () => {
    // A line a chat window left, in a paragraph that doesn't read as AI.
    const leftover = sentence("M3", 2, { kind: "Chat leftover" });
    const { edits } = set();
    edits.splice(2, 0, leftover);
    await open(set({ edits }), { initialEditId: "M3" });
    expect(card(2)).toHaveTextContent("Chat leftover");
    expect(card(2)).toHaveFocus();
  });

  it("goes from a row to that section’s first card", async () => {
    const user = await open();
    await user.click(
      within(screen.getByRole("table")).getByRole("button", {
        name: "Notes and appendices",
      }),
    );
    expect(card(4)).toHaveFocus();
  });

  it("cuts one sentence, and says once what comes next", async () => {
    const user = await open();
    expect(card(1).querySelector("mark.is-quote")).toHaveTextContent(
      "class of 11",
    );
    expect(card(1).querySelector("mark.is-habit")).toHaveTextContent(
      "also reflects illness",
    );
    await user.click(within(card(1)).getByRole("button", { name: "Cut" }));
    expect(card(1)).toHaveTextContent(
      "A class of 11 pupils meets daily. Paragraph 1 ends here.",
    );
    expect(card(1)).toHaveTextContent("1 cut");
    await vi.waitFor(() => expect(card(1)).toHaveFocus());
    expect(contents()).toHaveTextContent("1 of 4 decided");
    const next = screen.getByRole("status");
    expect(next).toHaveTextContent(
      "Abstract and introduction done. Next: 2. Conclusion, 1 paragraph.",
    );
    await user.click(within(next).getByRole("button"));
    expect(card(3)).toHaveFocus();
    // Taking it back takes the line back too.
    await user.click(within(card(1)).getByRole("button", { name: "Change" }));
    expect(screen.queryByRole("status")).toBeNull();
    expect(within(card(1)).getByRole("button", { name: "Cut" })).toBeVisible();
  });

  it("labels the model’s wording and keeps the author’s", async () => {
    const user = await open();
    expect(card(1)).toHaveTextContent("Trim · Written by AI");
    await user.click(
      within(card(1)).getByRole("button", { name: "Use “Trim”" }),
    );
    expect(card(1)).toHaveTextContent("1 reworded by AI");
    expect(card(1)).toHaveTextContent("Illness keeps some at home.");
    await user.click(
      within(card(2)).getByRole("button", { name: "Keep mine" }),
    );
    expect(card(2)).toHaveTextContent("Kept as it is");
    expect(await editDecisions(runId(), set())).toEqual({
      accepted: [{ edit: "M1", version: "2" }],
      undecided: [],
    });
    await vi.waitFor(
      () =>
        expect(JSON.parse(saved)).toMatchObject({ P3: { status: "reject" } }),
      { timeout: 3000 },
    );
    // The paragraph is settled, and its sentences wait for if it's opened.
    expect(JSON.parse(saved).M2).toBeUndefined();
  });

  it("takes a section the author rewrites out of the count", async () => {
    const user = await open();
    const data = screen.getByRole("region", { name: "1. Data" });
    await user.click(
      within(data).getByRole("button", { name: "I’ll rewrite this section" }),
    );
    expect(within(data).queryByRole("article")).toBeNull();
    expect(within(data).getByRole("term")).toHaveTextContent("p. 3");
    expect(within(data).getByRole("definition")).toHaveTextContent(
      "13 pupils · daily",
    );
    expect(contents()).toHaveTextContent("0 of 3 decided");
    expect(contents()).toHaveTextContent("1. Data Rewriting");
    await vi.waitFor(
      () =>
        expect(JSON.parse(saved)["section:1. Data"]).toMatchObject({
          status: "done",
        }),
      { timeout: 3000 },
    );
    // Nor are its sentences offered as suggestions.
    expect(
      (await editDecisions(runId(), set())).undecided.map(({ edit }) => edit),
    ).toEqual(["M1"]);
    await user.click(
      within(data).getByRole("button", { name: "Show its edits" }),
    );
    expect(card(2)).toBeVisible();
  });

  it("moves with J and K, and takes the first choice with Enter", async () => {
    const user = await open();
    await user.click(screen.getByText("4 of 5 paragraphs read as AI."));
    await user.keyboard("j");
    expect(card(1)).toHaveFocus();
    await user.keyboard("jj");
    expect(card(2)).toHaveFocus();
    await user.keyboard("k");
    expect(card(3)).toHaveFocus();
    // Without a sentence to edit, the first choice is to write it.
    await user.keyboard("{Enter}");
    const box = within(card(3)).getByRole("textbox");
    expect(box).toHaveFocus();
    // Letters go into the box.
    await user.keyboard("j{Escape}");
    expect(box).toHaveValue(`j${PARAGRAPHS[4].text}`);
    expect(card(3)).toHaveFocus();
    await user.keyboard("k{Enter}");
    expect(card(1)).toHaveTextContent("1 cut");
  });

  it("keeps working after Find has marked the page", async () => {
    const user = await open();
    await user.keyboard("{Control>}f{/Control}");
    await user.type(
      await screen.findByRole("textbox", { name: "Find in report" }),
      "pupils meets",
    );
    // The notes and appendices are looked through as well.
    expect(document.querySelectorAll("mark.search-hit").length).toBe(4);
    await user.click(within(card(1)).getByRole("button", { name: "Cut" }));
    expect(card(1)).toHaveTextContent(
      "A class of 11 pupils meets daily. Paragraph 1 ends here.",
    );
    await user.click(
      within(card(3)).getByRole("button", { name: "Write my own" }),
    );
    // The page was drawn afresh, and the keyboard is still in the box.
    expect(within(card(3)).getByRole("textbox")).toHaveFocus();
    // It goes there once, not each time something else draws the page afresh.
    await user.click(
      screen.getAllByRole("button", { name: "I’ll rewrite this section" })[0],
    );
    expect(within(card(3)).getByRole("textbox")).not.toHaveFocus();
  });

  it("offers only the cut of what a chat window left behind", async () => {
    await open(
      set({
        edits: [
          sentence("M9", 2, {
            kind: "Chat leftover",
            versions: [{ id: "1", kind: "cut" }],
          }),
        ],
      }),
    );
    expect(
      within(card(1))
        .getAllByRole("button")
        .map((item) => item.textContent),
    ).toEqual(["Keep", "Cut"]);
    expect(card(1).querySelector("mark.is-quote")).toBeNull();
  });
});

describe("the author’s own wording", () => {
  it("retains the focused paragraph before native shutdown without unmounting", async () => {
    const user = await open();
    await user.click(
      within(card(1)).getByRole("button", { name: "Write my own" }),
    );
    const box = within(card(1)).getByRole("textbox");
    await user.clear(box);
    await user.paste("Class size changes attendance.");
    expect(box).toHaveFocus();
    act(flushDrafts);
    const copy = localStorage.getItem(`pipeline.reportDraft.${runId()}`);
    expect(JSON.parse(copy!).value.P1.draft.text).toBe(
      "Class size changes attendance.",
    );
  });
  it("is saved when the report closes in the middle of a sentence", async () => {
    const user = await open();
    await user.click(
      within(card(1)).getByRole("button", { name: "Write my own" }),
    );
    const box = within(card(1)).getByRole("textbox");
    await user.clear(box);
    await user.paste("Class size changes attendance.");
    // A shortcut takes the whole report away, with the keyboard in the box.
    expect(box).toHaveFocus();
    leave();
    await vi.waitFor(() =>
      expect(JSON.parse(saved).P1).toMatchObject({
        status: "",
        draft: { text: "Class size changes attendance." },
      }),
    );
    await open();
    expect(within(card(1)).getByRole("textbox")).toHaveValue(
      "Class size changes attendance.",
    );
  });
});

describe("decisions that no longer count", () => {
  const notes = (value: Record<string, object>) => {
    saved = JSON.stringify(
      Object.fromEntries(
        Object.entries(value).map(([id, item]) => [id, { note: "", ...item }]),
      ),
    );
  };

  it("go no further from a section the author rewrites", async () => {
    notes({
      M1: { status: "accept", version: "2" },
      M2: { status: "accept", version: "2" },
      P5: { status: "accept", text: "Mine." },
      "section:1. Data": { status: "done" },
    });
    expect(await editDecisions(runId(), set())).toEqual({
      accepted: [
        { edit: "M1", version: "2" },
        { edit: "P5", text: "Mine." },
      ],
      undecided: [],
    });
    // They are only set aside.
    const user = await open();
    await user.click(screen.getByRole("button", { name: "Show its edits" }));
    expect(card(2)).toHaveTextContent("1 reworded by AI");
  });

  it("go no further from a sentence of a paragraph decided as a whole", async () => {
    notes({
      P1: { status: "reject" },
      M1: { status: "accept", version: "1" },
    });
    expect((await editDecisions(runId(), set())).accepted).toEqual([]);
  });

  it("leave one of two wordings that replace the same sentence", async () => {
    const [first, last] = [
      "A class of 11 pupils meets daily.",
      "Paragraph 1 ends here.",
    ];
    const join = (id: string, original: string, both: string, text: string) =>
      sentence(id, 1, {
        original,
        versions: [{ id: "1", kind: "join", text, original: both }],
      });
    const value = set({
      edits: [
        whole(PARAGRAPHS[0]),
        join("M1", first, `${first} ${CAVEAT}`, "Classes meet daily."),
        join("M2", last, `${CAVEAT} ${last}`, "Illness ends it."),
      ],
    });
    notes({ M1: { status: "accept" }, M2: { status: "accept" } });
    expect(await editDecisions(runId(), value)).toEqual({
      accepted: [{ edit: "M1" }],
      undecided: [{ edit: "M2" }],
    });
    await open(value);
    // The other one is open again, and says why it can't be used.
    expect(card(1)).toHaveTextContent("Classes meet daily. Paragraph 1");
    expect(contents()).toHaveTextContent("0 of 1 decided");
    expect(
      within(card(1)).getByRole("button", { name: "Use “Join”" }),
    ).toBeDisabled();
    expect(card(1)).toHaveTextContent("You already replaced part of this");
  });
});

it("hands on what the author wrote and the LaTeX it came from", async () => {
  saved = JSON.stringify({
    P1: { status: "accept", note: "", text: "New.", source: "\\emph{Old}." },
    // A draft isn't a decision, and a paragraph offers no wording.
    P3: { status: "", note: "", draft: { text: "Half" } },
    M2: { status: "reject", note: "" },
  });
  expect(await editDecisions(runId(), set())).toEqual({
    accepted: [{ edit: "P1", text: "New.", source: "\\emph{Old}." }],
    undecided: [],
  });
});

describe("cuts", () => {
  it("go one after another, between their neighbors", async () => {
    const user = await open();
    await user.click(screen.getByRole("button", { name: "Cuts (2)" }));
    expect(order()).toEqual(["Edit 1", "Edit 2"]);
    expect(card(1)).toHaveFocus();
    expect(card(1)).toHaveTextContent(
      `A class of 11 pupils meets daily. ${CAVEAT} Paragraph 1 ends here.`,
    );
    await user.keyboard("{Enter}");
    // It stays where it was, struck, and the keyboard is at the next.
    expect(card(1).querySelector("del")).toHaveTextContent(CAVEAT);
    await vi.waitFor(() => expect(card(2)).toHaveFocus());
    await user.click(within(card(2)).getByRole("button", { name: "Keep" }));
    expect(screen.getByRole("status")).toHaveTextContent(
      "Cuts done. Next: 2. Conclusion, 1 paragraph.",
    );
    await user.click(within(card(1)).getByRole("button", { name: "Change" }));
    expect(within(card(1)).getByRole("button", { name: "Cut" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(order()).toEqual(["Edit 1", "Edit 3", "Edit 2"]);
    expect(card(2)).toHaveTextContent("Kept as it is");
  });
});

it("shows a rewording among the cuts as what it is", async () => {
  const both = `A class of 11 pupils meets daily. ${CAVEAT}`;
  const value = set();
  value.edits[1] = sentence("M1", 1, {
    versions: [
      { id: "1", kind: "cut" },
      { id: "2", kind: "trim", text: "Illness keeps some at home." },
      { id: "3", kind: "join", text: "Eleven meet daily.", original: both },
    ],
  });
  const user = await open(value);
  await user.click(screen.getByRole("button", { name: "Cuts (2)" }));
  const reword = async (version: string) => {
    await user.click(screen.getByRole("radio", { name: "Paper" }));
    await user.click(document.querySelectorAll("mark.is-ai")[0]);
    const beside = screen.getByRole("complementary", { name: "Edit 1" });
    await user.click(within(beside).getByRole("button", { name: version }));
    await user.click(screen.getByRole("radio", { name: "Edits" }));
    expect(order()).toEqual(["Edit 1", "Edit 2"]);
    expect(card(1).querySelector("del")).toBeNull();
    expect(card(1).querySelector(".card-decision")).toHaveTextContent(
      /^Reworded by AI$/,
    );
  };
  await reword("Use “Trim”");
  expect(card(1).querySelector("blockquote")).toHaveTextContent(
    "A class of 11 pupils meets daily. Illness keeps some at home. Paragraph 1 ends here.",
  );
  // It can be taken back here, to cut or to keep.
  await user.click(within(card(1)).getByRole("button", { name: "Change" }));
  expect(within(card(1)).getByRole("button", { name: "Cut" })).toBeVisible();
  // One that took in the sentence before it doesn't show that one twice.
  await reword("Use “Join”");
  expect(card(1).querySelector("blockquote")).toHaveTextContent(
    /^Eleven meet daily. Paragraph 1 ends here.$/,
  );
});

it.each([
  ["Kept as it is", ["Keep mine"]],
  ["Your own wording", ["Write my own", "Use my wording"]],
])("offers no cut in a paragraph settled as a whole: %s", async (name, by) => {
  const user = await open();
  await user.click(screen.getByRole("button", { name: "Cuts (2)" }));
  await user.click(screen.getByRole("radio", { name: "Paper" }));
  await user.click(document.querySelectorAll("mark.is-ai")[0]);
  const beside = screen.getByRole("complementary", { name: "Edit 1" });
  for (const name of by)
    await user.click(within(beside).getByRole("button", { name }));
  await user.click(screen.getByRole("radio", { name: "Edits" }));
  // The list is as it was, but that cut is no longer one to make or change.
  expect(order()).toEqual(["Edit 1", "Edit 2"]);
  expect(card(1)).toHaveTextContent(name);
  expect(card(1).querySelector("del")).toBeNull();
  expect(
    within(card(1)).queryByRole("button", { name: /Cut|Keep|Change/ }),
  ).toBeNull();
  // The keyboard passes it over.
  await user.click(screen.getByRole("button", { name: "Cuts 1" }));
  expect(card(2)).toHaveFocus();
});

describe("paper", () => {
  it("can be read and decided from the keyboard", async () => {
    const user = await open();
    const view = screen.getByRole("radio", { name: "Edits" });
    act(() => view.focus());
    await user.keyboard("{ArrowRight}j");
    expect(screen.getByRole("complementary", { name: "Edit 1" })).toBeVisible();
    await user.keyboard("{Escape}");
    const passage = () =>
      screen.getByRole("button", { name: "Edit 1, reads as AI" });
    await vi.waitFor(() => expect(passage()).toHaveFocus());
    await user.tab();
    const next = screen.getByRole("button", { name: "Edit 2, reads as AI" });
    expect(next).toHaveFocus();
    await user.keyboard("{Enter}");
    const beside = screen.getByRole("complementary", { name: "Edit 2" });
    expect(within(beside).getByRole("article")).toHaveFocus();
    // Find and copying see only the paper's words.
    expect(next).toBeEmptyDOMElement();
  });

  it("shades what reads as AI and opens the same card beside it", async () => {
    const user = await open();
    await user.click(screen.getByRole("radio", { name: "Paper" }));
    // One view at a time.
    expect(screen.queryByRole("article")).toBeNull();
    expect(screen.queryByRole("table")).toBeNull();
    const shaded = [...document.querySelectorAll("mark.is-ai")];
    expect(shaded.map((item) => item.textContent)).toEqual(
      [0, 2, 4, 5].map((index) => PARAGRAPHS[index].text),
    );
    await user.click(shaded[1]);
    const beside = screen.getByRole("complementary", { name: "Edit 2" });
    expect(shaded[1]).toHaveAttribute("data-current");
    await user.click(within(beside).getByRole("button", { name: "Cut" }));
    expect(beside).toHaveTextContent("1. Data done.");
    await vi.waitFor(() =>
      expect(within(beside).getByRole("article")).toHaveFocus(),
    );
    await user.keyboard("j");
    expect(screen.getByRole("complementary", { name: "Edit 3" })).toBeVisible();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("complementary")).toBeNull();
    await user.click(screen.getByRole("radio", { name: "Edits" }));
    expect(card(2)).toHaveTextContent("1 cut");
  });
});
