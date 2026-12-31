import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { unsavedText } from "../../lib/unsavedText";
import Responses from "./Responses";
import type { ProjectHome } from "../../lib/projectClient";

const mocks = vi.hoisted(() => ({
  records: vi.fn(),
  mutate: vi.fn(),
  confirm: vi.fn(),
  exportResponses: vi.fn(),
  report: vi.fn(),
  focusReview: vi.fn(),
  project: vi.fn(),
}));
vi.mock("../../lib/projectClient", () => ({
  projectClient: { mutate: mocks.project },
}));
vi.mock("../../lib/studioClient", async (original) => ({
  ...(await original<typeof import("../../lib/studioClient")>()),
  studioClient: {
    records: mocks.records,
    mutate: mocks.mutate,
    exportResponses: mocks.exportResponses,
    report: mocks.report,
    focusReview: mocks.focusReview,
  },
}));
vi.mock("../DialogService", async (original) => ({
  ...(await original<typeof import("../DialogService")>()),
  confirmDialog: mocks.confirm,
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

const data = {
  papers: [],
  tasks: [],
  changes: [],
  applications: [],
  executions: [],
  anchors: [
    {
      id: "a1",
      body: { selection: { quote: "Changed passage" }, body: "" },
    },
  ],
} as unknown as ProjectHome;
const response = (id: string, number: string, draft: string) => ({
  id,
  revision: 1,
  body: {
    decision: {
      number,
      category: "observed_error",
      severity: "high",
      disposition: "open",
      intendedResponse: "",
      draft,
      rationale: "",
      reportsAnalysisAdded: false,
      taskId: null,
      manuscriptRevisionId: null,
      applicationId: null,
      executionId: null,
      evidenceAnchorIds: [],
      disputedPremise: "",
      counterargument: "",
      resolvingCheck: "",
    },
    source: { comment: { text: `Comment ${number}` } },
    flags: [],
  },
});
const view = (onReviewHandoff?: () => void, active?: boolean) => (
  <Responses
    workspaceId="ws"
    data={data}
    onRefresh={async () => {}}
    onDocument={() => {}}
    onReviewHandoff={onReviewHandoff}
    active={active}
  />
);

beforeEach(() => {
  vi.clearAllMocks();
  mocks.records.mockResolvedValue([
    response("r1", "1", "First draft"),
    response("r2", "2", "Second draft"),
  ]);
});
afterEach(cleanup);

it("opens the requested response after loading and preserves the existing draft guard", async () => {
  const onResponseOpen = vi.fn();
  const view = (id: string) => (
    <Responses
      workspaceId="ws"
      data={data}
      onRefresh={async () => {}}
      onDocument={vi.fn()}
      responseTargetId={id}
      onResponseOpen={onResponseOpen}
      active
    />
  );
  const mounted = render(view("r2"));
  expect(await screen.findByLabelText("Draft response")).toHaveValue(
    "Second draft",
  );
  expect(onResponseOpen).toHaveBeenCalledWith("r2", "Response 2");
  fireEvent.change(screen.getByLabelText("Draft response"), {
    target: { value: "Keep my unsaved wording" },
  });
  mocks.confirm.mockResolvedValueOnce(false);
  mounted.rerender(view("r1"));
  await waitFor(() => expect(mocks.confirm).toHaveBeenCalledOnce());
  expect(screen.getByLabelText("Draft response")).toHaveValue(
    "Keep my unsaved wording",
  );
});

it("consumes a deep link once across tab changes but honors a new request for the same response", async () => {
  const onResponseOpen = vi.fn();
  const target = (active: boolean, request = 1) => (
    <Responses
      workspaceId="ws"
      data={data}
      onRefresh={async () => {}}
      onDocument={vi.fn()}
      active={active}
      responseTargetId="r1"
      responseTargetRequest={request}
      onResponseOpen={onResponseOpen}
    />
  );
  const mounted = render(target(true));
  expect(await screen.findByLabelText("Draft response")).toHaveValue(
    "First draft",
  );
  fireEvent.click(screen.getByRole("button", { name: /^2\./ }));
  fireEvent.change(screen.getByLabelText("Draft response"), {
    target: { value: "Keep response two" },
  });
  mounted.rerender(target(false));
  mounted.rerender(target(true));
  await act(async () => {});
  expect(mocks.confirm).not.toHaveBeenCalled();
  expect(screen.getByLabelText("Draft response")).toHaveValue(
    "Keep response two",
  );
  mocks.confirm.mockResolvedValueOnce(false);
  mounted.rerender(target(true, 2));
  await waitFor(() => expect(mocks.confirm).toHaveBeenCalledOnce());
  mounted.rerender(target(false, 2));
  mounted.rerender(target(true, 2));
  await act(async () => {});
  expect(mocks.confirm).toHaveBeenCalledOnce();
  expect(screen.getByLabelText("Draft response")).toHaveValue(
    "Keep response two",
  );
  mocks.confirm.mockResolvedValueOnce(true);
  mounted.rerender(target(true, 3));
  await waitFor(() =>
    expect(screen.getByLabelText("Draft response")).toHaveValue("First draft"),
  );
});

it("keeps an unsaved reply when the prompt for another comment is cancelled", async () => {
  render(view());
  fireEvent.click(await screen.findByRole("button", { name: /^1\./ }));
  const draft = screen.getByLabelText("Draft response");
  fireEvent.change(draft, { target: { value: "A long reply" } });

  mocks.confirm.mockResolvedValueOnce(false);
  fireEvent.click(screen.getByRole("button", { name: /^2\./ }));
  await waitFor(() => expect(mocks.confirm).toHaveBeenCalledOnce());
  await act(async () => {});
  expect(draft).toHaveValue("A long reply");

  mocks.confirm.mockResolvedValueOnce(true);
  fireEvent.click(screen.getByRole("button", { name: /^2\./ }));
  await waitFor(() =>
    expect(screen.getByLabelText("Draft response")).toHaveValue("Second draft"),
  );
});

it("moves between comments without asking when nothing has changed or it was saved", async () => {
  mocks.mutate.mockResolvedValue({
    ...response("r2", "2", "Saved reply"),
    revision: 2,
  });
  render(view());
  fireEvent.click(await screen.findByRole("button", { name: /^1\./ }));
  fireEvent.click(screen.getByRole("button", { name: /^2\./ }));
  const draft = screen.getByLabelText("Draft response");
  expect(draft).toHaveValue("Second draft");

  fireEvent.change(draft, { target: { value: "Saved reply" } });
  fireEvent.click(screen.getByText("Save response"));
  await waitFor(() => expect(mocks.mutate).toHaveBeenCalled());
  await waitFor(() => expect(screen.getByText("Saved")).toBeVisible());
  fireEvent.click(screen.getByRole("button", { name: /^1\./ }));
  await waitFor(() =>
    expect(screen.getByLabelText("Draft response")).toHaveValue("First draft"),
  );
  expect(mocks.confirm).not.toHaveBeenCalled();
});

it("reports a reply as unsaved until it is saved or typed back", async () => {
  mocks.mutate.mockResolvedValue({
    ...response("r1", "1", "We thank the referee"),
    revision: 2,
  });
  const page = render(view());
  const draft = await screen.findByLabelText("Draft response");
  const type = (value: string) =>
    fireEvent.change(draft, { target: { value } });
  expect(unsavedText()).toEqual([]);

  type("We thank the referee");
  expect(unsavedText()).toEqual(["referee response"]);
  type("First draft");
  expect(unsavedText()).toEqual([]);

  type("We thank the referee");
  fireEvent.click(screen.getByRole("button", { name: "Save response" }));
  await screen.findByText("Saved");
  expect(unsavedText()).toEqual([]);

  type("Discarded with the page");
  page.unmount();
  expect(unsavedText()).toEqual([]);
});

it("links the task it already made when the first link was refused", async () => {
  const task = { id: "t1" };
  const linked = response("r1", "1", "First draft");
  linked.revision = 2;
  Object.assign(linked.body.decision, { taskId: "t1" });
  mocks.project.mockResolvedValue(task);
  mocks.mutate
    .mockRejectedValueOnce(new Error("This response changed elsewhere."))
    .mockResolvedValueOnce(linked);
  render(view());
  const make = await screen.findByRole("button", {
    name: "Create action item",
    hidden: true,
  });
  fireEvent.click(make);
  await screen.findByText("This response changed elsewhere.");
  fireEvent.click(make);
  await screen.findByRole("button", {
    name: "Open action item",
    hidden: true,
  });
  expect(mocks.project).toHaveBeenCalledOnce();
  expect(mocks.mutate).toHaveBeenCalledTimes(2);
  expect(mocks.mutate).toHaveBeenLastCalledWith(
    "ws",
    expect.objectContaining({
      action: "saveResponse",
      response: expect.objectContaining({ taskId: "t1" }),
    }),
  );
});

it("offers Focused re-review without the findings import being ticked", async () => {
  render(view(vi.fn()));
  await screen.findByRole("button", { name: /^1\./ });
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Focused re-review" }));
  expect(
    screen.getByRole("button", { name: "Preview review of selected passages" }),
  ).toBeInTheDocument();
});

it("leaves Focused re-review out where no review can be started", async () => {
  render(view());
  await screen.findByRole("button", { name: /^1\./ });
  expect(screen.queryByText("Focused re-review")).toBeNull();
});

describe("the response letter", () => {
  const letter = {
    text: "Dear editor",
    warnings: [],
    assessment: "Ready",
    format: "markdown",
    draft: false,
  };
  const preview = async () => {
    render(view());
    fireEvent.click(
      await screen.findByLabelText("Include response 1 in letter"),
    );
    fireEvent.click(screen.getByRole("button", { name: "Preview letter (1)" }));
    await screen.findByText("Dear editor");
  };
  beforeEach(() => mocks.exportResponses.mockResolvedValue(letter));

  it("edits one response while previewing only another saved reply", async () => {
    render(view());
    expect(
      await screen.findByRole("button", { name: "Preview letter (0)" }),
    ).toBeDisabled();
    fireEvent.click(screen.getByLabelText("Include response 1 in letter"));
    fireEvent.click(screen.getByRole("button", { name: /^2\./ }));
    const field = screen.getByLabelText("Draft response");
    fireEvent.change(field, { target: { value: "Reply two, in progress" } });
    fireEvent.click(screen.getByRole("button", { name: "Preview letter (1)" }));
    await screen.findByText("Dear editor");
    expect(mocks.exportResponses).toHaveBeenCalledWith(
      "ws",
      ["r1"],
      "markdown",
    );
    expect(mocks.mutate).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(field).toHaveValue("Reply two, in progress");
    expect(
      screen.getByLabelText("Include response 2 in letter"),
    ).not.toBeChecked();
    expect(mocks.confirm).not.toHaveBeenCalled();
  });

  it("identifies unsaved changes and preserves draft-only warnings", async () => {
    mocks.exportResponses.mockResolvedValue({
      ...letter,
      warnings: ["Missing evidence"],
      draft: true,
    });
    render(view());
    fireEvent.click(await screen.findByRole("button", { name: /^1\./ }));
    fireEvent.change(screen.getByLabelText("Draft response"), {
      target: { value: "Unsaved" },
    });
    fireEvent.click(screen.getByLabelText("Include response 1 in letter"));
    fireEvent.click(screen.getByRole("button", { name: "Preview letter (1)" }));
    await screen.findByText("Missing evidence");
    expect(screen.getByText(/uses the saved reply/)).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Export flagged draft" }),
    ).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Export letter" })).toBeNull();
  });

  it("is withdrawn once a selected reply is saved", async () => {
    await preview();
    mocks.mutate.mockResolvedValue({
      ...response("r1", "1", "Changed reply"),
      revision: 2,
    });
    fireEvent.click(screen.getByRole("button", { name: /^1\./ }));
    fireEvent.change(screen.getByLabelText("Draft response"), {
      target: { value: "Changed reply" },
    });
    fireEvent.click(screen.getByText("Save response"));
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: /^Export/ })).toBeNull(),
    );
  });

  it("is withdrawn when the selection changes", async () => {
    await preview();
    fireEvent.click(screen.getByLabelText("Include response 2 in letter"));
    expect(screen.queryByRole("button", { name: /^Export/ })).toBeNull();
  });

  it("is withdrawn when the format changes", async () => {
    await preview();
    fireEvent.click(screen.getByRole("combobox", { name: "Letter format" }));
    fireEvent.click(screen.getByRole("option", { name: "LaTeX" }));
    expect(screen.queryByRole("button", { name: /^Export/ })).toBeNull();
  });

  it("stays through a reload that changes nothing", async () => {
    const page = render(view(undefined, true));
    fireEvent.click(
      await screen.findByLabelText("Include response 1 in letter"),
    );
    fireEvent.click(screen.getByRole("button", { name: "Preview letter (1)" }));
    await screen.findByText("Dear editor");
    mocks.records.mockClear();
    page.rerender(view(undefined, false));
    page.rerender(view(undefined, true));
    await waitFor(() => expect(mocks.records).toHaveBeenCalled());
    await act(async () => {});
    expect(screen.getByRole("button", { name: /^Export/ })).toBeInTheDocument();
  });

  it("does not show a preview that finishes after the selection moved on", async () => {
    let finish!: (value: typeof letter) => void;
    mocks.exportResponses.mockReturnValue(
      new Promise((resolve) => (finish = resolve)),
    );
    render(view());
    fireEvent.click(
      await screen.findByLabelText("Include response 1 in letter"),
    );
    fireEvent.click(screen.getByRole("button", { name: "Preview letter (1)" }));
    fireEvent.click(screen.getByLabelText("Include response 2 in letter"));
    await act(async () => finish(letter));
    expect(screen.queryByText("Dear editor")).toBeNull();
  });
});

