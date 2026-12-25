import { describe, expect, it } from "vitest";
import {
  BEHIND,
  currentText,
  decisionName,
  editNumbers,
  inForce,
  isDecided,
  isTaken,
  keptIn,
  keptText,
  neighbors,
  notOffered,
  openCuts,
  paperOpenings,
  paragraphPieces,
  readingCards,
  readingProgress,
  readingSections,
  reasonParts,
  sentenceEdits,
  sentencesChecked,
  sentenceState,
  withoutOverlaps,
  workOrder,
  type Decisions,
  type ReadingCard,
} from "./reading";
import type { DocumentEdit, EditSet, ReadParagraph } from "./reviewTypes";

const FIRST = "Smaller classes raise attendance by 2 percent.";
const CAVEAT = "Attendance also reflects illness, weather, and transport.";
const LAST = "The gain is largest in grade 3 (Rivera et al. 2004).";

const paragraph = (fields: Partial<ReadParagraph>): ReadParagraph => ({
  number: 1,
  chapter: "Introduction",
  page: 1,
  verdict: "ai",
  quote: "also reflects illness",
  reason: "A list that leads nowhere.",
  text: `${FIRST} ${CAVEAT} ${LAST}`,
  ...fields,
});
const whole = (row: ReadParagraph): DocumentEdit => ({
  id: `P${row.number}`,
  location: "",
  original: row.text,
  reason: row.reason ?? "",
  check: "",
  versions: [],
  whole: true,
  paragraph: row.number,
  keep: ["2 percent", "grade 3", "Rivera et al. 2004"],
});
const sentence = (fields: Partial<DocumentEdit>): DocumentEdit => ({
  id: "M1",
  kind: "Empty caveat",
  location: "",
  original: CAVEAT,
  words: ["also reflects illness"],
  reason: "Nothing follows from it.",
  check: "",
  versions: [
    { id: "1", kind: "cut" },
    { id: "2", kind: "trim", text: "Illness keeps some children home." },
  ],
  paragraph: 1,
  ...fields,
});
const card = (
  sentences: DocumentEdit[] = [sentence({})],
  fields: Partial<ReadParagraph> = {},
): ReadingCard => {
  const row = paragraph(fields);
  return { number: 1, paragraph: row, whole: whole(row), sentences };
};
const set = (
  paragraphs: ReadParagraph[],
  edits: DocumentEdit[] = [],
): EditSet => ({
  schema_version: 2,
  source_step_id: "",
  source_hash: "",
  edits,
  reading: {
    test: {
      finished: true,
      passed: true,
      human: 24,
      human_wrong: 0,
      ai: 24,
      ai_missed: 1,
    },
    paragraphs,
  },
  brief: {},
});

describe("cards", () => {
  const rows = [
    paragraph({ number: 1 }),
    paragraph({ number: 2, verdict: "clear", quote: "", reason: "" }),
    paragraph({ number: 3 }),
  ];
  const edits = [
    whole(rows[0]),
    sentence({}),
    sentence({ id: "M2" }),
    sentence({ id: "M3", kind: "Chat leftover", paragraph: 2 }),
    whole(rows[2]),
  ];

  it("number the paragraphs that have edits", () => {
    expect(editNumbers(set(rows, edits))).toEqual([1, 1, 1, 2, 3]);
    // Before a reader judged paragraphs, every edit had its own number.
    expect(editNumbers({ edits })).toEqual([1, 2, 3, 4, 5]);
  });

  it("hold a paragraph and the edits of its sentences", () => {
    const cards = readingCards(set(rows, edits));
    expect(
      cards.map(({ number, whole, sentences }) => [
        number,
        whole?.id,
        sentences.map(({ id }) => id),
      ]),
    ).toEqual([
      [1, "P1", ["M1", "M2"]],
      [2, undefined, ["M3"]],
      [3, "P3", []],
    ]);
  });
});

