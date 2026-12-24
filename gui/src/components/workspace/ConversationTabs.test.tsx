import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import ConversationTabs from "./ConversationTabs";
import { tabInUse } from "../app/closeTab";
import useConversationTabs, {
  loadConversationTabs,
  neighbourTab,
} from "../../hooks/workspace/useConversationTabs";

beforeEach(() => localStorage.clear());

const sessions = [
  { id: "a", title: "Alpha" },
  { id: "b", title: "Beta" },
  { id: "c", title: "Gamma" },
];

let api: ReturnType<typeof useConversationTabs>;
function Harness({
  workspaceId = "project",
  sessionId,
  list = sessions,
}: {
  workspaceId?: string | null;
  sessionId: string | null;
  list?: { id: string; title: string }[];
}) {
  api = useConversationTabs(workspaceId, sessionId, list);
  return <p>{api.tabs.map((tab) => tab.title).join(", ")}</p>;
}

it("opens a tab for each conversation selected and remembers them per project", () => {
  const view = render(<Harness sessionId="a" />);
  view.rerender(<Harness sessionId="b" />);
  view.rerender(<Harness sessionId="a" />);
  expect(screen.getByText("Alpha, Beta")).toBeInTheDocument();
  expect(loadConversationTabs("project")).toEqual([
    { id: "a", title: "Alpha" },
    { id: "b", title: "Beta" },
  ]);
  // Another project has its own tabs; coming back restores these.
  view.rerender(<Harness workspaceId="other" sessionId="c" />);
  expect(screen.getByText("Gamma")).toBeInTheDocument();
  view.rerender(<Harness sessionId="a" />);
  expect(screen.getByText("Alpha, Beta")).toBeInTheDocument();
});

it("keeps a closed-over title for conversations outside the loaded list", () => {
  const view = render(<Harness sessionId="a" />);
  view.rerender(
    <Harness sessionId="a" list={[{ id: "a", title: "Alpha renamed" }]} />,
  );
  expect(screen.getByText("Alpha renamed")).toBeInTheDocument();
  // The list paged the conversation out; its tab keeps the last title.
  view.rerender(<Harness sessionId={null} list={[]} />);
  expect(screen.getByText("Alpha renamed")).toBeInTheDocument();
});

it("reorders, closes and forgets tabs, including another project's", () => {
  localStorage.setItem(
    "pipeline.workspace.openConversations.other",
    JSON.stringify([{ id: "x", title: "Elsewhere" }]),
  );
  const view = render(<Harness sessionId="a" />);
  view.rerender(<Harness sessionId="b" />);
  view.rerender(<Harness sessionId="c" />);
  act(() => api.move("c", 0));
  expect(screen.getByText("Gamma, Alpha, Beta")).toBeInTheDocument();
  act(() => api.close("a"));
  expect(screen.getByText("Gamma, Beta")).toBeInTheDocument();
  act(() => api.forget("b", "project"));
  expect(screen.getByText("Gamma")).toBeInTheDocument();
  act(() => api.forget("x", "other"));
  expect(loadConversationTabs("other")).toEqual([]);
});

it("moves an open conversation's tab with it to another project", () => {
  localStorage.setItem(
    "pipeline.workspace.openConversations.other",
    JSON.stringify([{ id: "x", title: "Elsewhere" }]),
  );
  const view = render(<Harness sessionId="a" />);
  view.rerender(<Harness sessionId="c" />);
  // The move began in "project"; the page follows the conversation before
  // that move forgets its old tab.
  const started = api;
  view.rerender(<Harness workspaceId="other" sessionId="c" />);
  act(() => started.forget("c", "project"));
  expect(screen.getByText("Elsewhere, Gamma")).toBeInTheDocument();
  expect(loadConversationTabs("other")).toEqual([
    { id: "x", title: "Elsewhere" },
    { id: "c", title: "Gamma" },
  ]);
  expect(loadConversationTabs("project")).toEqual([
    { id: "a", title: "Alpha" },
  ]);
  // A close from the earlier project no longer reaches this one's tabs.
  act(() => started.close("x"));
  expect(screen.getByText("Elsewhere, Gamma")).toBeInTheDocument();
});

it("ignores damaged saved tabs", () => {
  localStorage.setItem(
    "pipeline.workspace.openConversations.project",
    JSON.stringify([{ id: "a", title: "Alpha" }, { id: 3 }, "b", null]),
  );
  expect(loadConversationTabs("project")).toEqual([
    { id: "a", title: "Alpha" },
  ]);
  localStorage.setItem("pipeline.workspace.openConversations.project", "{");
  expect(loadConversationTabs("project")).toEqual([]);
});

it("hands a closed tab's place to the next tab, else the previous one", () => {
  expect(neighbourTab(sessions, "a")).toBe("b");
  expect(neighbourTab(sessions, "c")).toBe("b");
  expect(neighbourTab([sessions[0]], "a")).toBeNull();
});

