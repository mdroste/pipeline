import {
  render,
  screen,
  fireEvent,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, afterEach, it, vi, expect } from "vitest";
import PassageReview, { ReviewSheet } from "./PassageReview";
import {
  findOnPages,
  reviewClient,
  sourceAnchor,
  type Comment,
} from "../../lib/passageReview";
import * as stages from "../../lib/stageOutputEdits";
const doc = { workspaceId: "ws", key: "source:main", title: "main.tex" };
const text = "Start\r\nIt may be 2%.\r\nEnd";
const anchor = sourceAnchor(text, 7, 20);
beforeEach(() => vi.spyOn(reviewClient, "list").mockResolvedValue([]));
afterEach(() => vi.restoreAllMocks());
it("opens the selection, drafts wording from guidance, and applies only after review", async () => {
  const apply = vi.fn();
  const suggest = vi
    .spyOn(reviewClient, "suggest")
    .mockResolvedValue("It is 3%.");
  render(
    <PassageReview
      document={doc}
      selection={anchor}
      text={text}
      onApply={apply}
      onReveal={() => {}}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Comments" }));
  fireEvent.change(screen.getByLabelText("Note or revision guidance"), {
    target: { value: "Use fewer words." },
  });
  fireEvent.click(screen.getByRole("button", { name: "Suggest a revision" }));
  fireEvent.click(screen.getByText("Suggest wording"));
  await waitFor(() =>
    expect(screen.getByLabelText("Proposed replacement")).toHaveValue(
      "It is 3%.",
    ),
  );
  expect(suggest).toHaveBeenCalledWith(anchor.quote, "Use fewer words.");
  expect(screen.getByText("Apply to editor")).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox"));
  fireEvent.click(screen.getByText("Apply to editor"));
  expect(apply).toHaveBeenCalledWith(
    text.slice(0, anchor.start) + "It is 3%." + text.slice(anchor.end),
  );
});
it("lists comments made on an earlier PDF by themselves, without their old place", async () => {
  const comment = (id: string, earlier?: boolean): Comment => ({
    id,
    body: `Comment ${id}`,
    anchor: { page: 3, quote: "It may be 2%.", region: [0.1, 0.1, 0.2, 0.2] },
    earlier,
  });
  vi.spyOn(reviewClient, "list").mockResolvedValue([
    comment("now"),
    comment("before", true),
  ]);
  const reveal = vi.fn();
  render(
    <ReviewSheet
      document={{ ...doc, key: "pdf-bytes:b" }}
      selection={null}
      onReveal={reveal}
      onClose={() => {}}
    />,
  );
  await screen.findByText("All comments (1)");
  const earlier = screen.getByRole("region", {
    name: "Comments from earlier versions",
  });
  expect(within(earlier).getByText("Comment before")).toBeVisible();
  fireEvent.click(
    within(earlier).getByRole("button", { name: "Show in document" }),
  );
  expect(reveal).toHaveBeenCalledWith({
    page: 3,
    quote: "It may be 2%.",
    region: null,
  });
});
it("finds the page a passage moved to", async () => {
  const pages = ["Start", "A new page", "It may\nbe 2%. End"];
  const read = async (page: number) => pages[page - 1];
  const at = (quote: string, page: number) =>
    findOnPages({ page, quote, region: null }, pages.length, read);
  expect((await at("It may be 2%.", 2)).page).toBe(3);
  expect((await at("Gone.", 2)).page).toBe(2);
  expect((await at("Gone.", 9)).page).toBe(3);
});
it("rejects a changed editor buffer after a proposal is opened", async () => {
  const apply = vi.fn(),
    props = {
      document: doc,
      selection: anchor,
      text,
      onApply: apply,
      onReveal: () => {},
      onClose: () => {},
    };
  const view = render(<ReviewSheet {...props} />);
  fireEvent.click(screen.getByRole("button", { name: "Suggest a revision" }));
  fireEvent.change(screen.getByLabelText("Proposed replacement"), {
    target: { value: "Possibly 2%." },
  });
  view.rerender(<ReviewSheet {...props} text={"Other edit\n" + text} />);
  fireEvent.click(screen.getByRole("checkbox"));
  fireEvent.click(screen.getByText("Apply to editor"));
  expect(await screen.findByRole("alert")).toHaveTextContent("source changed");
  expect(apply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Find source again"));
  expect(screen.getByLabelText("Proposed replacement")).toHaveValue(
    "Possibly 2%.",
  );
  expect(apply).not.toHaveBeenCalled();
});
it("saves a PDF region, returns to it, and stages a revision against the selected source", async () => {
  const page = {
    page: 4,
    region: [0.1, 0.2, 0.3, 0.1] as [number, number, number, number],
    quote: "It may be 2%.",
  };
  const rows: Comment[] = [];
  vi.mocked(reviewClient.list).mockImplementation(async () => [...rows]);
  vi.spyOn(reviewClient, "add").mockImplementation(async (_d, a, body) => {
    rows.push({ id: "c", anchor: a, body });
  });
  const source = {
    path: "paper.qmd",
    checkpointId: null,
    hash: "h",
    content: text,
  };
  const stage = vi.spyOn(stages, "stageOutputEdits").mockResolvedValue("edit1");
  const reveal = vi.fn(),
    onEdits = vi.fn();
  render(
    <ReviewSheet
      document={{ ...doc, key: "pdf:1" }}
      selection={page}
      onReveal={reveal}
      onClose={() => {}}
      onEdits={onEdits}
      findSource={async () => [{ method: "Text match", source, anchor }]}
    />,
  );
  fireEvent.change(screen.getByLabelText("Note or revision guidance"), {
    target: { value: "Shorten." },
  });
  fireEvent.click(screen.getByRole("button", { name: "Add note" }));
  await screen.findByText("All comments (1)");
  fireEvent.click(screen.getByText("Show in document"));
  expect(reveal).toHaveBeenCalledWith(page);
  fireEvent.click(screen.getByText("Use as guidance"));
  fireEvent.click(screen.getByText("Find source"));
  await screen.findByText("Text match");
  fireEvent.click(screen.getByRole("button", { name: "Suggest a revision" }));
  expect(screen.getByLabelText("Guidance")).toHaveValue("Shorten.");
  fireEvent.change(screen.getByLabelText("Proposed replacement"), {
    target: { value: "It may equal 2%." },
  });
  fireEvent.click(screen.getByText("Stage in Edits"));
  await screen.findByText("Assistant edits");
  expect(stage.mock.calls[0][2][0].source).toEqual(source);
  fireEvent.click(screen.getByText("Assistant edits"));
  expect(onEdits).toHaveBeenCalledWith("edit1");
});

it("keeps proposed wording with an imported PDF when there is no source", async () => {
  const add = vi.spyOn(reviewClient, "add").mockResolvedValue();
  const page = { page: 2, region: null, quote: "The result varies." };
  render(
    <ReviewSheet
      document={doc}
      selection={page}
      onReveal={() => {}}
      onClose={() => {}}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Suggest a revision" }));
  fireEvent.change(screen.getByLabelText("Proposed replacement"), {
    target: { value: "Results vary." },
  });
  fireEvent.click(screen.getByText("Save suggestion"));
  await screen.findByText(
    "Suggestion saved with this PDF passage. Source unchanged.",
  );
  expect(add).toHaveBeenCalledWith(
    doc,
    page,
    "Suggested revision",
    "Results vary.",
  );
});
it("applies a mapped PDF passage to its open unsaved draft", async () => {
  const apply = vi.fn(),
    dirty = "New opening. " + text;
  const page = { page: 2, region: null, quote: anchor.quote };
  render(
    <ReviewSheet
      document={doc}
      selection={page}
      onReveal={() => {}}
      onClose={() => {}}
      buffer={{ checkpoint: null, path: "main.tex", text: dirty, apply }}
      findSource={async () => [
        {
          method: "SyncTeX",
          anchor,
          source: {
            path: "main.tex",
            checkpointId: null,
            content: text,
            hash: "h",
          },
        },
      ]}
    />,
  );
  fireEvent.click(screen.getByText("Find source"));
  await screen.findByText("SyncTeX");
  fireEvent.click(screen.getByRole("button", { name: "Suggest a revision" }));
  fireEvent.change(screen.getByLabelText("Proposed replacement"), {
    target: { value: "It may equal 2%." },
  });
  fireEvent.click(screen.getByText("Apply to editor"));
  expect(apply).toHaveBeenCalledWith(
    dirty.replace(anchor.quote, "It may equal 2%."),
  );
});