describe("sections", () => {
  const rows = [
    paragraph({ number: 1, chapter: "Abstract and introduction" }),
    paragraph({ number: 2, chapter: "1. Data", verdict: "clear" }),
    paragraph({ number: 3, chapter: "1. Data", behind: true, footnote: true }),
    paragraph({ number: 4, chapter: "2. Results" }),
    paragraph({ number: 5, chapter: "2.5 Aside", verdict: "short" }),
    paragraph({ number: 6, chapter: "3. Conclusion" }),
    paragraph({ number: 7, chapter: "Appendix", behind: true }),
  ];
  const value = set(rows, rows.filter((r) => r.verdict === "ai").map(whole));

  it("follow the paper, with what is behind it last", () => {
    expect(
      readingSections(value).map(({ name, ai, clear, cards }) => [
        name,
        ai,
        clear,
        cards.length,
      ]),
    ).toEqual([
      ["Abstract and introduction", 1, 0, 1],
      ["1. Data", 0, 1, 0],
      ["2. Results", 1, 0, 1],
      ["3. Conclusion", 1, 0, 1],
      [BEHIND, 2, 0, 2],
    ]);
  });

  it("are worked through front, conclusion, body, notes", () => {
    expect(workOrder(readingSections(value)).map(({ name }) => name)).toEqual([
      "Abstract and introduction",
      "3. Conclusion",
      "1. Data",
      "2. Results",
      BEHIND,
    ]);
  });

  it("are the front or the end only by what the whole heading says", () => {
    const names = (chapters: string[]) =>
      workOrder(
        readingSections(
          set(
            chapters.map((chapter, index) =>
              paragraph({ number: index + 1, chapter }),
            ),
          ),
        ),
      ).map(({ name }) => name);
    const body = [
      "2. Data",
      "3. The Introduction of the Euro",
      "4. Job Openings",
      "5. Abstract and Routine Tasks",
      "Introduction to Class Size",
      "6. Drawing Conclusions from Attendance",
      "Summary and Data",
    ];
    for (const front of [
      "1. Introduction",
      "I. INTRODUCTION",
      "I Introduction",
      "Abstract & Introduction:",
      "1. Introduction and Motivation",
      "Opening",
      "",
    ])
      expect(names([...body, front])).toEqual([front, ...body]);
    for (const end of [
      "7. Conclusion",
      "VII. Conclusions.",
      "Concluding Remarks",
      "Conclusion: What Schools Can Do",
      "7 Summary and Conclusions",
      "Policy Lessons and Conclusion",
    ])
      expect(names([...body, end])).toEqual([end, ...body]);
  });

  it("are found again at the paper's own headings", () => {
    expect(paperOpenings(rows)).toEqual([
      "Abstract and introduction",
      "1. Data",
      "2. Results",
      "2.5 Aside",
      "3. Conclusion",
      BEHIND,
    ]);
  });

  it("leave the count when the author rewrites them", () => {
    const sections = readingSections(value);
    const decisions: Decisions = { P1: { status: "reject" } };
    expect(readingProgress(sections, decisions)).toEqual({
      decided: 1,
      total: 5,
    });
    expect(
      readingProgress(sections, {
        ...decisions,
        "section:2. Results": { status: "done" },
      }),
    ).toEqual({ decided: 1, total: 4 });
  });
});

