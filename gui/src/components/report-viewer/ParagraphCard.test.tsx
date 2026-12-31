import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useRef, useState, type ComponentProps } from "react";
import { describe, expect, it, vi } from "vitest";
import type { ReadingCard } from "../../lib/reading";
import type { Annotations } from "../report-workspace/findingNotes";
import ParagraphCard, { type LoadSource } from "./ParagraphCard";

const TEXT =
  "Smaller classes raise attendance by 2 percent. Attendance also reflects illness. The gain is largest in grade 3.";
const CARD: ReadingCard = {
  number: 7,
  paragraph: {
    number: 12,
    chapter: "2. Results",
    section: "2.1 Attendance",
    page: 9,
    verdict: "ai",
    quote: "The gain is largest",
    reason: "Every sentence has the same shape.",
    text: TEXT,
  },
  whole: {
    id: "P12",
    location: "",
    original: TEXT,
    reason: "",
    check: "",
    versions: [],
    whole: true,
    paragraph: 12,
    keep: ["2 percent", "grade 3"],
  },
  sentences: [
    {
      id: "M4",
      kind: "Empty caveat",
      location: "",
      original: "Attendance also reflects illness.",
      words: ["also reflects"],
      reason: "Nothing follows from it.",
      check: "",
      versions: [{ id: "1", kind: "cut" }],
      paragraph: 12,
    },
  ],
};

let annotations: Annotations = {};
function Host({
  card = CARD,
  start = {},
  loadSource,
  ...more
}: {
  card?: ReadingCard;
  start?: Annotations;
  loadSource?: LoadSource;
} & Pick<ComponentProps<typeof ParagraphCard>, "onSource" | "namePassage">) {
  const [saved, setSaved] = useState(start);
  const [opened, setOpened] = useState<boolean>();
  annotations = saved;
  return (
    <ParagraphCard
      card={card}
      id="card"
      annotations={saved}
      ready
      opened={opened}
      onOpened={(_card, open) => setOpened(open)}
      asked={useRef(null)}
      onDecide={(_card, choices) =>
        setSaved((was) => ({
          ...was,
          ...Object.fromEntries(
            Object.entries(choices).map(([id, choice]) => [
              id,
              { ...choice, note: "" },
            ]),
          ),
        }))
      }
      loadSource={loadSource}
      {...more}
    />
  );
}
const press = (name: string) => screen.getByRole("button", { name });
const kept = () =>
  screen
    .getAllByRole("listitem")
    .map((item) => item.textContent)
    .filter((text) => /^(In your text|Missing)/.test(text ?? ""));

