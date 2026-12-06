import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import SafeMarkdownLink, { doiOf } from "./SafeMarkdownLink";
import TranscriptMessage from "./WorkspaceTranscriptMessage";
import HighlightedCode, { fencedCode } from "./file-workspace/HighlightedCode";
import { tableAsMarkdown, tableAsTsv } from "./RichTextMenu";

const openExternal = vi.hoisted(() => vi.fn());
const notify = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openExternal }));
vi.mock("./DialogService", () => ({ notify }));
vi.mock("./RememberDecision", () => ({ default: () => null }));

const writeText = vi.fn(async (_text: string) => undefined);
beforeEach(() => {
  vi.clearAllMocks();
  openExternal.mockResolvedValue(undefined);
  Object.assign(navigator, { clipboard: { writeText } });
});
const items = () =>
  within(screen.getByRole("menu"))
    .getAllByRole("menuitem")
    .map((item) => item.querySelector("span > span")?.textContent);

it("gives an external link a menu to open or copy it", async () => {
  render(
    <SafeMarkdownLink href="https://doi.org/10.1257/aer.20181234">
      The paper
    </SafeMarkdownLink>,
  );
  const link = screen.getByRole("link", { name: "The paper" });
  expect(fireEvent.contextMenu(link)).toBe(false);
  expect(items()).toEqual([
    "Open in browser",
    "Copy link address",
    "Copy DOI",
    "Copy link text",
  ]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Copy DOI" }));
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("10.1257/aer.20181234"),
  );
  expect(notify).toHaveBeenCalledWith("Copied DOI.", "success");
  fireEvent.contextMenu(link);
  fireEvent.click(screen.getByRole("menuitem", { name: "Open in browser" }));
  expect(openExternal).toHaveBeenCalledWith(
    "https://doi.org/10.1257/aer.20181234",
  );
});

it("copies the address of an email link, not the mailto scheme", async () => {
  render(
    <SafeMarkdownLink href="mailto:editor@example.com?subject=R%26R">
      the editor
    </SafeMarkdownLink>,
  );
  fireEvent.contextMenu(screen.getByRole("link", { name: "the editor" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Copy email address" }));
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("editor@example.com"),
  );
});

it("lets an unresolved link's target be copied", async () => {
  render(<SafeMarkdownLink href="../missing/data.csv">data</SafeMarkdownLink>);
  fireEvent.contextMenu(screen.getByText("data"));
  fireEvent.click(screen.getByRole("menuitem", { name: "Copy link target" }));
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("../missing/data.csv"),
  );
});

it("reads a DOI only from doi.org links", () => {
  expect(doiOf("https://dx.doi.org/10.1000%2Fabc")).toBe("10.1000/abc");
  expect(doiOf("https://example.com/10.1000/abc")).toBeNull();
  expect(doiOf("https://doi.org/")).toBeNull();
});

it("copies a code block, or the block as fenced Markdown", async () => {
  render(<HighlightedCode text={"x <- 1"} language="r" copy />);
  fireEvent.contextMenu(document.querySelector("pre")!);
  fireEvent.click(screen.getByRole("menuitem", { name: "Copy as Markdown" }));
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("```r\nx <- 1\n```"),
  );
  expect(fencedCode("a\n```\nb", "plaintext")).toBe("````\na\n```\nb\n````");
});

it("copies a message's table for a spreadsheet and its math as LaTeX", async () => {
  render(
    <TranscriptMessage
      id="m1"
      role="ChatGPT"
      selected={false}
      text={
        "| Model | Effect |\n| --- | --- |\n| OLS | 0.12 |\n| IV | 0.31 |\n\nWe estimate $\\beta_1$ here."
      }
    />,
  );
  fireEvent.contextMenu(screen.getByText("0.31"));
  expect(items()).toEqual(["Copy table", "Copy as Markdown"]);
  fireEvent.click(screen.getByRole("menuitem", { name: /^Copy table/ }));
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith(
      "Model\tEffect\nOLS\t0.12\nIV\t0.31",
    ),
  );
  const math = document.querySelector(".katex .katex-html")!;
  fireEvent.contextMenu(math);
  fireEvent.click(screen.getByRole("menuitem", { name: "Copy LaTeX" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("\\beta_1"));
});

it("writes tables as tab-separated text and as escaped Markdown", () => {
  const rows = [
    ["a", "b|c"],
    ["1", "2"],
  ];
  expect(tableAsTsv(rows)).toBe("a\tb|c\n1\t2");
  expect(tableAsMarkdown(rows)).toBe("| a | b\\|c |\n| --- | --- |\n| 1 | 2 |");
});