describe("decisions", () => {
  const two = card([
    sentence({}),
    sentence({ id: "M2", original: LAST, words: ["is largest"] }),
  ]);

  it("settle a paragraph as a whole or sentence by sentence", () => {
    expect(isDecided(two, {})).toBe(false);
    expect(isDecided(two, { M1: { status: "accept" } })).toBe(false);
    expect(
      isDecided(two, { M1: { status: "accept" }, M2: { status: "reject" } }),
    ).toBe(true);
    expect(isDecided(two, { P1: { status: "accept", text: "New." } })).toBe(
      true,
    );
    // A draft isn't a decision, and without sentence edits nothing is decided
    // by default.
    expect(isDecided(card([]), { P1: { status: "", text: "New" } })).toBe(
      false,
    );
  });

  it("leave the text the paragraph keeps", () => {
    const cut = { M1: { status: "accept", version: "1" } };
    expect(currentText(two, cut)).toBe(`${FIRST} ${LAST}`);
    expect(
      keptText(two, {
        M1: { status: "accept", version: "2" },
        M2: { status: "reject" },
      }),
    ).toBe(`${FIRST} Illness keeps some children home. ${LAST}`);
    expect(
      keptText(two, { ...cut, P1: { status: "accept", text: "Mine." } }),
    ).toBe("Mine.");
    expect(keptText(two, { P1: { status: "reject" } })).toBe(
      two.paragraph.text,
    );
  });

  it("put in a version that also replaces the sentence beside it", () => {
    const joined = card([
      sentence({
        // The document's own line break.
        original: CAVEAT.replace("illness, ", "illness,\n"),
        versions: [
          {
            id: "1",
            kind: "join",
            text: "Smaller classes raise attendance by 2 percent, illness aside.",
            original: `${FIRST} ${CAVEAT}`,
          },
        ],
      }),
    ]);
    expect(currentText(joined, { M1: { status: "accept" } })).toBe(
      `Smaller classes raise attendance by 2 percent, illness aside. ${LAST}`,
    );
  });

  describe("on two joins that take in the same sentence", () => {
    const join = (id: string, original: string, both: string, text: string) =>
      sentence({
        id,
        original,
        versions: [{ id: "1", kind: "join", text, original: both }],
      });
    const joined = card([
      join("M1", FIRST, `${FIRST} ${CAVEAT}`, "Classes and illness."),
      join("M2", LAST, `${CAVEAT} ${LAST}`, "Illness and grade 3."),
    ]);
    const [one, two] = joined.sentences;
    const accept = { status: "accept", version: "1" };

    it("offer only the one that wasn't used", () => {
      expect(isTaken(joined, two, two.versions![0], {})).toBe(false);
      expect(isTaken(joined, two, two.versions![0], { M1: accept })).toBe(true);
      expect(isTaken(joined, one, one.versions![0], { M2: accept })).toBe(true);
      expect(currentText(joined, { M2: accept })).toBe(
        `${FIRST} Illness and grade 3.`,
      );
    });

    it("leave the first when both were saved", () => {
      const kept = withoutOverlaps([joined], { M1: accept, M2: accept });
      expect(kept).toEqual({ M1: accept, M2: { ...accept, status: "" } });
      expect(currentText(joined, kept)).toBe(`Classes and illness. ${LAST}`);
      expect(isDecided(joined, kept)).toBe(false);
      // Without one, nothing is copied or changed.
      const apart = { M1: accept, M2: { status: "reject" } };
      expect(withoutOverlaps([joined], apart)).toBe(apart);
    });
  });

  it("count only where they are still in force", () => {
    const rows = [
      paragraph({ number: 1, chapter: "Introduction" }),
      paragraph({ number: 2, chapter: "1. Data" }),
    ];
    const value = set(rows, [
      whole(rows[0]),
      sentence({}),
      whole(rows[1]),
      sentence({ id: "M2", paragraph: 2 }),
    ]);
    const accept = { status: "accept", version: "2" };
    const saved = { M1: accept, M2: accept };
    expect(inForce(value, saved)).toEqual(saved);
    const rewriting = { "section:1. Data": { status: "done" } };
    expect(inForce(value, { ...saved, ...rewriting })).toEqual({
      M1: accept,
      ...rewriting,
    });
    const own = { P1: { status: "accept", text: "Mine." } };
    expect(inForce(value, { ...saved, ...own })).toEqual({
      M2: accept,
      ...own,
    });
  });

  it("are named by what they did", () => {
    expect(decisionName(two, { P1: { status: "accept", text: "A" } })).toBe(
      "Your own wording",
    );
    expect(
      decisionName(two, { M1: { status: "reject" }, M2: { status: "reject" } }),
    ).toBe("Kept as it is");
    expect(
      decisionName(two, {
        M1: { status: "accept", version: "1" },
        M2: { status: "accept", version: "2" },
      }),
    ).toBe("1 cut · 1 reworded by AI");
  });

  it("take a paragraph's sentences out of the cuts", () => {
    const row = paragraph({});
    const sections = readingSections(
      set(
        [row],
        [whole(row), sentence({}), sentence({ id: "M2", versions: [] })],
      ),
    );
    const ids = (decisions: Decisions) =>
      openCuts(sections, decisions).map(({ edit }) => edit.id);
    expect(ids({})).toEqual(["M1"]);
    expect(ids({ M1: { status: "reject" } })).toEqual([]);
    expect(ids({ P1: { status: "accept", text: "Mine." } })).toEqual([]);
    expect(ids({ "section:Introduction": { status: "done" } })).toEqual([]);
  });

  it("say which edits are no suggestion", () => {
    const row = paragraph({});
    const value = set([row], [whole(row), sentence({})]);
    expect([...notOffered(value, {})]).toEqual(["P1"]);
    expect([
      ...notOffered(value, { P1: { status: "accept", text: "Mine." } }),
    ]).toEqual(["P1", "M1"]);
    expect([
      ...notOffered(value, { "section:Introduction": { status: "done" } }),
    ]).toEqual(["P1", "M1"]);
    // A review from before keeps every suggestion.
    expect(notOffered({ ...value, reading: undefined }, {}).size).toBe(0);
  });
});

