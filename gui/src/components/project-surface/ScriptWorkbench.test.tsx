import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { currentCompletions } from "@codemirror/autocomplete";
import { useContext } from "react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { scriptClient, type ScriptResult } from "../../lib/scriptClient";
import { ScriptContext } from "./scriptContext";
import SourceEditor from "../file-workspace/SourceEditor";
import ScriptWorkbench from "./ScriptWorkbench";
import Figures, { figures } from "./Figures";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";
vi.mock("../../lib/scriptClient", () => ({
  scriptClient: {
    status: vi.fn(async () => null),
    submit: vi.fn(),
    stop: vi.fn(),
    automaticPython: async () => "/conda/bin/python3",
    preview: vi.fn(),
    export: vi.fn(),
  },
}));
vi.mock("../../lib/workbench/executionClient", () => ({
  executionClient: { detectToolchains: async () => ({ tools: [] }) },
}));
beforeEach(() => vi.clearAllMocks());
beforeAll(() => {
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => new DOMRect(0, 0, 10, 10);
});
it("reviews the first cell, continues only in the returned session, and resets it for a clean run", async () => {
  const session = {
    language: "python",
    id: "python-a",
    interpreter: "python",
    busy: false,
    stopping: false,
  };
  const result = {
    session,
    success: true,
    output: "ready",
    plots: [],
    truncated: false,
  };
  vi.mocked(scriptClient.submit).mockImplementation(async (req) => {
    vi.mocked(scriptClient.status).mockResolvedValue(
      req.persistent ? session : null,
    );
    return { ...result, session: req.persistent ? session : null };
  });
  const code = "# %%\nx=5\n# %%\nprint(x)";
  render(
    <ScriptWorkbench
      workspaceId="ws"
      paths={["a.py"]}
      root="/project"
      showProfile={false}
      onRun={() => {}}
    >
      <SourceEditor path="ws/a.py" scriptPath="a.py" value={code} />
    </ScriptWorkbench>,
  );
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Source editor" }), {
    key: "Enter",
    shiftKey: true,
  });
  expect(scriptClient.submit).not.toHaveBeenCalled();
  expect(
    await screen.findByText("Automatic Python 3 (/conda/bin/python3)"),
  ).toBeInTheDocument();
  fireEvent.click(
    await screen.findByRole("button", { name: "Start session and run" }),
  );
  await screen.findByText("ready");
  expect(scriptClient.submit).toHaveBeenCalledWith(
    expect.objectContaining({
      path: "a.py",
      line: 2,
      code: "x=5",
      sessionId: null,
      persistent: true,
    }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Run cell" }));
  await waitFor(() =>
    expect(scriptClient.submit).toHaveBeenLastCalledWith(
      expect.objectContaining({ sessionId: "python-a" }),
    ),
  );
  fireEvent.click(screen.getByRole("button", { name: "Run clean" }));
  fireEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Run clean",
    }),
  );
  await waitFor(() =>
    expect(scriptClient.stop).toHaveBeenCalledWith("ws", "python-a"),
  );
  expect(scriptClient.submit).toHaveBeenLastCalledWith(
    expect.objectContaining({
      persistent: false,
      code,
      line: 1,
      sessionId: null,
    }),
  );
});
it("compares saved outputs by run ID and exports only the selected bytes", async () => {
  const run = (id: string) =>
    ({
      id,
      createdAt: "2026-12-12",
      validation: {},
      outcome: "completed",
      outputManifest: { artifacts: [{ path: "plot.png", artifactId: "art" }] },
    }) as unknown as ResearchExecution;
  vi.mocked(scriptClient.preview).mockImplementation(async (_, id) =>
    id === "a" ? "YWJj" : "YQ==",
  );
  vi.mocked(scriptClient.export).mockResolvedValue(null);
  render(
    <Figures
      items={figures("ws", run("a"))}
      history={figures("ws", run("b"))}
    />,
  );
  await screen.findByRole("img", { name: "plot.png" });
  fireEvent.click(screen.getByRole("combobox", { name: "Compare plots" }));
  fireEvent.click(
    screen.getByRole("option", { name: /^plot\.png · Dec 1[12], 2026/ }),
  );
  await waitFor(() =>
    expect(screen.getAllByRole("img", { name: "plot.png" })).toHaveLength(2),
  );
  fireEvent.click(screen.getAllByRole("button", { name: "Export copy…" })[1]);
  expect(scriptClient.export).toHaveBeenCalledWith("plot.png", "YQ==");
  expect(scriptClient.preview).toHaveBeenCalledWith("ws", "a", "art");
  expect(scriptClient.preview).toHaveBeenCalledWith("ws", "b", "art");
});