describe("the author’s own wording", () => {
  it("starts from the choices so far and ticks off what it has to keep", async () => {
    const user = userEvent.setup();
    render(<Host />);
    await user.click(press("Cut"));
    await user.click(press("Write my own"));
    const box = screen.getByRole("textbox", { name: "Your own wording" });
    expect(box).toHaveFocus();
    expect(box).toHaveValue(
      "Smaller classes raise attendance by 2 percent. The gain is largest in grade 3.",
    );
    expect(kept()).toEqual([
      "In your text: 2 percent",
      "In your text: grade 3",
    ]);
    await user.clear(box);
    expect(press("Use my wording")).toBeDisabled();
    await user.type(box, "Attendance rises by 2  percent. ");
    expect(kept()).toEqual(["In your text: 2 percent", "Missing: grade 3"]);
    await user.click(press("Use my wording"));
    expect(annotations.P12).toEqual({
      status: "accept",
      text: "Attendance rises by 2  percent.",
      note: "",
    });
    // The paragraph's own decision comes before those on its sentences.
    expect(screen.getByRole("article")).toHaveTextContent("Your own wording");
    expect(screen.getByRole("article")).not.toHaveTextContent("1 cut");
    expect(screen.getByRole("article")).not.toHaveTextContent("grade 3");
  });

  it("stays in use when they look at it again and cancel", async () => {
    const user = userEvent.setup();
    const used = { status: "accept" as const, text: "Mine.", note: "" };
    render(<Host start={{ P12: used }} />);
    await user.click(press("Change"));
    const box = screen.getByRole("textbox");
    expect(box).toHaveValue("Mine.");
    expect(box).toHaveFocus();
    await user.click(press("Cancel"));
    expect(annotations.P12).toEqual(used);
    expect(screen.getByRole("article")).toHaveTextContent("Mine.");
    // What they changed before cancelling isn't used, and isn't lost either.
    await user.click(press("Change"));
    await user.type(screen.getByRole("textbox"), " Better.");
    await user.click(press("Cancel"));
    expect(annotations.P12).toEqual({
      ...used,
      draft: { text: "Mine. Better." },
    });
    expect(screen.getByRole("article")).not.toHaveTextContent("Better");
    await user.click(press("Change"));
    expect(screen.getByRole("textbox")).toHaveValue("Mine. Better.");
  });

  it("can be taken back for the other choices, and kept as a draft", async () => {
    const user = userEvent.setup();
    render(
      <Host start={{ P12: { status: "accept", text: "Mine.", note: "" } }} />,
    );
    await user.click(press("Change"));
    await user.click(press("Don’t use my wording"));
    expect(annotations.P12).toEqual({
      status: "",
      draft: { text: "Mine." },
      note: "",
    });
    expect(press("Cut")).toBeVisible();
    // Another choice leaves it where it is.
    await user.click(press("Keep mine"));
    expect(annotations.P12).toMatchObject({
      status: "reject",
      draft: { text: "Mine." },
    });
    await user.click(press("Change"));
    await user.click(press("Continue my draft"));
    expect(screen.getByRole("textbox")).toHaveValue("Mine.");
  });

  it("isn’t lost when they empty the box", async () => {
    const user = userEvent.setup();
    const used = { status: "accept" as const, text: "Mine.", note: "" };
    const { unmount } = render(<Host start={{ P12: used }} />);
    await user.click(press("Change"));
    await user.clear(screen.getByRole("textbox"));
    await act(() => new Promise((done) => setTimeout(done, 500)));
    // The box is still there, with the keyboard, and nothing was thrown away.
    expect(screen.getByRole("textbox")).toHaveFocus();
    expect(annotations.P12).toEqual(used);
    unmount();

    // The same for a draft opened again another day.
    const draft = { text: "Half a paragraph." };
    render(<Host start={{ P12: { status: "", draft, note: "" } }} />);
    await user.clear(screen.getByRole("textbox"));
    await act(() => new Promise((done) => setTimeout(done, 500)));
    expect(screen.getByRole("textbox")).toHaveValue("");
    expect(annotations.P12.draft).toEqual(draft);
    // From here they can also go back to the paragraph itself.
    await user.click(press("Start again"));
    expect(screen.getByRole("textbox")).toHaveValue(TEXT);
    expect(screen.getByRole("textbox")).toHaveFocus();
    await user.click(press("Cancel"));
    expect(annotations.P12.draft).toEqual(draft);
  });

  it("keeps the newer draft when they empty the box and take the old one back", async () => {
    const user = userEvent.setup();
    render(
      <Host start={{ P12: { status: "accept", text: "Mine.", note: "" } }} />,
    );
    await user.click(press("Change"));
    await user.type(screen.getByRole("textbox"), " Better.");
    await user.clear(screen.getByRole("textbox"));
    await user.click(press("Don’t use my wording"));
    expect(annotations.P12).toEqual({
      status: "",
      draft: { text: "Mine. Better." },
      note: "",
    });
  });

  it("is a draft to go on with after they cancel", async () => {
    const user = userEvent.setup();
    render(<Host />);
    await user.click(press("Write my own"));
    await user.type(screen.getByRole("textbox"), " More.");
    await user.click(press("Cancel"));
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(press("Cut")).toBeVisible();
    await user.click(press("Continue my draft"));
    expect(screen.getByRole("textbox")).toHaveValue(`${TEXT} More.`);
  });

  it("is kept as a draft while they type", async () => {
    const user = userEvent.setup();
    const first = render(<Host />);
    await user.click(press("Write my own"));
    await user.type(screen.getByRole("textbox"), " More.");
    await vi.waitFor(() =>
      expect(annotations.P12).toEqual({
        status: "",
        draft: { text: `${TEXT} More.` },
        note: "",
      }),
    );
    const start = annotations;
    first.unmount();
    render(<Host start={start} />);
    const box = screen.getByRole("textbox");
    expect(box).toHaveValue(`${TEXT} More.`);
    // Nobody asked for it this time, so it leaves the keyboard alone.
    expect(box).not.toHaveFocus();
  });

  it("starts from the project’s LaTeX when it can be found", async () => {
    const user = userEvent.setup();
    const source =
      "Smaller classes raise attendance by 2 percent \\citep{rivera}.";
    const loadSource = vi.fn(async () => source);
    render(<Host loadSource={loadSource} />);
    await user.click(press("Write my own"));
    const box = await screen.findByRole("textbox", {
      name: "Your own wording, in LaTeX",
    });
    expect(loadSource).toHaveBeenCalledWith(CARD.whole);
    expect(box).toHaveValue(source);
    // What the LaTeX writes another way can't be looked for in it.
    expect(kept()).toEqual(["In your text: 2 percent"]);
    await user.type(box, " Done.");
    await user.click(press("Use my wording"));
    expect(annotations.P12).toEqual({
      status: "accept",
      text: `${source} Done.`,
      source,
      note: "",
    });
  });

  it("starts from LaTeX with the cuts and rewordings in it", async () => {
    const user = userEvent.setup();
    const source = `Smaller classes raise attendance by 2 percent.
Attendance also reflects illness.
The gain is largest in grade 3.`;
    const card: ReadingCard = {
      ...CARD,
      whole: { ...CARD.whole!, original: source },
      sentences: [
        ...CARD.sentences,
        {
          ...CARD.sentences[0],
          id: "M5",
          kind: "Closing verdict",
          original: "The gain is largest in grade 3.",
          versions: [
            { id: "1", kind: "trim", text: "Grade 3 gains the most." },
          ],
        },
      ],
    };
    // A review of LaTeX hands over the paragraph as it read it.
    render(<Host card={card} loadSource={async (edit) => edit.original} />);
    await user.click(press("Cut"));
    await user.click(press("Use “Trim”"));
    await user.click(press("Write my own"));
    const box = await screen.findByRole("textbox");
    const chosen = `Smaller classes raise attendance by 2 percent.
Grade 3 gains the most.`;
    expect(box).toHaveValue(chosen);
    expect(screen.queryByText(/isn’t in this text/)).toBeNull();
    // A sentence they put back is one more thing the card says.
    await user.type(box, " Attendance also reflects illness.");
    expect(screen.getByText(/Your cut isn’t in this text/)).toHaveTextContent(
      "“Attendance also reflects illness.”",
    );
    await user.clear(box);
    await user.type(box, "Classes matter.");
    await user.click(press("Use my wording"));
    expect(annotations.P12).toEqual({
      status: "accept",
      text: "Classes matter.",
      source,
      note: "",
    });
    // Taking it back finds the choices as they were.
    await user.click(press("Change"));
    await user.click(press("Don’t use my wording"));
    expect(screen.getByRole("article")).toHaveTextContent(
      "1 cut · 1 reworded by AI",
    );
  });

  it("says which choice it couldn’t put in the LaTeX", async () => {
    const user = userEvent.setup();
    const cited = "Attendance also reflects illness (Rivera 2004).";
    const card: ReadingCard = {
      ...CARD,
      paragraph: { ...CARD.paragraph, text: `Classes shrink. ${cited}` },
      sentences: [{ ...CARD.sentences[0], original: cited }],
    };
    const source =
      "Classes shrink. Attendance also reflects illness \\citep{rivera}.";
    render(<Host card={card} loadSource={async () => source} />);
    await user.click(press("Cut"));
    await user.click(press("Write my own"));
    expect(await screen.findByRole("textbox")).toHaveValue(source);
    expect(
      screen.getByText(/Pipeline couldn’t make your cut in the LaTeX/),
    ).toHaveTextContent(`“${cited}”`);
    await user.click(press("Use my wording"));
    expect(annotations.M4).toMatchObject({ status: "accept" });
  });

  it("falls back to the paper’s text", async () => {
    const user = userEvent.setup();
    render(<Host loadSource={() => Promise.reject(new Error("gone"))} />);
    await user.click(press("Write my own"));
    expect(
      await screen.findByRole("textbox", { name: "Your own wording" }),
    ).toHaveValue(TEXT);
  });
});

