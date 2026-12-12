import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeAll, afterAll, beforeEach, expect, it, vi } from "vitest";
import WorkspaceContextTray, {
  addContextObject,
  addContextObjectsWhenReady,
} from "./WorkspaceContextTray";
import DialogService from "./DialogService";
import { appEvents } from "../lib/appEvents";
import type { ContextSelection, OpenResearchObject } from "../lib/deskClient";
const dialogMethods = {
  showModal: HTMLDialogElement.prototype.showModal,
  close: HTMLDialogElement.prototype.close,
};
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function () {
    this.removeAttribute("open");
  };
});
afterAll(() => Object.assign(HTMLDialogElement.prototype, dialogMethods));
const mocks = vi.hoisted(() => ({
  context: vi.fn(),
  read: vi.fn(),
  saveContext: vi.fn(),
}));
vi.mock("../lib/deskClient", () => ({ deskClient: mocks }));
const object: OpenResearchObject = {
  kind: "paper",
  id: "revision-one",
  revision: "captured-hash",
  start: 20,
  end: 80,
};
const paper = (id: string): OpenResearchObject => ({
  kind: "paper",
  id,
  revision: "hash",
});
const onError = vi.fn();
const tray = (sessionId = "a", disabled = false) => (
  <WorkspaceContextTray
    workspaceId="w"
    sessionId={sessionId}
    disabled={disabled}
    onError={onError}
  />
);
const loaded = async (sessionId = "a") => {
  await waitFor(() =>
    expect(mocks.context).toHaveBeenLastCalledWith(sessionId),
  );
  await act(async () => {});
};
const sources = () => screen.queryByRole("group", { name: "Selected sources" });
beforeEach(() => {
  vi.clearAllMocks();
  mocks.context.mockResolvedValue({ revision: 0, items: [] });
  mocks.read.mockImplementation(async (_ws, ref) => ({
    title: `Source ${ref.id}`,
  }));
  mocks.saveContext.mockImplementation(async (_id, current, items) => ({
    revision: current.revision + 1,
    items,
  }));
});
it("persists an exact passage and its role without replacing it with the current document", async () => {
  render(tray());
  await loaded();
  // An empty source list takes no space.
  expect(sources()).not.toBeInTheDocument();
  act(() => addContextObject("w", object));
  expect(await screen.findByText("Source revision-one")).toBeVisible();
  expect(mocks.saveContext).toHaveBeenCalledWith(
    "a",
    { revision: 0, items: [] },
    [{ role: "main", object }],
  );
  fireEvent.click(
    screen.getByRole("button", {
      name: "Source revision-one, used as Main paper. Change how it is used",
    }),
  );
  expect(
    screen.getByRole("menuitemradio", { name: "Main paper" }),
  ).toBeChecked();
  // Roles read as a researcher would say them, not as stored identifiers.
  expect(screen.queryByText("referee_report")).not.toBeInTheDocument();
  fireEvent.click(
    screen.getByRole("menuitemradio", { name: "Referee report" }),
  );
  await waitFor(() =>
    expect(mocks.saveContext).toHaveBeenLastCalledWith(
      "a",
      expect.objectContaining({ revision: 1 }),
      [{ role: "referee_report", object }],
    ),
  );
  await screen.findByRole("button", {
    name: /Source revision-one, used as Referee report/,
  });
  fireEvent.click(
    screen.getByLabelText("Remove Source revision-one from context"),
  );
  await waitFor(() => expect(sources()).not.toBeInTheDocument());
  expect(mocks.saveContext).toHaveBeenLastCalledWith(
    "a",
    expect.objectContaining({ revision: 2 }),
    [],
  );
});
it("refuses source changes while a turn is active", async () => {
  render(tray("a", true));
  await loaded();
  act(() => addContextObject("w", object));
  expect(mocks.saveContext).not.toHaveBeenCalled();
  expect(onError).toHaveBeenCalled();
});
it("holds sources that follow an import until the conversation can take them", async () => {
  const view = render(tray("a", true));
  await loaded();
  act(() =>
    addContextObjectsWhenReady("w", [paper("one"), paper("two"), paper("one")]),
  );
  expect(mocks.saveContext).not.toHaveBeenCalled();
  expect(onError).not.toHaveBeenCalled();
  view.rerender(tray("a", false));
  await waitFor(() =>
    expect(mocks.saveContext).toHaveBeenCalledWith(
      "a",
      { revision: 0, items: [] },
      [
        { role: "main", object: paper("one") },
        { role: "supporting", object: paper("two") },
      ],
    ),
  );
  expect(mocks.saveContext).toHaveBeenCalledTimes(1);
  expect(await screen.findByText("Source two")).toBeVisible();
});
it("keeps all sources accessible when the dock is shortened", async () => {
  mocks.context.mockResolvedValue({
    revision: 1,
    items: ["one", "two"].map((id) => ({
      role: "supporting",
      object: paper(id),
    })),
  });
  let resize: (height: number) => void = () => {};
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(private callback: ResizeObserverCallback) {}
      observe(target: Element) {
        if (target.matches(".workspace-assistant")) {
          resize = (height) =>
            this.callback(
              [{ contentRect: { width: 920, height } } as ResizeObserverEntry],
              this as unknown as ResizeObserver,
            );
        }
      }
      disconnect() {}
    },
  );
  try {
    render(<section className="workspace-assistant">{tray()}</section>);
    await screen.findByText("Source one");
    act(() => resize(200));
    expect(screen.queryByText("Source one")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "2 sources" }));
    expect(screen.getByText("Source two")).toBeVisible();
    act(() => resize(720));
    expect(screen.queryByRole("button", { name: "2 sources" })).toBeNull();
    expect(screen.getByText("Source one")).toBeVisible();
    expect(mocks.saveContext).not.toHaveBeenCalled();
  } finally {
    vi.unstubAllGlobals();
  }
});
it("keeps the row to a few chips and lists the rest on request", async () => {
  mocks.context.mockResolvedValue({
    revision: 4,
    items: ["one", "two", "three", "four", "five"].map((id) => ({
      role: "supporting",
      object: paper(id),
    })),
  });
  render(tray());
  await screen.findByText("Source three");
  expect(screen.queryByText("Source four")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "+2 more" }));
  expect(screen.getByText("Source four")).toBeVisible();
  fireEvent.click(screen.getByLabelText("Remove Source five from context"));
  await waitFor(() =>
    expect(mocks.saveContext).toHaveBeenCalledWith(
      "a",
      expect.objectContaining({ revision: 4 }),
      expect.not.arrayContaining([
        { role: "supporting", object: paper("five") },
      ]),
    ),
  );
  expect(await screen.findByRole("button", { name: "+1 more" })).toBeVisible();
});
it("ignores a completed source save belonging to the conversation just left", async () => {
  let finish!: (value: ContextSelection) => void;
  mocks.saveContext.mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const view = render(tray());
  await loaded();
  act(() => addContextObject("w", object));
  await waitFor(() => expect(mocks.saveContext).toHaveBeenCalled());
  view.rerender(tray("b"));
  await loaded("b");
  await act(async () =>
    finish({ revision: 1, items: [{ role: "main", object }] }),
  );
  expect(screen.queryByText("Source revision-one")).not.toBeInTheDocument();
  expect(mocks.context).toHaveBeenLastCalledWith("b");
});
it("reloads authoritative selection after a concurrent edit conflict", async () => {
  mocks.saveContext.mockRejectedValue({ message: "Sources changed; refresh" });
  render(tray());
  await loaded();
  mocks.context.mockResolvedValue({
    revision: 7,
    items: [{ role: "source", object }],
  });
  act(() => addContextObject("w", object));
  await screen.findByText("Source revision-one");
  expect(onError).toHaveBeenCalled();
  expect(
    screen.getByRole("button", {
      name: /Source revision-one, used as Source\./,
    }),
  ).toBeInTheDocument();
});