describe("the paragraph as it stands", () => {
  const read = (item: ReadingCard, decisions: Decisions = {}) =>
    paragraphPieces(item, decisions).map(({ text, quote, habit, gone }) =>
      gone
        ? `-${text}-`
        : `${quote ? "«" : ""}${habit ? "_" : ""}${text}${habit ? "_" : ""}${quote ? "»" : ""}`,
    );

  it("marks the reader's words and each habit's, where they overlap too", () => {
    expect(read(card([sentence({ words: ["illness, weather"] })]))).toEqual([
      `${FIRST} Attendance `,
      "«also reflects »",
      "«_illness_»",
      "_, weather_",
      `, and transport. ${LAST}`,
    ]);
  });

  it("finds a quotation with other quotation marks, case, or a gap", () => {
    expect(
      read(
        card([], {
          text: "The “class-size effect” matters – a lot. Rooms are small.",
          quote: '"the "class-size effect" ... rooms are"',
        }),
      ),
    ).toEqual([
      "«The “class-size effect”»",
      " matters – a lot. ",
      "«Rooms are»",
      " small.",
    ]);
  });

  it("never ends a quotation inside a word", () => {
    expect(
      read(
        card([], {
          text: "Schools near the cutoff.",
          quote: "ools near the cut",
        }),
      ),
    ).toEqual(["«Schools near the cutoff»", "."]);
  });

  it("keeps a formula in one piece", () => {
    expect(
      read(
        card([], {
          text: "Attendance is $a_t = b n_t$ in each class.",
          quote: "b n_t$ in each",
        }),
      ),
    ).toEqual(["Attendance is ", "«$a_t = b n_t$ in each»", " class."]);
  });

  it("strikes what was cut and shows what was put in", () => {
    expect(read(card(), { M1: { status: "accept", version: "1" } })).toEqual([
      `${FIRST} `,
      `-${CAVEAT}-`,
      ` ${LAST}`,
    ]);
    expect(read(card(), { M1: { status: "accept", version: "2" } })[1]).toBe(
      "Illness keeps some children home.",
    );
  });
});

it("finds what has to be kept, whatever the spacing", () => {
  expect(
    keptIn("Attendance rises by 2\n percent.", ["2 percent", "grade 3"]),
  ).toEqual([true, false]);
});

it.each([
  // A number that is only part of another one was dropped.
  ["2 percent", "Attendance rises by 12 percent."],
  ["2%", "Attendance rises by 12%."],
  ["2%", "Attendance rises by 1.2%."],
  ["3", "In 2013, 1.3 more came."],
  ["3", "Attendance rises by 3.5."],
  ["3", "There are 3,500 pupils."],
  ["500", "There are 3,500 pupils."],
  ["$5", "It costs $5.50 or $50."],
  ["Table 1", "Table 10 and Table 1.2 show attendance."],
  ["2 percent", "Attendance rises by 2 percentage points."],
])("misses %s in: %s", (item, text) => {
  expect(keptIn(text, [item])).toEqual([false]);
});

it.each([
  ["3", "The gain is largest in grade 3."],
  ["3", "The grade-3 gain is largest."],
  ["3", "In 13 schools, 3 gain."],
  ["3", "Columns 1,3 show attendance."],
  // The review itself takes these numbers from such words.
  ["1990", "Classes shrank in the 1990s."],
  ["Tables 1", "Tables 1,2 show attendance."],
  ["3 percentage point", "Attendance rises by 3 percentage points."],
  ["2\\%", "It rises by 2\\% \\citep{rivera}."],
  ["\\citep{rivera}", "It rises\\citep{rivera}."],
  ["$a_t$", "Let$a_t$be attendance."],
  ["Rivera et al. (2004)", "As Rivera et al. (2004)3 show."],
])("finds %s in: %s", (item, text) => {
  expect(keptIn(text, [item])).toEqual([true]);
});

