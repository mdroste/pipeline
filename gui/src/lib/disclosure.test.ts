import { describe, expect, it } from "vitest";
import {
  disclosureSentence,
  modelSentences,
  readerTestLine,
  usedLine,
  writingModel,
} from "./disclosure";
import { withChoices } from "./ownWording";
import type { DocumentEdit } from "./reviewTypes";
import type { ProviderModelUsage, StepModelUsage } from "./runProvenance";

const test = {
  finished: true,
  passed: true,
  human: 24,
  human_wrong: 0,
  ai: 24,
  ai_missed: 0,
};

describe("the reader test in one line", () => {
  it("gives the counts, a wrong human one first", () => {
    expect(readerTestLine(test)).toBe(
      "All 24 human passages read as human. 24 of 24 AI passages read as AI.",
    );
    expect(readerTestLine({ ...test, human_wrong: 1, ai_missed: 3 })).toBe(
      "1 of 24 human passages read as AI. 21 of 24 AI passages read as AI.",
    );
    expect(readerTestLine({ ...test, finished: false })).toBe(
      "The reader test didn’t finish.",
    );
  });
});

describe("wording the model wrote", () => {
  const edit = (
    id: string,
    versions: DocumentEdit["versions"],
  ): DocumentEdit => ({
    id,
    location: "1. Results, p. 3",
    original: "Hours worked offer a window onto effort.",
    reason: "",
    check: "",
    versions,
  });
  const cut = { id: "1", kind: "cut" };
  const say = { id: "2", kind: "say it", text: "Hours measure effort." };
  const edits = [
    edit("P4", []),
    edit("M1", [cut, say]),
    edit("M2", [cut, say]),
    edit("M3", [say]),
    edit("M4", [say]),
    edit("M5", [say]),
  ];

  it("leaves out cuts, the author's own text, and what they didn't accept", () => {
    expect(
      modelSentences(edits, {
        P4: { status: "accept", text: "We measure effort by hours." },
        M1: { status: "accept", version: "1" },
        M2: { status: "accept", version: "2" },
        // The first version, when the choice doesn't name one.
        M3: { status: "accept" },
        M4: { status: "accept", version: "2", text: "Hours are effort." },
        M5: { status: "reject" },
      }),
    ).toBe(2);
    expect(modelSentences(edits, { M1: { status: "accept" } })).toBe(0);
    expect(modelSentences(edits, {})).toBe(0);
  });

  it("counts a suggestion that stayed in the author's own paragraph", () => {
    const paragraph = (id: string, versions: DocumentEdit["versions"]) =>
      ({
        id,
        whole: true,
        paragraph: 4,
        versions,
      }) as DocumentEdit;
    const sentence = {
      id: "M1",
      paragraph: 4,
      versions: [{ id: "1", kind: "trim", text: "Hours measure effort." }],
    } as DocumentEdit;
    const edits = [paragraph("P4", []), sentence];
    const own = (text: string) => ({ P4: { status: "accept", text } });
    expect(
      modelSentences(edits, own("We count hours.\nHours  measure effort.")),
    ).toBe(1);
    expect(modelSentences(edits, own("We count hours."))).toBe(0);
    // What an earlier draft had is the author's.
    const earlier = [
      { id: "1", kind: "earlier draft", text: "We count hours." },
    ];
    expect(
      modelSentences([paragraph("P4", earlier), sentence], {
        P4: { status: "accept", version: "1" },
      }),
    ).toBe(0);
  });

  it("counts a suggestion that went into the project's LaTeX", () => {
    const original = "Attendance also reflects illness.";
    const text = `Classes shrink. ${original}`;
    const whole = {
      id: "P4",
      whole: true,
      paragraph: 4,
      original: text,
      versions: [],
    } as unknown as DocumentEdit;
    const count = (wording: string) => {
      const sentence = {
        id: "M1",
        paragraph: 4,
        original,
        versions: [{ id: "1", kind: "say it", text: wording }],
      } as DocumentEdit;
      const card = {
        whole,
        sentences: [sentence],
        paragraph: { number: 4, chapter: "", verdict: "ai" as const, text },
      };
      const source = `Classes shrink \\citep{rivera}.\n${original}`;
      const own = withChoices(
        card,
        { M1: { status: "accept", version: "1" } },
        source,
      );
      expect(own).not.toContain(original);
      // As the author's text has it, and as the paper prints it.
      return [own, `Classes shrink. ${wording}`].map((text) =>
        modelSentences([whole, sentence], { P4: { status: "accept", text } }),
      );
    };
    expect(
      count("Attendance rises by 2% – a lot – at the school’s “small” sites."),
    ).toEqual([1, 1]);
    expect(count("Classes changed attendance by −2 … or $5 a day.")).toEqual([
      1, 1,
    ]);
    // Words of their own in its place are theirs.
    expect(
      modelSentences(
        [
          { ...edit("P4", []), whole: true, paragraph: 4 },
          {
            ...edit("M1", [{ id: "1", kind: "trim", text: "Up by 2%." }]),
            paragraph: 4,
          },
        ],
        { P4: { status: "accept", text: "Up by 3\\%." } },
      ),
    ).toBe(0);
  });

  it("counts them and drafts a sentence", () => {
    expect(usedLine(14)).toBe("14 sentences use wording the model wrote.");
    expect(usedLine(1)).toBe("1 sentence uses wording the model wrote.");
    expect(disclosureSentence(14, "gpt-6.3-astra")).toBe(
      "We used gpt-6.3-astra through Pipeline to suggest wording for 14 sentences and reviewed each one.",
    );
    expect(disclosureSentence(1, "")).toBe(
      "We used a language model through Pipeline to suggest wording for one sentence and reviewed it.",
    );
  });
});

describe("the model that wrote it", () => {
  const usage = (model: string) => ({ model }) as ProviderModelUsage;
  const row = (step_id: string, model: string) =>
    ({ step_id, model }) as StepModelUsage;

  it("is the writing step's, and otherwise the run's", () => {
    const run = [usage("claude-opus-5-6"), usage("gpt-6.3-astra")];
    expect(
      writingModel({
        usage: run,
        step_usage: [
          row("declaude_find_read/item_001", "claude-opus-5-6"),
          row("declaude_rewrite/item_001", "gpt-6.3-astra (expected)"),
          row("declaude_rewrite/item_002", "gpt-6.3-astra"),
        ],
      }),
    ).toBe("gpt-6.3-astra");
    expect(writingModel({ usage: run, step_usage: [] })).toBe(
      "claude-opus-5-6 and gpt-6.3-astra",
    );
  });

  it("is empty when the run recorded none", () => {
    const unrecorded = "Codex CLI's choice (not recorded)";
    expect(
      writingModel({
        usage: [usage("claude-opus-5-6")],
        step_usage: [row("declaude_rewrite/item_001", unrecorded)],
      }),
    ).toBe("");
    expect(writingModel({ usage: [], step_usage: [] })).toBe("");
  });
});