it("brings a comment’s form into view", async () => {
  const scroll = vi.fn();
  Element.prototype.scrollIntoView = scroll;
  render(view());
  fireEvent.click(await screen.findByRole("button", { name: /^1\./ }));
  const form = screen.getByLabelText("Comment number").closest("[tabindex]");
  await waitFor(() => expect(form).toHaveFocus());
  expect(scroll.mock.contexts).toContain(form);
  delete (Element.prototype as Partial<Element>).scrollIntoView;
});

it("says when a report has more paragraphs than one import holds", async () => {
  mocks.report.mockResolvedValue({
    comments: [{ number: "1", start: 0, end: 5, text: "First" }],
    paragraphs: 3,
  });
  render(
    <Responses
      workspaceId="ws"
      data={
        {
          ...data,
          papers: [{ paper: { title: "Report" }, revision: { id: "rev" } }],
        } as unknown as ProjectHome
      }
      onRefresh={async () => {}}
      onDocument={() => {}}
    />,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Import…" }));
  fireEvent.click(await screen.findByRole("combobox", { name: "Report" }));
  fireEvent.click(screen.getByRole("option", { name: "Report" }));
  fireEvent.click(screen.getByRole("button", { name: "Split into comments" }));
  expect(
    await screen.findByText(/This report has 3 paragraphs/),
  ).toBeInTheDocument();
});

it("preserves later typing while a save completes", async () => {
  let resolve!: (value: ReturnType<typeof response>) => void;
  mocks.mutate.mockReturnValueOnce(
    new Promise((done) => {
      resolve = done;
    }),
  );
  render(view());
  fireEvent.click(await screen.findByRole("button", { name: /^1\./ }));
  const draft = screen.getByLabelText("Draft response");
  fireEvent.change(draft, { target: { value: "Sent to save" } });
  fireEvent.click(screen.getByRole("button", { name: "Save response" }));
  fireEvent.change(draft, { target: { value: "Still typing" } });
  await act(async () =>
    resolve({ ...response("r1", "1", "Sent to save"), revision: 2 }),
  );
  expect(draft).toHaveValue("Still typing");
  expect(screen.getByText("Unsaved changes")).toBeVisible();
  mocks.mutate.mockResolvedValueOnce({
    ...response("r1", "1", "Still typing"),
    revision: 3,
  });
  fireEvent.click(screen.getByRole("button", { name: "Save response" }));
  await screen.findByText("Saved");
  expect(mocks.mutate).toHaveBeenLastCalledWith(
    "ws",
    expect.objectContaining({ id: "r1", expectedRevision: 2 }),
  );
});

it("keeps review handoffs independent of the letter and waits for a preview request", async () => {
  const handoff = vi.fn();
  const preview = { id: "review", paperId: "handed-off" };
  mocks.focusReview.mockResolvedValueOnce(preview);
  render(view(handoff));
  fireEvent.click(await screen.findByLabelText("Include response 1 in letter"));
  fireEvent.click(screen.getByRole("button", { name: "Focused re-review" }));
  fireEvent.click(screen.getByLabelText("Changed"));
  fireEvent.click(screen.getByText("Include comments in this review"));
  fireEvent.click(screen.getByLabelText("2"));
  expect(mocks.focusReview).not.toHaveBeenCalled();
  fireEvent.click(
    screen.getByRole("button", { name: "Preview review of selected passages" }),
  );
  await waitFor(() => expect(handoff).toHaveBeenCalledWith(preview));
  expect(mocks.focusReview).toHaveBeenCalledWith("ws", ["a1"], [], ["r2"]);
  expect(screen.getByLabelText("Include response 1 in letter")).toBeChecked();
  expect(
    screen.getByLabelText("Include response 2 in letter"),
  ).not.toBeChecked();
  expect(mocks.exportResponses).not.toHaveBeenCalled();
});

it("keeps corrected numbering when the sheet closes and invalidates a preview on a source change", async () => {
  mocks.report.mockResolvedValueOnce({
    comments: [
      { number: "1", start: 0, end: 5, text: "First" },
      { number: "2", start: 6, end: 12, text: "Second" },
    ],
    paragraphs: 2,
  });
  render(
    <Responses
      workspaceId="ws"
      data={
        {
          ...data,
          papers: ["A", "B"].map((id) => ({
            paper: { title: id },
            revision: { id },
          })),
        } as unknown as ProjectHome
      }
      onRefresh={async () => {}}
      onDocument={vi.fn()}
    />,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Import…" }));
  fireEvent.click(screen.getByRole("combobox", { name: "Report" }));
  fireEvent.click(screen.getByRole("option", { name: "A" }));
  fireEvent.click(screen.getByText("Split into comments"));
  const second = await screen.findByDisplayValue("2");
  fireEvent.change(second, { target: { value: "1" } });
  expect(screen.getByText("Import selected comments (2)")).toBeDisabled();
  fireEvent.change(second, { target: { value: "2a" } });
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.click(screen.getByRole("button", { name: "Import…" }));
  expect(screen.getByDisplayValue("2a")).toBeVisible();
  fireEvent.click(screen.getByRole("combobox", { name: "Report" }));
  fireEvent.click(screen.getByRole("option", { name: "B" }));
  expect(screen.queryByText(/Import selected comments/)).toBeNull();
  expect(mocks.mutate).not.toHaveBeenCalled();
});
