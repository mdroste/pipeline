import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import LeftReviewsNotice from "./LeftReviewsNotice";
import type { LeftReview } from "../../lib/reviewTypes";

const mocks = vi.hoisted(() => ({
  leftReviews: vi.fn(),
  dismissLeftReviews: vi.fn(),
  manifest: vi.fn(),
  notify: vi.fn(),
  route: { page: "home" },
}));
vi.mock("../../lib/appClient", () => ({ appClient: mocks }));
vi.mock("../../lib/artifactClient", () => ({ artifactClient: mocks }));
vi.mock("../DialogService", () => ({ notify: mocks.notify }));
vi.mock("../../lib/router", () => ({
  router: {
    get route() {
      return mocks.route;
    },
  },
}));

const review = (key: string, extra: Partial<LeftReview> = {}): LeftReview => ({
  key,
  title: `${key}.pdf`,
  inputPath: `/papers/${key}.pdf`,
  inputInterpretation: "document",
  profileId: "auto-paper-review",
  profileName: "Paper Review",
  queuedAt: 1_700_000_000_000,
  runId: null,
  inputMissing: false,
  ...extra,
});
const onSetUp = vi.fn();
const onOpenRun = vi.fn();
const show = () =>
  render(<LeftReviewsNotice onSetUp={onSetUp} onOpenRun={onOpenRun} />);

beforeEach(() => {
  vi.clearAllMocks();
  mocks.route = { page: "home" };
  mocks.dismissLeftReviews.mockResolvedValue(undefined);
  mocks.manifest.mockResolvedValue({});
  onSetUp.mockResolvedValue(true);
  onOpenRun.mockImplementation(async () => {
    mocks.route = { page: "history" };
  });
});

it("shows nothing when no review was left waiting or the list can’t be read", async () => {
  mocks.leftReviews.mockResolvedValue([]);
  const { container, unmount } = show();
  await waitFor(() => expect(mocks.leftReviews).toHaveBeenCalled());
  expect(container).toBeEmptyDOMElement();
  unmount();
  vi.spyOn(console, "warn").mockImplementationOnce(() => undefined);
  mocks.leftReviews.mockRejectedValue(new Error("unreadable"));
  const second = show();
  await waitFor(() => expect(mocks.leftReviews).toHaveBeenCalledTimes(2));
  expect(second.container).toBeEmptyDOMElement();
});

