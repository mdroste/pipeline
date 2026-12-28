import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { appEvents } from "../../lib/appEvents";
import {
  parseRoute,
  router,
  serializeRoute,
  type AppRoute,
} from "../../lib/router";
import type { FilePreview } from "../../lib/fileWorkspaceClient";
import ReviewSourceNote from "./ReviewSourceNote";
import FileWorkspace from "./FileWorkspace";

vi.mock("./SourceEditor", () => ({
  default: ({ value }: { value: string }) => <pre>{value}</pre>,
}));

const location = { path: "model.tex", line: 7 };
const route = {
  page: "workspace",
  projectId: "source",
  surface: "project",
  destination: "files",
  file: location.path,
  fileLine: location.line,
  reportSource: {
    message:
      "The LaTeX has this passage more than once. This is one of them, in model.tex.",
    runId: "run-1",
    originProjectId: "report-origin",
    editId: "P6",
  },
} as const satisfies AppRoute;

beforeEach(() => router.init(route));
afterEach(() => {
  router.setGuard(null);
  router.init({ page: "home" });
  localStorage.clear();
});

it("waits for the correct project and line, then stays dismissed until another visit", () => {
  const { rerender } = render(
    <ReviewSourceNote workspaceId="other" active={location} />,
  );
  const message = route.reportSource.message;
  expect(screen.queryByText(message)).toBeNull();
  rerender(
    <ReviewSourceNote workspaceId="source" active={{ ...location, line: 4 }} />,
  );
  expect(screen.queryByText(message)).toBeNull();
  rerender(<ReviewSourceNote workspaceId="source" active={location} />);
  expect(screen.getByText(message)).toBeVisible();
  fireEvent.click(
    screen.getByRole("button", { name: "Dismiss location note" }),
  );
  rerender(<ReviewSourceNote workspaceId="source" active={{ ...location }} />);
  expect(screen.queryByText(message)).toBeNull();
  act(() => router.apply(route));
  expect(screen.getByText(message)).toBeVisible();
  act(() =>
    appEvents.emit("workspace-destination", {
      workspaceId: "source",
      tab: "documents",
    }),
  );
  act(() =>
    appEvents.emit("workspace-destination", {
      workspaceId: "source",
      tab: "files",
    }),
  );
  expect(screen.queryByText(message)).toBeNull();
  const saved = parseRoute(serializeRoute(route))!;
  expect(saved).not.toHaveProperty("reportSource");
  act(() => router.apply(saved));
  expect(screen.queryByText(message)).toBeNull();
});

it.each([
  ["Back to report", false],
  ["Choose another source…", true],
] as const)(
  "uses guarded navigation for %s and remembers which review opened Files",
  async (name, choose) => {
    render(<ReviewSourceNote workspaceId="source" active={location} />);
    const guard = vi
      .fn()
      .mockResolvedValueOnce(false)
      .mockResolvedValueOnce(true);
    router.setGuard(guard);
    const button = screen.getByRole("button", { name });
    await act(async () => {
      fireEvent.click(button);
    });
    expect(button).toBeVisible();
    expect(router.route).toBe(route);
    await act(async () => {
      fireEvent.click(button);
    });
    expect(router.route).toEqual({
      page: "history",
      runId: "run-1",
      projectId: "report-origin",
      sourceEdit: { id: "P6", choose },
    });
    expect(parseRoute(serializeRoute(router.route))).not.toHaveProperty(
      "sourceEdit",
    );
    expect(screen.queryByText(route.reportSource.message)).toBeNull();
  },
);

it("clears the location note on an unrelated file and leaves the old tab quiet", async () => {
  const read = async (path: string): Promise<FilePreview> => ({
    path,
    hash: path,
    bytes: 10,
    editable: false,
    truncated: false,
    externalPath: null,
    scopeRoot: null,
    base64: null,
    mime: "text/plain",
    text: "Contents of " + path,
  });
  render(
    <FileWorkspace
      adapter={{ id: "location-note", read }}
      paths={["model.tex", "appendix.tex"]}
      initial={location}
      initialFileListOpen
      locationNote={(active) => (
        <ReviewSourceNote workspaceId="source" active={active} />
      )}
    />,
  );
  await screen.findByText("Contents of model.tex");
  expect(screen.getByText(route.reportSource.message)).toBeVisible();
  fireEvent.click(screen.getByText("appendix.tex"));
  await waitFor(() =>
    expect(screen.queryByText(route.reportSource.message)).toBeNull(),
  );
  fireEvent.click(screen.getByRole("tab", { name: "model.tex" }));
  await screen.findByText("Contents of model.tex");
  expect(screen.queryByText(route.reportSource.message)).toBeNull();
});
