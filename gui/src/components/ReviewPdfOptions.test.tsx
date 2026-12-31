import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import type { RunModelOverrides } from "../lib/reviewModelTypes";
import PaperSelector from "./PaperSelector";
import ReviewPdfOptions from "./ReviewPdfOptions";
import { usePdfMethod } from "./review-setup/usePdfMethod";
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const props = {
  path: "/paper.pdf",
  value: null as RunModelOverrides | null,
  onChange: vi.fn(),
};
/** The file row and More options, as New review draws them. */
function Options({ path, value, onChange }: typeof props) {
  const pdf = usePdfMethod({ path, value, onChange, refreshKey: 0 });
  return (
    <>
      <PaperSelector
        selection={{
          paths: [path],
          interpretation: "document",
          selectionKind: "file",
        }}
        onPathChange={() => {}}
        disabled={false}
        pdfMethod={pdf.own}
      />
      <ReviewPdfOptions pdf={pdf} named disabled={false} />
    </>
  );
}
const more = () => screen.getByText("More options").closest("details")!;
const openOptions = (user: ReturnType<typeof userEvent.setup>) =>
  user.click(screen.getByText("More options"));
const overrides = {
  agents: [],
  model_overrides: {},
  effort_overrides: {},
};
beforeEach(() => {
  vi.clearAllMocks();
  invoke.mockResolvedValue({ method: "paddleocr-vl-full" });
});
it("shows the default PDF method by name with a Default tag", async () => {
  render(<Options {...props} />);
  const picker = screen.getByRole("combobox", { name: "Read this PDF with" });
  expect(more()).not.toHaveAttribute("open");
  await waitFor(() => expect(picker).toHaveTextContent("Full ParserDefault"));
  expect(picker).not.toHaveTextContent(
    /Review default|Workflow’s default|local/,
  );
  expect(screen.queryByText("Check a sample page")).not.toBeInTheDocument();
  expect(invoke.mock.calls).toEqual([
    ["review_pdf_options", { runParallelOverrides: null }],
  ]);
});
it("changes this review’s method without saving global settings", async () => {
  const user = userEvent.setup();
  render(<Options {...props} />);
  await openOptions(user);
  const picker = screen.getByRole("combobox");
  await waitFor(() => expect(picker).toHaveTextContent("Full Parser"));
  await user.click(picker);
  await user.click(screen.getByRole("option", { name: /Text layer/ }));
  expect(props.onChange).toHaveBeenCalledWith(
    expect.objectContaining({ extraction_method: "pdftotext" }),
  );
  expect(invoke).not.toHaveBeenCalledWith("save_settings", expect.anything());
});
it("keeps the Default tag on the workflow’s method after an override", async () => {
  const user = userEvent.setup();
  render(
    <Options {...props} value={{ ...overrides, extraction_method: "llm" }} />,
  );
  // A method that isn't the default starts open.
  expect(more()).toHaveAttribute("open");
  const picker = screen.getByRole("combobox");
  expect(picker).toHaveTextContent("Your model");
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("review_pdf_options", {
      runParallelOverrides: null,
    }),
  );
  await user.click(picker);
  expect(
    await screen.findByRole("option", { name: /Full Parser\s*Default/ }),
  ).toBeInTheDocument();
  await user.click(screen.getByRole("option", { name: /Full Parser/ }));
  expect(props.onChange).toHaveBeenCalledWith(null);
});
it("ignores options for an earlier document", async () => {
  let resolve!: (value: unknown) => void;
  invoke.mockImplementationOnce(
    () =>
      new Promise((done) => {
        resolve = done;
      }),
  );
  const { rerender } = render(<Options {...props} />);
  rerender(<Options {...props} path="/new.pdf" />);
  const picker = screen.getByRole("combobox");
  await waitFor(() => expect(picker).toHaveTextContent("Full Parser"));
  await act(async () => resolve({ method: "pdftotext" }));
  expect(picker).toHaveTextContent("Full ParserDefault");
});
it("explains a failed check and retries it", async () => {
  const user = userEvent.setup();
  invoke.mockRejectedValueOnce("The PDF is locked.");
  render(<Options {...props} />);
  const alert = await screen.findByRole("alert");
  // It shows without opening the options.
  expect(more()).not.toHaveAttribute("open");
  expect(alert).toBeVisible();
  expect(alert).toHaveTextContent("Couldn’t check the PDF method.");
  expect(alert).toHaveTextContent("The PDF is locked.");
  await user.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(invoke).toHaveBeenCalledTimes(2);
});
it("names a method on the file row only while it isn’t the default", async () => {
  const user = userEvent.setup();
  const own = { ...overrides, extraction_method: "pdftotext" };
  const { rerender } = render(<Options {...props} />);
  const row = () => screen.getByText("paper.pdf").closest(".ui-well");
  await waitFor(() =>
    expect(screen.getByRole("combobox")).toHaveTextContent("Full Parser"),
  );
  expect(row()).not.toHaveTextContent("Full Parser");
  await openOptions(user);
  rerender(<Options {...props} value={own} />);
  expect(row()).toHaveTextContent("Text layer");
  rerender(<Options {...props} />);
  expect(row()).not.toHaveTextContent("Text layer");
  // Going back to the default doesn't close the options.
  expect(more()).toHaveAttribute("open");
});
it("leaves Your model out for a workflow that reads PDFs here", async () => {
  const user = userEvent.setup();
  render(
    <ReviewPdfOptions
      pdf={{
        method: "pdftotext",
        own: null,
        loading: false,
        error: null,
        retry: vi.fn(),
        choose: vi.fn(),
      }}
      localOnly
      disabled={false}
    />,
  );
  await openOptions(user);
  await user.click(screen.getByRole("combobox"));
  expect(screen.getAllByRole("option")).toHaveLength(2);
  expect(screen.queryByRole("option", { name: /Your model/ })).toBeNull();
});
