import { useState } from "react";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { defaults, readLayout, tile, type Layout } from "./layout";
import { useWeeklySetup } from "./useWeeklySetup";

const service = vi.hoisted(() => ({
  prepare: vi.fn(),
  control: vi.fn(),
  schedules: vi.fn(),
}));
vi.mock("../../lib/taskClient", () => ({ taskClient: service }));
const key = "weekly-setup-test";
const items = [tile("review"), { ...tile("papers"), query: "wages" }];
function Dashboard() {
  const [saved, setSaved] = useState<Layout | null>(() => readLayout(key));
  const [draft, setDraft] = useState<Layout | null>(null);
  const { start, recovery } = useWeeklySetup(key, setSaved, setDraft);
  const [error, setError] = useState("");
  return (
    <>
      {items.map((item) => (
        <button
          key={item.id}
          onClick={() =>
            void start("Today", item, "chat").catch(() => setError("Failed"))
          }
        >
          {item.kind}
        </button>
      ))}
      <button onClick={() => setDraft({ ...saved!, active: "Activity" })}>
        Customize
      </button>
      <output data-testid="saved">{JSON.stringify(saved)}</output>
      <output data-testid="draft">{JSON.stringify(draft)}</output>
      {error}
      {recovery}
    </>
  );
}
const click = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));
const state = (name: string): Layout =>
  JSON.parse(screen.getByTestId(name).textContent!);
const links = (layout: Layout) =>
  layout.views[0].tiles.map((t) => t.automation);

beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  const layout = defaults();
  layout.views[0].tiles = items;
  localStorage.setItem(key, JSON.stringify(layout));
  service.prepare.mockImplementation(async (chain) => ({
    id: chain.name === "Weekly review" ? "review" : "papers",
    state: "draft",
  }));
  service.control.mockImplementation(async (run) => run);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

it("merges two finishes in reverse order into the saved layout and the open draft", async () => {
  const finish = new Map<string, () => void>();
  service.control.mockImplementation(
    (run) =>
      new Promise((resolve) => {
        finish.set(run.id, () => resolve(run));
      }),
  );
  render(<Dashboard />);
  click("review");
  click("papers");
  await waitFor(() => expect(finish.size).toBe(2));
  click("Customize");
  await act(async () => finish.get("papers")!());
  await act(async () => finish.get("review")!());
  expect(state("draft").active).toBe("Activity");
  expect(state("saved").active).toBe("Today");
  for (const layout of [readLayout(key), state("saved"), state("draft")])
    expect(links(layout)).toEqual(["review", "papers"]);
  expect(localStorage.getItem(key + ".setups")).toBeNull();
});

it("recovers the running schedule after a binding write fails, even after reopening", async () => {
  service.schedules.mockResolvedValue([{ id: "review" }]);
  const write = localStorage.setItem;
  const failure = vi
    .spyOn(localStorage, "setItem")
    .mockImplementation(function (this: Storage, name, value) {
      if (name === key) throw Error("Full");
      write.call(this, name, value);
    });
  const view = render(<Dashboard />);
  click("review");
  await screen.findByText("Failed");
  expect(service.control).toHaveBeenCalledTimes(1);
  expect(links(readLayout(key))[0]).toBeUndefined();
  view.unmount();
  failure.mockRestore();
  render(<Dashboard />);
  click("Resume setup");
  await waitFor(() => expect(links(readLayout(key))[0]).toBe("review"));
  expect(service.control).toHaveBeenCalledTimes(1);
  expect(service.prepare).toHaveBeenCalledTimes(1);
  expect(screen.queryByText("Resume setup")).toBeNull();
});

it("retries a failed preparation with the original operation identity", async () => {
  service.prepare.mockRejectedValueOnce(Error("No response"));
  render(<Dashboard />);
  click("papers");
  await screen.findByText("Failed");
  click("Resume setup");
  await waitFor(() => expect(links(readLayout(key))[1]).toBe("papers"));
  expect(service.prepare).toHaveBeenCalledTimes(2);
  expect(service.prepare.mock.calls[1][4]).toBe(
    service.prepare.mock.calls[0][4],
  );
  expect(service.control).toHaveBeenCalledTimes(1);
});