it("loads the chosen data dictionary and offers the variables in CodeMirror", async () => {
  const files = await import("../../lib/fileWorkspaceClient");
  const dictionary = vi.fn(async () => ({
    format: "stata" as const,
    rows: 12,
    variableCount: 1,
    variables: [
      { name: "real_wage", label: "Real wage", storageType: "double" },
    ],
    valueLabels: [],
    notes: [],
    rowsReadable: true,
  }));
  const adapter = files.workspaceFileAdapter({ workspaceId: "ws" });
  const mock = vi
    .spyOn(files, "workspaceFileAdapter")
    .mockReturnValue({ ...adapter, dictionary });
  try {
    render(
      <ScriptWorkbench
        workspaceId="ws"
        paths={["data/income.dta", "test.do"]}
        root="/project"
        showProfile={false}
        onRun={() => {}}
      >
        <SourceEditor path="ws/test.do" scriptPath="test.do" value="" />
      </ScriptWorkbench>,
    );
    fireEvent.change(screen.getByLabelText("Variable dictionary"), {
      target: { value: "data/income.dta" },
    });
    await waitFor(() =>
      expect(dictionary).toHaveBeenCalledWith("data/income.dta"),
    );
    await screen.findByText(/1 variable/);
    const editor = EditorView.findFromDOM(
      screen.getByRole("textbox", { name: "Source editor" }),
    )!;
    fireEvent.click(screen.getByRole("button", { name: "Complete" }));
    await waitFor(() =>
      expect(
        currentCompletions(editor.state).map((completion) => completion.label),
      ).toContain("real_wage"),
    );
  } finally {
    mock.mockRestore();
  }
});

it("shows the results bar only after a command runs, and Start fresh ends the session", async () => {
  const session = {
    language: "python",
    id: "python-b",
    interpreter: "python",
    busy: false,
    stopping: false,
  };
  vi.mocked(scriptClient.status).mockResolvedValue(session);
  vi.mocked(scriptClient.stop).mockResolvedValue(undefined as never);
  vi.mocked(scriptClient.submit).mockResolvedValue({
    session,
    success: true,
    output: "done",
    plots: [],
    truncated: false,
  });
  render(
    <ScriptWorkbench
      workspaceId="ws"
      paths={["a.py"]}
      root="/project"
      showProfile={false}
      onRun={() => {}}
    >
      <SourceEditor path="ws/a.py" scriptPath="a.py" value="x = 1" />
    </ScriptWorkbench>,
  );
  await waitFor(() => expect(scriptClient.status).toHaveBeenCalled());
  expect(
    screen.queryByRole("region", { name: "Interactive results" }),
  ).toBeNull();
  fireEvent.keyDown(screen.getByRole("textbox", { name: "Source editor" }), {
    key: "Enter",
    shiftKey: true,
  });
  fireEvent.click(
    await screen.findByRole("button", {
      name: /session and run|Resume and run/,
    }),
  );
  const bar = await screen.findByRole("region", {
    name: "Interactive results",
  });
  expect(
    await within(bar).findByText("Python · Variables kept from the last run"),
  ).toBeVisible();
  fireEvent.click(within(bar).getByRole("button", { name: "Start fresh" }));
  await waitFor(() =>
    expect(scriptClient.stop).toHaveBeenCalledWith("ws", "python-b"),
  );
});

it.each([
  ["python", "a.py", "x = 1", "Stop"],
  ["stata", "a.do", "sysuse auto", "Stop session"],
])(
  "stops a %s command and shows what is left of its session",
  async (language, path, code, label) => {
    const session = {
      language,
      id: "live",
      interpreter: language,
      busy: true,
      stopping: false,
    };
    let finish: (result: ScriptResult) => void = () => {};
    vi.mocked(scriptClient.status).mockResolvedValue(null);
    vi.mocked(scriptClient.submit).mockImplementation(() => {
      vi.mocked(scriptClient.status).mockResolvedValue(session);
      return new Promise((done) => {
        finish = done;
      });
    });
    const kept = language === "python" ? { ...session, busy: false } : null;
    vi.mocked(scriptClient.stop).mockImplementation(async () => {
      vi.mocked(scriptClient.status).mockResolvedValue(kept);
      finish({
        session: kept,
        success: false,
        output: "KeyboardInterrupt",
        plots: [],
        truncated: false,
      });
    });
    let canPlay: (() => boolean) | undefined;
    function Play() {
      canPlay = useContext(ScriptContext)?.beforeProfile;
      return null;
    }
    render(
      <ScriptWorkbench
        workspaceId="ws"
        paths={[path]}
        root="/project"
        showProfile={false}
        onRun={() => {}}
      >
        <Play />
        <SourceEditor path={`ws/${path}`} scriptPath={path} value={code} />
      </ScriptWorkbench>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Run cell" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "Start session and run" }),
    );
    const stop = await screen.findByRole("button", { name: label });
    await waitFor(() => expect(stop).toBeEnabled());
    expect(canPlay?.()).toBe(false);
    fireEvent.click(stop);
    await screen.findByText(
      kept ? "Python · Variables kept from the last run" : "Session ended",
    );
    // A session that waits holds nothing back, so Play goes ahead beside it.
    expect(canPlay?.()).toBe(true);
    expect(scriptClient.stop).toHaveBeenCalledTimes(1);
  },
);
