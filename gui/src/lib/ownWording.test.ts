import { describe, expect, it } from "vitest";
import { absentChoices, withChoices } from "./ownWording";
import type { DocumentEdit, EditVersion } from "./reviewTypes";

const sentence = (
  id: string,
  original: string,
  version: Partial<EditVersion> = {},
): DocumentEdit => ({
  id,
  location: "",
  original,
  reason: "",
  check: "",
  versions: [{ id: "1", kind: "cut", ...version }],
});
/** A paragraph as the review read it, with these edits in it. */
const paragraph = (text: string, ...sentences: DocumentEdit[]) => ({
  paragraph: {
    number: 1,
    chapter: "1. Data",
    verdict: "ai" as const,
    text: text.replace(/\s+/g, " "),
  },
  whole: { ...sentence("P1", text), whole: true, versions: [] },
  sentences,
});
const all = (card: ReturnType<typeof paragraph>) =>
  Object.fromEntries(
    card.sentences.map(({ id }) => [id, { status: "accept", version: "1" }]),
  );

describe("in a review of LaTeX", () => {
  const source = `Classes shrink by 2\\% \\citep{rivera}. % check this
Attendance rises. It also reflects
illness.
Grade 3 gains most.\\footnote{See the register.}`;

  it("puts cuts and rewordings in, and leaves the lines around them", () => {
    const card = paragraph(
      source,
      sentence("M1", "Attendance rises.", {
        text: "Attendance rises by 1\\%, as 5% of \\citet{lee} do.",
      }),
      sentence("M2", "It also reflects\nillness."),
    );
    expect(withChoices(card, all(card), source))
      .toBe(`Classes shrink by 2\\% \\citep{rivera}. % check this
Attendance rises by 1\\%, as 5\\% of \\citet{lee} do.
Grade 3 gains most.\\footnote{See the register.}`);
    // Nothing decided, nothing changed.
    expect(withChoices(card, {}, source)).toBe(source);
    expect(withChoices(card, { M2: { status: "reject" } }, source)).toBe(
      source,
    );
  });

  it("finds a short sentence and not the end of a longer one", () => {
    const start = (text: string, original: string, version = {}) => {
      const card = paragraph(text, sentence("M1", original, version));
      return withChoices(card, all(card), text);
    };
    expect(
      start("Profit rose. Costs fell. It rose.", "It rose.", {
        text: "Output grew.",
      }),
    ).toBe("Profit rose. Costs fell. Output grew.");
    expect(
      start("When demand grew, prices rose. Prices rose.", "Prices rose."),
    ).toBe("When demand grew, prices rose.");
  });

  it("puts a join in for both sentences", () => {
    const card = paragraph(
      source,
      sentence("M1", "It also reflects\nillness.", {
        text: "Attendance rises, illness aside.",
        original: "Attendance rises. It also reflects\nillness.",
      }),
    );
    expect(withChoices(card, all(card), source)).toContain(
      "% check this\nAttendance rises, illness aside.\nGrade 3",
    );
  });

  it("doesn't leave a footnote without its sentence", () => {
    const card = paragraph(source, sentence("M1", "Grade 3 gains most."));
    const text = withChoices(card, all(card), source);
    expect(text).toBe(source);
    expect(absentChoices(card, all(card), text, source)).toMatchObject([
      { edit: { id: "M1" }, cut: true, words: "Grade 3 gains most." },
    ]);
  });
});

describe("in a project's LaTeX", () => {
  const paper =
    "The “class-size effect” is 2% – a lot. It costs $5 & more. Attendance rises (Rivera 2004).";
  const source =
    "The ``class-size effect'' is 2\\% -- a lot. It costs \\$5 \\& more. Attendance rises \\citep{rivera}.";

  it("finds a sentence that LaTeX spells another way", () => {
    const card = paragraph(
      paper,
      sentence("M1", "The “class-size effect” is 2% – a lot.", {
        kind: "say it",
        text: "The “effect” is 2% — $5 a pupil, R&D aside.",
      }),
      sentence("M2", "It costs $5 & more."),
    );
    const text = withChoices(card, all(card), source);
    expect(text).toBe(
      "The ``effect'' is 2\\% --- \\$5 a pupil, R\\&D aside. Attendance rises \\citep{rivera}.",
    );
    expect(absentChoices(card, all(card), text, source)).toEqual([]);
  });

  it("says when it can't find one", () => {
    const card = paragraph(
      paper,
      sentence("M1", "Attendance rises (Rivera 2004)."),
    );
    const text = withChoices(card, all(card), source);
    expect(text).toBe(source);
    expect(absentChoices(card, all(card), text, source)).toMatchObject([
      { edit: { id: "M1" }, cut: true, found: false },
    ]);
  });

  it("puts in a formula only as the LaTeX has it", () => {
    const formula = (text: string) => {
      const card = paragraph(
        "Attendance is $a_t$ here.",
        sentence("M1", "Attendance is $a_t$ here.", { kind: "trim", text }),
      );
      const source = "Attendance is $a_t$ here. ";
      return withChoices(
        { ...card, whole: sentence("P1", "another reading") },
        all(card),
        source,
      );
    };
    expect(formula("It is $a_t$, 100%.")).toBe("It is $a_t$, 100\\%. ");
    expect(formula("It is $b_t$.")).toBe("Attendance is $a_t$ here. ");
  });
});

describe("the choices a text doesn't have", () => {
  const card = paragraph(
    "Attendance rises. It reflects illness. Attendance rises.",
    sentence("M1", "It reflects illness."),
    sentence("M2", "Attendance rises.", {
      kind: "trim",
      text: "It rises.",
    }),
  );
  const absent = (text: string) =>
    absentChoices(card, all(card), text).map(({ edit, words }) => [
      edit.id,
      words,
    ]);

  it("are those whose sentence still stands there", () => {
    expect(absent("It rises. Attendance rises.")).toEqual([]);
    expect(absent("It rises. It reflects illness.")).toEqual([
      ["M1", "It reflects illness."],
    ]);
    expect(absent("Attendance rises. Attendance  rises.")).toEqual([
      ["M2", "It rises."],
    ]);
    // Words of their own in its place are an answer too.
    expect(absent("Attendance goes up.")).toEqual([]);
  });
});
