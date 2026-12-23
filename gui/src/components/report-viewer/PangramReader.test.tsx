import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import type { PangramReport } from "../../lib/pangramReport";
import { percent } from "../../lib/pangramReport";
import PangramReader from "./PangramReader";

const report: PangramReport = {
  version: "4.1",
  checked_at: "2026-12-22T20:00:00Z",
  words: 420,
  cost_usd: 0.25,
  generated: 0.38,
  assisted: 0.21,
  human: 0.41,
  placement: "document",
  segments: [
    { label: "human", words: 12 },
    { label: "generated", confidence: "high", words: 9, page: 2 },
    { label: "assisted", confidence: "low", words: 7, page: 6 },
  ],
  sections: [
    { name: "1 Introduction", words: 200, generated: 0.56, assisted: 0.002 },
    { name: "2 Data", words: 220, generated: 0, assisted: 0.3 },
  ],
  paragraphs: [
    {
      chapter: "1 Introduction",
      section: "1 Introduction",
      page: 1,
      pieces: [
        { text: "The first line opened in 2009. ", segment: 0 },
        { text: "The findings underscore its role.", segment: 1 },
      ],
    },
    {
      chapter: "1 Introduction",
      section: "1 Introduction",
      page: 2,
      // The same passage runs on into this paragraph.
      pieces: [{ text: "It is pivotal.", segment: 1 }],
    },
    {
      chapter: "2 Data",
      section: "2.1 Sample",
      page: 6,
      footnote: true,
      pieces: [{ text: "We use a household survey.", segment: 2 }],
    },
  ],
  unchecked: ["Appendices", "References"],
};

const passage = (text: string) => screen.getByText(text).closest("mark");

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn();
});

it("marks Pangram's passages in the paper and leaves human text alone", () => {
  render(<PangramReader report={report} />);
  expect(passage("The findings underscore its role.")).toHaveClass(
    "is-generated",
  );
  expect(passage("It is pivotal.")).toHaveClass("is-generated");
  expect(passage("We use a household survey.")).toHaveClass("is-assisted");
  expect(screen.getByText(/The first line opened/).closest("mark")).toBeNull();
  expect(
    screen.getByRole("heading", { name: /2\.1 Sample/ }),
  ).toBeInTheDocument();
});

it("lists each section's two shares, and what wasn't checked", () => {
  render(<PangramReader report={report} />);
  const contents = within(
    screen.getByRole("navigation", { name: "Table of contents" }),
  );
  const row = contents.getByRole("row", { name: /1 Introduction/ });
  expect(
    within(row)
      .getAllByRole("cell")
      .map((c) => c.textContent),
  ).toEqual(["56%", "<1%"]);
  expect(
    contents.getByRole("columnheader", { name: "AI-assisted" }),
  ).toBeInTheDocument();
  expect(contents.getByRole("row", { name: /References/ })).toHaveTextContent(
    "Not checked",
  );
});

it("steps through the labeled passages and says what each one is", async () => {
  const user = userEvent.setup();
  const onOpen = vi.fn();
  render(<PangramReader report={report} onOpen={onOpen} />);
  // A passage over two paragraphs counts once.
  expect(screen.getByText("2 passages")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Next passage" }));
  expect(screen.getByRole("status")).toHaveTextContent(
    "1 of 2, AI-generated, High confidence · 9 words, page 2",
  );
  expect(passage("It is pivotal.")).toHaveAttribute("data-current");
  await user.click(screen.getByRole("button", { name: "Next passage" }));
  const details = screen.getByRole("dialog", { name: "Passage details" });
  expect(details).toHaveTextContent("AI-assistedLow confidence · 7 words");
  await user.click(
    within(details).getByRole("button", { name: "Show on p. 6" }),
  );
  expect(onOpen).toHaveBeenCalledWith({
    page: 6,
    quote: "We use a household survey.",
  });
  // Past the last it starts over.
  await user.click(screen.getByRole("button", { name: "Next passage" }));
  expect(screen.getByRole("status")).toHaveTextContent("1 of 2");
  await user.click(screen.getByRole("button", { name: "Previous passage" }));
  expect(screen.getByRole("status")).toHaveTextContent("2 of 2");
});

it("switches one kind of mark off, in the text and in the steps", async () => {
  const user = userEvent.setup();
  render(<PangramReader report={report} />);
  await user.click(screen.getByText("It is pivotal."));
  expect(screen.getByRole("dialog")).toHaveTextContent("AI-generated");
  const generated = screen.getByRole("button", { name: /AI-generated 38%/ });
  await user.click(generated);
  expect(generated).toHaveAttribute("aria-pressed", "false");
  expect(passage("It is pivotal.")).toBeNull();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByText("1 passage")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: /AI-assisted 21%/ }));
  expect(screen.getByRole("button", { name: "Next passage" })).toBeDisabled();
});

it("says in one line that everything was labeled human-written", () => {
  render(
    <PangramReader
      report={{
        ...report,
        generated: 0,
        assisted: 0,
        human: 1,
        segments: [{ label: "human", words: 420 }],
        paragraphs: [{ pieces: [{ text: "The line opened.", segment: 0 }] }],
      }}
    />,
  );
  expect(
    screen.getByText("Pangram labeled all 420 words human-written."),
  ).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /AI-generated/ })).toBeNull();
});

it("keeps the shares when the labels have no place in the text", () => {
  render(
    <PangramReader
      report={{ ...report, placement: "missing", sections: [], paragraphs: [] }}
    />,
  );
  expect(
    screen.getByText(/couldn’t place its labels in the text/),
  ).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: /AI-generated 38%/ }),
  ).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Next passage" })).toBeNull();
});

it("never rounds a share away", () => {
  expect([0, 0.001, 0.384, 0.997, 1].map(percent)).toEqual([
    "0%",
    "<1%",
    "38%",
    ">99%",
    "100%",
  ]);
});