it("finds its way in a paragraph that names İmrohoroğlu", () => {
  const name = "Class size follows İmrohoroğlu (2003).";
  const item = card([sentence({ words: ["Attendance Also"] })], {
    text: `${name} ${CAVEAT} ${LAST}`,
    quote: "İmrohoroğlu (2003)",
  });
  const marked = paragraphPieces(item, {});
  expect(marked.find((piece) => piece.quote)?.text).toBe("İmrohoroğlu (2003)");
  expect(marked.find((piece) => piece.habit)?.text).toBe("Attendance also");
  expect(neighbors(item, item.sentences[0], {})).toEqual({
    before: name,
    after: LAST,
  });
  expect(currentText(item, { M1: { status: "accept", version: "1" } })).toBe(
    `${name} ${LAST}`,
  );
});

it("reads a cut between the sentences beside it", () => {
  expect(neighbors(card(), sentence({}), {})).toEqual({
    before: FIRST,
    after: LAST,
  });
  // An abbreviation ends no sentence, and a cut neighbor is no neighbor.
  const item = card(
    [sentence({ id: "M0", original: FIRST, words: [] }), sentence({})],
    {
      text: `Rivera et al. Report the opposite. ${FIRST} ${CAVEAT}`,
    },
  );
  expect(
    neighbors(item, item.sentences[1], {
      M0: { status: "accept", version: "1" },
    }),
  ).toEqual({ before: "Rivera et al. Report the opposite.", after: "" });
});

it("reads wording that took in the sentence before it beside the next one", () => {
  const join = {
    id: "1",
    kind: "join",
    original: `${FIRST} ${CAVEAT}`,
    text: "Classes and illness.",
  };
  const item = card([sentence({ versions: [join] })]);
  expect(
    neighbors(item, item.sentences[0], { M1: { status: "accept" } }),
  ).toEqual({ before: "", after: LAST });
});

describe("what is known of a paragraph's sentences", () => {
  const card = (
    fields: Partial<ReadParagraph>,
    sentences: DocumentEdit[] = [],
  ) => ({ paragraph: paragraph(fields), sentences });

  it("is apart from how the paragraph reads", () => {
    expect(sentenceState(card({ checked: true }, [sentence({})]))).toBe(
      "edits",
    );
    expect(sentenceState(card({ checked: true }))).toBe("none");
    expect(sentenceState(card({ checked: false }))).toBe("unchecked");
    // An earlier review doesn't say, and what a chat window left is found in
    // any paragraph.
    expect(sentenceState(card({}))).toBeNull();
    expect(sentenceState(card({}, [sentence({})]))).toBe("edits");
  });

  it("is counted for a section and for the paper", () => {
    const rows = [
      paragraph({ number: 1, checked: true }),
      paragraph({ number: 2, checked: false }),
      paragraph({ number: 3, verdict: "clear" }),
    ];
    const reading = { test: {} as never, paragraphs: rows };
    expect(sentencesChecked(reading)).toEqual({ checked: 1, ai: 2 });
    expect(
      sentencesChecked({
        ...reading,
        paragraphs: rows.map((row) => {
          const older = { ...row };
          delete older.checked;
          return older;
        }),
      }),
    ).toBeNull();
    const cards = [
      { number: 1, paragraph: rows[0], sentences: [sentence({})] },
      {
        number: 2,
        paragraph: rows[1],
        sentences: [sentence({ id: "M2" }), sentence({ id: "M3" })],
      },
    ];
    expect(sentenceEdits({ cards })).toBe(3);
  });
});

it("sets apart the paragraphs a reason names by the reader's numbers", () => {
  const parts = (reason: string, text = "Plain text.") =>
    reasonParts({ reason, text });
  expect(parts("It lists without saying why.")).toEqual([
    "It lists without saying why.",
  ]);
  expect(parts("Repeats P5’s claim, as P12 and P7 do.")).toEqual([
    "Repeats ",
    5,
    "’s claim, as ",
    12,
    " and ",
    7,
    " do.",
  ]);
  expect(parts("P3 says it first.")).toEqual([3, " says it first."]);
  // Part of a longer word is no paragraph, and neither is a name the
  // paragraph uses itself, such as a percentile.
  expect(parts("See GDP5 and CP12.")).toEqual(["See GDP5 and CP12."]);
  expect(parts("The P50 gap repeats.", "The P50 gap widened.")).toEqual([
    "The P50 gap repeats.",
  ]);
  expect(parts("")).toEqual([]);
});