it("opens a source from its menu", async () => {
  mocks.context.mockResolvedValue({
    revision: 1,
    items: [{ role: "source", object }],
  });
  mocks.read.mockResolvedValue({ title: "Paper" });
  const opened = vi.fn();
  const off = appEvents.on("open-object", opened);
  render(tray());
  await loaded();
  fireEvent.click(
    await screen.findByRole("button", { name: /^Paper, used as/ }),
  );
  fireEvent.click(await screen.findByRole("menuitem", { name: "Open" }));
  expect(opened).toHaveBeenCalledWith({ workspaceId: "w", object });
  off();
});

it("opens a source's menu on right-click, with Remove", async () => {
  mocks.context.mockResolvedValue({
    revision: 1,
    items: [{ role: "source", object }],
  });
  mocks.read.mockResolvedValue({ title: "Paper" });
  render(tray());
  await loaded();
  const chip = await screen.findByRole("button", { name: /^Paper, used as/ });
  expect(fireEvent.contextMenu(chip)).toBe(false);
  expect(screen.getByRole("menu", { name: "Role for Paper" })).toBeVisible();
  expect(screen.getByRole("menuitemradio", { name: "Source" })).toBeChecked();
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Remove from context" }),
  );
  await waitFor(() =>
    expect(mocks.saveContext).toHaveBeenLastCalledWith(
      "a",
      expect.objectContaining({ revision: 1 }),
      [],
    ),
  );
});