it("selects, closes and reorders tabs from the keyboard and pointer", () => {
  const select = vi.fn();
  const close = vi.fn();
  const move = vi.fn();
  render(
    <ConversationTabs
      tabs={sessions}
      active="b"
      working
      disabled={false}
      onSelect={select}
      onClose={close}
      onMove={move}
    />,
  );
  const strip = screen.getByRole("tablist", { name: "Open conversations" });
  const tabs = within(strip).getAllByRole("tab");
  // The working dot is named for screen readers, not shown by color alone.
  expect(tabs.map((tab) => tab.textContent)).toEqual([
    "Alpha",
    "Beta, responding",
    "Gamma",
  ]);
  expect(tabs[1]).toHaveAttribute("aria-selected", "true");
  // Only the selected, replying conversation shows the working dot.
  expect(document.querySelectorAll(".workspace-tab-working")).toHaveLength(1);
  expect(tabs[1].querySelector(".workspace-tab-working")).not.toBeNull();
  fireEvent.click(tabs[2]);
  expect(select).toHaveBeenCalledWith("c");
  fireEvent.keyDown(tabs[1], { key: "Delete" });
  expect(close).toHaveBeenCalledWith("b");
  fireEvent.keyDown(tabs[1], {
    key: "PageDown",
    ctrlKey: true,
    shiftKey: true,
  });
  expect(move).toHaveBeenCalledWith("b", 2);
  fireEvent.click(screen.getByRole("button", { name: "Close Gamma" }));
  expect(close).toHaveBeenCalledWith("c");
});

it("keeps the selected tab usable while switching is unavailable", () => {
  const close = vi.fn();
  render(
    <ConversationTabs
      tabs={sessions}
      active="a"
      working={false}
      disabled
      onSelect={vi.fn()}
      onClose={close}
      onMove={vi.fn()}
    />,
  );
  const tabs = screen.getAllByRole("tab");
  expect(tabs[0]).toBeEnabled();
  expect(tabs[1]).toBeDisabled();
  expect(screen.getByRole("button", { name: "Close Alpha" })).toBeDisabled();
  fireEvent.keyDown(tabs[0], { key: "Delete" });
  expect(close).not.toHaveBeenCalled();
});

it("closes other tabs from a tab's right-click menu, opening the kept one first", () => {
  const select = vi.fn();
  const close = vi.fn();
  const move = vi.fn();
  const tabsFor = (active: string) => (
    <ConversationTabs
      tabs={sessions}
      active={active}
      working={false}
      disabled={false}
      onSelect={select}
      onClose={close}
      onMove={move}
    />
  );
  const view = render(tabsFor("b"));
  const names = () =>
    within(screen.getByRole("menu"))
      .getAllByRole("menuitem")
      .map((item) => item.querySelector("span > span")?.textContent);

  fireEvent.contextMenu(screen.getByRole("tab", { name: "Alpha" }));
  expect(names()).toEqual([
    "Close",
    "Close others",
    "Close tabs to the right",
    "Move tab right",
  ]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Close others" }));
  // Beta is open, so Alpha opens before Beta and Gamma close.
  expect(select).toHaveBeenCalledWith("a");
  expect(close).not.toHaveBeenCalled();
  view.rerender(tabsFor("a"));
  expect(close.mock.calls).toEqual([["b"], ["c"]]);

  close.mockClear();
  fireEvent.contextMenu(screen.getByRole("tab", { name: "Beta" }));
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Close tabs to the right" }),
  );
  // The open tab is not among them, so Gamma closes at once.
  expect(close.mock.calls).toEqual([["c"]]);
  fireEvent.contextMenu(screen.getByRole("tab", { name: "Beta" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Move tab left" }));
  expect(move).toHaveBeenCalledWith("b", 0);
});

it("marks every tab whose conversation is responding", () => {
  render(
    <ConversationTabs
      tabs={sessions}
      active="a"
      working
      running={new Set(["a", "c"])}
      disabled={false}
      onSelect={vi.fn()}
      onClose={vi.fn()}
      onMove={vi.fn()}
    />,
  );
  const tabs = within(
    screen.getByRole("tablist", { name: "Open conversations" }),
  ).getAllByRole("tab");
  expect(
    tabs.map((tab) => Boolean(tab.querySelector(".workspace-tab-working"))),
  ).toEqual([true, false, true]);
});

it("offers the open conversation's own close button to the keyboard", () => {
  const close = vi.fn();
  render(
    <ConversationTabs
      tabs={sessions}
      active="b"
      working={false}
      disabled={false}
      onSelect={vi.fn()}
      onClose={close}
      onMove={vi.fn()}
    />,
  );
  tabInUse(null)?.click();
  expect(close).toHaveBeenCalledExactlyOnceWith("b");
});