describe("a paragraph card", () => {
  it("offers only the author’s wording without sentence edits", () => {
    render(<Host card={{ ...CARD, sentences: [] }} />);
    expect(
      screen.getAllByRole("button").map((item) => item.textContent),
    ).toEqual(["Write my own", "Keep mine"]);
    expect(screen.getByRole("article")).toHaveTextContent(
      "Every sentence has the same shape.",
    );
  });

  it("shows a quotation it can’t find in the paragraph", () => {
    render(
      <Host
        card={{
          ...CARD,
          paragraph: { ...CARD.paragraph, quote: "words from elsewhere" },
        }}
      />,
    );
    expect(screen.getByRole("article")).toHaveTextContent(
      "“words from elsewhere” Every sentence has the same shape.",
    );
  });

  it("decides sentence by sentence", async () => {
    const user = userEvent.setup();
    render(
      <Host
        card={{
          ...CARD,
          sentences: [
            ...CARD.sentences,
            {
              ...CARD.sentences[0],
              id: "M5",
              kind: "Closing verdict",
              original: "The gain is largest in grade 3.",
              words: ["is largest"],
            },
          ],
        }}
      />,
    );
    await user.click(press("Keep “Closing verdict”"));
    expect(press("Keep mine")).toBeVisible();
    await user.click(press("Cut"));
    await act(async () => undefined);
    expect(screen.getByRole("article")).toHaveTextContent("1 cut · 1 kept");
    await user.click(press("Change"));
    expect(annotations).toMatchObject({
      M4: { status: "" },
      M5: { status: "" },
    });
  });

  it("finds the choices about its sentences again after Keep mine", async () => {
    const user = userEvent.setup();
    const last = {
      ...CARD.sentences[0],
      id: "M5",
      kind: "Closing verdict",
      original: "The gain is largest in grade 3.",
      words: ["is largest"],
    };
    render(<Host card={{ ...CARD, sentences: [...CARD.sentences, last] }} />);
    await user.click(screen.getAllByRole("button", { name: "Cut" })[0]);
    await user.click(press("Keep mine"));
    // The paragraph's own decision comes first, and the cut waits behind it.
    expect(screen.getByRole("article")).toHaveTextContent("Kept as it is");
    expect(screen.getByRole("article")).toHaveTextContent(TEXT);
    expect(annotations.M4).toMatchObject({ status: "accept", version: "1" });
    expect(annotations.M5).toBeUndefined();
    await user.click(press("Change"));
    expect(annotations.P12.status).toBe("");
    expect(annotations.M4).toMatchObject({ status: "accept", version: "1" });
    expect(press("Change “Empty caveat”")).toBeVisible();
    expect(press("Keep “Closing verdict”")).toBeVisible();
    expect(
      screen.getByRole("article").querySelector("blockquote del"),
    ).toHaveTextContent("Attendance also reflects illness.");
  });

  it("offers no wording for text another choice replaced", async () => {
    const user = userEvent.setup();
    const [first, between, last] = TEXT.match(/[^.]+\./g)!.map((s) => s.trim());
    const join = (
      id: string,
      original: string,
      both: string,
      text: string,
    ) => ({
      ...CARD.sentences[0],
      id,
      original,
      versions: [{ id: "1", kind: "join", text, original: both }],
    });
    render(
      <Host
        card={{
          ...CARD,
          sentences: [
            join("M1", first, `${first} ${between}`, "Classes and illness."),
            join("M2", last, `${between} ${last}`, "Illness and grade 3."),
          ],
        }}
      />,
    );
    const [one, two] = screen.getAllByRole("button", { name: "Use “Join”" });
    expect(two).toBeEnabled();
    await user.click(one);
    expect(two).toBeDisabled();
    expect(two.closest("li")).toHaveTextContent(
      "You already replaced part of this",
    );
    // Taking the first back opens the second.
    await user.click(press("Change “Empty caveat”"));
    expect(
      screen.getAllByRole("button", { name: "Use “Join”" })[1],
    ).toBeEnabled();
  });

  it("takes back what an earlier draft had", async () => {
    const user = userEvent.setup();
    const before = "Attendance goes up by 2 percent in small classes.";
    const card = {
      ...CARD,
      whole: {
        ...CARD.whole!,
        versions: [{ id: "1", kind: "earlier draft", text: before }],
      },
    };
    render(<Host card={card} />);
    await user.click(
      screen.getByRole("button", { name: "Use your earlier draft" }),
    );
    expect(annotations.P12).toMatchObject({ status: "accept", version: "1" });
    expect(annotations.M4).toBeUndefined();
    expect(screen.getByText("From your earlier draft")).toBeVisible();
    expect(screen.getByText(before)).toBeVisible();
    // It is a choice to take back, not a text of theirs to go on with.
    await user.click(screen.getByRole("button", { name: "Change" }));
    expect(annotations.P12.status).toBe("");
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("says when most of the wording is in the earlier draft", () => {
    const card = { ...CARD, paragraph: { ...CARD.paragraph, stood: true } };
    render(<Host card={card} />);
    expect(
      screen.getByText("Most of this wording is in your earlier draft."),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Use your earlier draft" }),
    ).toBeNull();
  });
});

describe("why a paragraph reads as AI, and what its sentences need", () => {
  const facts = () =>
    screen
      .getAllByRole("term")
      .map((term) => `${term.textContent}: ${term.nextSibling?.textContent}`);
  const checked = (checked: boolean | undefined, sentences = false) => ({
    ...CARD,
    paragraph: { ...CARD.paragraph, checked },
    sentences: sentences ? CARD.sentences : [],
  });

  it("are told apart, each under its own name", () => {
    const { unmount } = render(<Host card={checked(true, true)} />);
    expect(facts()).toEqual([
      "Reads as AI: Every sentence has the same shape.",
      "Sentences: 1 to edit",
    ]);
    // Each name looks like the words it is about: the reader's on gray, and a
    // habit's underlined in its row as in the text.
    const text = screen.getByRole("blockquote");
    expect(text.querySelector("mark.is-quote")).toHaveTextContent(
      "The gain is largest",
    );
    expect(screen.getByText("Reads as AI")).toHaveClass("is-quote");
    expect(text.querySelector("mark.is-habit")).toHaveTextContent(
      "also reflects",
    );
    const row = screen.getByRole("list", { name: "Sentences" });
    expect(row.querySelector("mark.is-habit")).toHaveTextContent(
      "also reflects",
    );
    expect(screen.getByText("Empty caveat")).toHaveAttribute(
      "title",
      "States a limit or a defense that changes nothing for the reader",
    );
    unmount();
  });

  it("say when no habit was found, and when nobody looked", () => {
    const { rerender } = render(<Host card={checked(true)} />);
    expect(facts()[1]).toBe("Sentences: No habits found");
    rerender(<Host card={checked(false)} />);
    expect(facts()[1]).toBe("Sentences: Not checked");
    // An earlier review doesn't say which.
    rerender(<Host card={checked(undefined)} />);
    expect(facts()).toEqual([
      "Reads as AI: Every sentence has the same shape.",
    ]);
    // A paragraph with only a line a chat window left doesn't read as AI.
    rerender(<Host card={{ ...CARD, whole: undefined }} />);
    expect(screen.queryByRole("term")).toBeNull();
    expect(screen.getByRole("article")).toHaveTextContent("Empty caveat");
  });

  it("say when a sentence has no suggestion", () => {
    const [mark] = CARD.sentences;
    render(<Host card={{ ...CARD, sentences: [{ ...mark, versions: [] }] }} />);
    expect(
      screen.getByText("No suggestion was good enough to offer."),
    ).toBeVisible();
    expect(press("Keep “Empty caveat”")).toBeVisible();
  });

  it("don't blame a suggestion nobody wrote", () => {
    const [mark] = CARD.sentences;
    const unwritten = { ...mark, versions: [], unwritten: true };
    render(<Host card={{ ...CARD, sentences: [unwritten] }} />);
    expect(
      screen.getByText("No suggestion was written for this sentence."),
    ).toBeVisible();
    expect(screen.queryByText(/good enough/)).toBeNull();
    expect(press("Keep “Empty caveat”")).toBeVisible();
  });

  it("names another paragraph as the author knows it", () => {
    const card = {
      ...CARD,
      paragraph: {
        ...CARD.paragraph,
        reason: "Repeats P3’s claim, P9 and P400.",
      },
    };
    const { rerender } = render(
      <Host
        card={card}
        namePassage={(paragraph) =>
          paragraph === 3
            ? { label: "Edit 2", href: "#card-2" }
            : paragraph === 9
              ? { label: "the passage on p. 4" }
              : undefined
        }
      />,
    );
    const reason = () => screen.getAllByRole("definition")[0];
    expect(reason()).toHaveTextContent(
      "Repeats Edit 2’s claim, the passage on p. 4 and P400.",
    );
    expect(screen.getByRole("link", { name: "Edit 2" })).toHaveAttribute(
      "href",
      "#card-2",
    );
    // Without names the reason stays as the reader wrote it.
    rerender(<Host card={card} />);
    expect(reason()).toHaveTextContent("Repeats P3’s claim, P9 and P400.");
  });

  it("opens its paragraph in the project’s files", async () => {
    const user = userEvent.setup();
    const onSource = vi.fn();
    const { rerender } = render(<Host onSource={onSource} />);
    await user.click(press("Open in Files"));
    expect(onSource).toHaveBeenLastCalledWith(CARD.whole);
    rerender(<Host card={{ ...CARD, whole: undefined }} onSource={onSource} />);
    await user.click(press("Open in Files"));
    expect(onSource).toHaveBeenLastCalledWith(CARD.sentences[0]);
    rerender(<Host />);
    expect(screen.queryByRole("button", { name: "Open in Files" })).toBeNull();
  });
});