it("lists each review and sets one up again, which takes it off the list", async () => {
  const user = userEvent.setup();
  mocks.leftReviews.mockResolvedValue([
    review("draft"),
    review("gone", { inputMissing: true }),
    review("again", { title: "Re-run · Trade paper", runId: "run-7" }),
  ]);
  show();
  expect(await screen.findByRole("status")).toHaveTextContent(
    "3 reviews were waiting when Pipeline closed and didn’t start.",
  );
  await user.click(screen.getByRole("button", { name: "Show reviews" }));
  const rows = within(screen.getByRole("dialog")).getAllByRole("listitem");
  expect(rows[0]).toHaveTextContent("draft.pdf");
  expect(rows[0]).toHaveTextContent("Paper Review");
  // A document that has moved can't be set up from here.
  expect(rows[1]).toHaveTextContent("Document not found");
  expect(within(rows[1]).queryByRole("button")).toBeNull();
  expect(onSetUp).not.toHaveBeenCalled();
  await user.click(
    within(rows[0]).getByRole("button", { name: "Set up again" }),
  );
  expect(onSetUp).toHaveBeenCalledExactlyOnceWith([
    expect.objectContaining({ key: "draft", profileId: "auto-paper-review" }),
  ]);
  expect(mocks.dismissLeftReviews).toHaveBeenCalledWith(["draft"]);
  expect(screen.queryByRole("dialog")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Show reviews" }));
  await user.click(
    screen.getByRole("button", { name: "Open in Review history" }),
  );
  expect(onOpenRun).toHaveBeenCalledWith("run-7");
  expect(mocks.dismissLeftReviews).toHaveBeenLastCalledWith(["again"]);
});

it("keeps a review on the list when the open page would not close", async () => {
  const user = userEvent.setup();
  onSetUp.mockResolvedValue(false);
  mocks.leftReviews.mockResolvedValue([review("draft")]);
  show();
  await user.click(await screen.findByRole("button", { name: "Show review" }));
  await user.click(screen.getByRole("button", { name: "Set up again" }));
  expect(mocks.dismissLeftReviews).not.toHaveBeenCalled();
  expect(screen.getByRole("status")).toHaveTextContent("1 review was waiting");
});

it("dismisses the notice for good", async () => {
  const user = userEvent.setup();
  mocks.leftReviews.mockResolvedValue([review("a"), review("b")]);
  show();
  await user.click(await screen.findByRole("button", { name: "Dismiss" }));
  expect(mocks.dismissLeftReviews).toHaveBeenCalledWith(["a", "b"]);
  expect(screen.queryByRole("status")).toBeNull();
});

it("keeps a re-run on the list when its original is in Trash", async () => {
  const user = userEvent.setup();
  mocks.manifest.mockRejectedValue(new Error("No such run"));
  mocks.leftReviews.mockResolvedValue([
    review("again", { title: "Re-run · Trade paper", runId: "run-7" }),
  ]);
  show();
  await user.click(await screen.findByRole("button", { name: "Show review" }));
  await user.click(
    screen.getByRole("button", { name: "Open in Review history" }),
  );
  expect(mocks.notify).toHaveBeenCalledWith(
    "Couldn’t open Re-run · Trade paper. The original review is in Trash or was deleted.",
    "error",
  );
  expect(onOpenRun).not.toHaveBeenCalled();
  expect(mocks.dismissLeftReviews).not.toHaveBeenCalled();
});

it("offers the documents of one workflow and project together", async () => {
  const user = userEvent.setup();
  mocks.leftReviews.mockResolvedValue([
    review("a"),
    review("b"),
    review("slides", { profileId: "slide-review", profileName: "Slides" }),
    review("linked", { reviewHandoffId: "handoff-1" }),
    review("gone", { inputMissing: true }),
    review("folder", { inputInterpretation: "source_tree" }),
  ]);
  show();
  await user.click(await screen.findByRole("button", { name: "Show reviews" }));
  expect(screen.getAllByRole("button", { name: /^Set up all/ })).toHaveLength(
    1,
  );
  await user.click(
    screen.getByRole("button", { name: "Set up all 2 for Paper Review" }),
  );
  expect(onSetUp).toHaveBeenCalledExactlyOnceWith([
    expect.objectContaining({ key: "a" }),
    expect.objectContaining({ key: "b" }),
  ]);
  expect(mocks.dismissLeftReviews).toHaveBeenCalledWith(["a", "b"]);
});

it("says when a review was still reading its document", async () => {
  const user = userEvent.setup();
  mocks.leftReviews.mockResolvedValue([review("scan", { started: true })]);
  const { unmount } = show();
  expect(await screen.findByRole("status")).toHaveTextContent(
    "1 review was still reading its document when Pipeline closed.",
  );
  await user.click(screen.getByRole("button", { name: "Show review" }));
  const list = screen.getByRole("dialog", {
    name: "Reviews that stopped while reading",
  });
  expect(within(list).queryByText(/Stopped while reading/)).toBeNull();
  await user.click(within(list).getByRole("button", { name: "Set up again" }));
  expect(onSetUp).toHaveBeenCalledExactlyOnceWith([
    expect.objectContaining({ key: "scan" }),
  ]);
  unmount();

  mocks.leftReviews.mockResolvedValue([
    review("a", { started: true }),
    review("b", { started: true }),
  ]);
  show();
  expect(await screen.findByRole("status")).toHaveTextContent(
    "2 reviews were still reading their documents when Pipeline closed.",
  );
});

it("tells reviews that were reading from those that never started", async () => {
  const user = userEvent.setup();
  mocks.leftReviews.mockResolvedValue([
    review("scan", { started: true }),
    review("next"),
    review("again", { runId: "run-7", started: true }),
  ]);
  show();
  expect(await screen.findByRole("status")).toHaveTextContent(
    "3 reviews were waiting or still reading when Pipeline closed.",
  );
  await user.click(screen.getByRole("button", { name: "Show reviews" }));
  const rows = within(screen.getByRole("dialog")).getAllByRole("listitem");
  expect(rows[0]).toHaveTextContent("Stopped while reading");
  expect(rows[1]).not.toHaveTextContent("Stopped while reading");
  expect(rows[2]).not.toHaveTextContent("Stopped while reading");
});
