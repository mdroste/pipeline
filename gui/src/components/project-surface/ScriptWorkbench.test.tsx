import {
  act,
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
import FileWorkspace from "../file-workspace/FileWorkspace";
import ScriptRunControls from "./ScriptRunControls";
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
  executionClient: {
    detectToolchains: async () => ({ tools: [] }),
    listExecutionProfiles: async () => [],
    listExecutions: async () => [],
  },
}));
function runScope(name: RegExp) {
  fireEvent.click(screen.getByRole("button", { name: "Run options" }));
  fireEvent.click(screen.getByRole("menuitem", { name }));
}
beforeEach(() => vi.clearAllMocks());
beforeAll(() => {
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => new DOMRect(0, 0, 10, 10);
});
it("keeps Run options and Tools beside the correct split editor", async () => {
  const request = vi.fn();
  const setup = vi.fn();
  const paths = ["a.py", "b.py"];
  localStorage.setItem(
    "pipeline.files.layout.script-split",
    JSON.stringify({
      groups: paths.map((path) => ({ tabs: [path], active: { path } })),
      focus: 0,
      browser: false,
    }),
  );
  render(
    <ScriptContext.Provider
      value={{
        workspaceId: "ws",
        paths,
        busy: false,
        beforeProfile: () => true,
        request,
        issues: null,
        report: vi.fn(),
      }}
    >
      <FileWorkspace
        paths={paths}
        adapter={{
          id: "script-split",
          read: async (path) => ({
            path,
            text: path === "a.py" ? "x=1" : "b=2\nprint(b)",
            hash: path,
            bytes: 12,
            editable: true,
            truncated: false,
            externalPath: null,
            mime: "text/plain",
            base64: null,
          }),
        }}
        runControls={({ path, dirty, save, execute }) => (
          <ScriptRunControls
            workspaceId="ws"
            path={path}
            dirty={dirty}
            save={save}
            execute={execute}
            onSetup={setup}
            onShowRun={vi.fn()}
          />
        )}
      />
    </ScriptContext.Provider>,
  );
  const second = await screen.findByRole("textbox", {
    name: "Source editor: b.py",
  });
  const pane = second.closest<HTMLElement>(".file-pane")!;
  const bar = within(pane.querySelector<HTMLElement>(".ui-pane-toolbar")!);
  expect(bar.getByRole("button", { name: "Tools" })).toBeVisible();
  expect(bar.getByRole("button", { name: "0 issues" })).toBeVisible();
  expect(bar.queryByText("b.py")).toBeNull();
  expect(pane.querySelector(".ui-pane-toolbar--plain")).toBeNull();
  const view = EditorView.findFromDOM(second)!;
  act(() => view.dispatch({ selection: { anchor: 4, head: 12 } }));
  fireEvent.click(bar.getByRole("button", { name: "Run options" }));
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Run selection / line" }),
  );
  expect(request).toHaveBeenCalledWith(
    { path: "b.py", line: 2, code: "print(b)" },
    false,
  );
  fireEvent.keyDown(second, { key: "Enter", ctrlKey: true, shiftKey: true });
  await waitFor(() => expect(setup).toHaveBeenCalledWith("b.py"));
  expect(request).toHaveBeenCalledTimes(1);
  fireEvent.click(bar.getByRole("radio", { name: "Unsaved changes" }));
  expect(bar.queryByRole("button", { name: "Tools" })).toBeNull();
  fireEvent.click(bar.getByRole("button", { name: "Run options" }));
  expect(screen.queryByRole("menuitem", { name: "Run cell" })).toBeNull();
  expect(screen.getByRole("menuitem", { name: "Run settings…" })).toBeVisible();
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
    await screen.findByRole("button", { name: "Start Python and run" }),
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
  runScope(/^Run cell/);
  await waitFor(() =>
    expect(scriptClient.submit).toHaveBeenLastCalledWith(
      expect.objectContaining({ sessionId: "python-a" }),
    ),
  );
  runScope(/^Run clean/);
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
    const tools = screen.getByRole("button", { name: "Tools" });
    expect(screen.queryByLabelText("Variable dictionary")).toBeNull();
    fireEvent.click(tools);
    fireEvent.change(screen.getByLabelText("Variable dictionary"), {
      target: { value: "data/income.dta" },
    });
    await waitFor(() =>
      expect(dictionary).toHaveBeenCalledWith("data/income.dta"),
    );
    await screen.findByText(/1 variable/);
    fireEvent.keyDown(screen.getByLabelText("Variable dictionary"), {
      key: "Escape",
    });
    expect(tools).toHaveFocus();
    fireEvent.click(tools);
    expect(screen.getByLabelText("Variable dictionary")).toHaveValue(
      "data/income.dta",
    );
    const editor = EditorView.findFromDOM(
      screen.getByRole("textbox", { name: "Source editor" }),
    )!;
    fireEvent.click(screen.getByRole("button", { name: "Complete" }));
    await waitFor(() =>
      expect(
        currentCompletions(editor.state).map((completion) => completion.label),
      ).toContain("real_wage"),
    );
    fireEvent.click(tools);
    fireEvent.change(screen.getByLabelText("Variable dictionary"), {
      target: { value: "other/payroll.parquet" },
    });
    fireEvent.pointerDown(document.body);
    await waitFor(() =>
      expect(dictionary).toHaveBeenLastCalledWith("other/payroll.parquet"),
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
      name: /^(Start|Resume).* and run$/,
    }),
  );
  const bar = await screen.findByRole("region", {
    name: "Interactive results",
  });
  expect(
    await within(bar).findByText("Python · Variables kept from the last run"),
  ).toBeVisible();
  fireEvent.click(
    within(bar).getByRole("button", { name: "More for these results" }),
  );
  fireEvent.click(screen.getByRole("menuitem", { name: /^Start fresh/ }));
  await waitFor(() =>
    expect(scriptClient.stop).toHaveBeenCalledWith("ws", "python-b"),
  );
});

it.each([
  ["python", "a.py", "x = 1", "Python"],
  ["stata", "a.do", "sysuse auto", "Stata"],
])(
  "stops a %s command and shows what is left",
  async (language, path, code, name) => {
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
    runScope(/^Run cell/);
    fireEvent.click(
      await screen.findByRole("button", { name: `Start ${name} and run` }),
    );
    const stop = await screen.findByRole("button", { name: "Stop" });
    await waitFor(() => expect(stop).toBeEnabled());
    expect(canPlay?.()).toBe(false);
    fireEvent.click(stop);
    await screen.findByText(
      kept ? "Python · Variables kept from the last run" : "Stata has stopped",
    );
    // A session that waits holds nothing back, so Play goes ahead beside it.
    expect(canPlay?.()).toBe(true);
    expect(scriptClient.stop).toHaveBeenCalledTimes(1);
  },
);