it("keeps the names it could read when one source can't be read", async () => {
  const items = [paper("good"), paper("bad")].map((object, index) => ({
    object,
    role: "source" as const,
    position: index,
  }));
  mocks.context.mockResolvedValue({ revision: 1, items });
  mocks.read.mockImplementation(async (_w: string, object: any) => {
    if (object.id === "bad") throw new Error("gone");
    return { title: "Readable paper" };
  });
  mocks.saveContext.mockImplementation(async (_s, _o, next) => ({
    revision: 2,
    items: next,
  }));
  render(tray());
  await screen.findByLabelText("Remove Readable paper from context");
  expect(
    screen.getByLabelText("Remove paper (could not be read) from context"),
  ).toBeInTheDocument();
  expect(onError).not.toHaveBeenCalled();

  // Reading a source loads its full text, so a change reads only what is new.
  mocks.read.mockClear();
  fireEvent.click(screen.getByLabelText("Remove Readable paper from context"));
  await waitFor(() => expect(mocks.saveContext).toHaveBeenCalled());
  await act(async () => {});
  expect(mocks.read).not.toHaveBeenCalled();
});

it("keeps exact versions and passages in selectable details and displays real capture dates", async () => {
  mocks.context.mockResolvedValue({
    revision: 1,
    items: [
      { role: "main", object },
      {
        role: "prior_draft",
        object: { ...object, id: "old", revision: "older-full-hash" },
      },
    ],
  });
  mocks.read.mockImplementation(async (_ws, ref) => ({
    title: "Same document",
    capturedAt:
      ref.id === "old" ? "2025-01-02T12:30:00Z" : "2026-02-03T12:30:00Z",
  }));
  render(<DialogService>{tray()}</DialogService>);
  const sources = await screen.findAllByRole("button", {
    name: /Same document, used as .*Captured/,
  });
  expect(sources).toHaveLength(2);
  expect(sources[0].getAttribute("aria-label")).toContain("2026");
  expect(sources[1].getAttribute("aria-label")).toContain("2025");
  fireEvent.click(sources[0]);
  expect(screen.queryByText(/captured-hash/)).toBeNull();
  fireEvent.click(screen.getByRole("menuitem", { name: "Details…" }));
  const details = await screen.findByRole("dialog", { name: "Source details" });
  expect(details).toHaveTextContent("Version captured-hash");
  expect(details).toHaveTextContent("Bytes 20–80");
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
});
