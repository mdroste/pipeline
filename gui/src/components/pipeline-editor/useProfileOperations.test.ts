import { renderHook, act, waitFor } from "@testing-library/react";
import { beforeEach, describe, it, expect, vi } from "vitest";
import stepEditing from "../../../tests/fixtures/workflow/step-editing.json";
import { useWorkflowEditor } from "./useWorkflowEditor";
import { useProfileOperations } from "./useProfileOperations";
import { useWorkflowShortcuts } from "./useWorkflowShortcuts";
const stepIds = stepEditing.step_ids;
const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  confirm: vi.fn().mockResolvedValue(true),
  open: vi.fn().mockResolvedValue("/tmp/bundle.json"),
  notify: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mocks.open }));
vi.mock("../DialogService", () => ({
  confirmDialog: mocks.confirm,
  notify: mocks.notify,
}));
it("resets per-profile history and invalidates launch setup after bundle changes the active profile", async () => {
  localStorage.clear();
  let imported = false;
  const config = (prompt: string) => ({
    steps: [
      {
        id: "technical",
        label: "Technical",
        prompt,
        enabled: true,
        phase: "parallel",
        tools: [],
        agents: [],
        context: { include: [] },
      },
    ],
    merge: { enabled: false, prompt: "", agents: [] },
    extraction: { method: "" },
    orientation_prompt: "",
    parallel_context_template: "",
  });
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "get_pipeline_config")
      return config(imported ? "B prompt" : "A prompt");
    if (cmd === "get_active_profile") return imported ? "B" : "A";
    if (cmd === "list_profiles") return [];
    if (cmd === "import_item") return { type: "bundle", profiles: [] };
    if (cmd === "import_bundle") {
      imported = true;
      return;
    }
    throw new Error(cmd);
  });
  const changed = vi.fn();
  const { result } = renderHook(() => {
    const editor = useWorkflowEditor();
    return { editor, ops: useProfileOperations(editor, null, changed) };
  });
  await waitFor(() => expect(result.current.ops.loading).toBe(false));
  await act(async () => await result.current.ops.handleImport());
  expect(result.current.editor.activeProfile).toBe("B");
  expect(result.current.editor.config?.steps[0].prompt).toBe("B prompt");
  expect.soft(result.current.editor.history.canUndo).toBe(false);
  expect.soft(changed).toHaveBeenCalled();
  act(() => result.current.editor.history.undo());
  expect(result.current.editor.activeProfile).toBe("B");
  expect(result.current.editor.config?.steps[0].prompt).toBe("B prompt");
});

it("loads the saved workflow when recovery reads fail without deleting unread recovery data", async () => {
  const config = {
    steps: [],
    merge: { enabled: false, prompt: "saved", agents: [] },
  };
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "get_pipeline_config") return config;
    if (cmd === "get_active_profile") return "saved";
    if (cmd === "list_profiles") return [];
    throw new Error(cmd);
  });
  const read = vi
    .spyOn(window.localStorage, "getItem")
    .mockImplementation(() => {
      throw new DOMException("Denied", "SecurityError");
    });
  const remove = vi.spyOn(window.localStorage, "removeItem");
  const { result, unmount } = renderHook(() => {
    const editor = useWorkflowEditor();
    return { editor, ops: useProfileOperations(editor, null) };
  });
  try {
    await waitFor(() => expect(result.current.ops.loading).toBe(false));
    expect(result.current.ops.loadError).toBeNull();
    expect(result.current.editor.config?.merge.prompt).toBe("saved");
    expect(result.current.editor.recoveryWarning).toContain("Save or export");
    expect(remove).not.toHaveBeenCalled();
  } finally {
    unmount();
    read.mockRestore();
    remove.mockRestore();
  }
});

it("passes the saved workflow to the run setup so a same-mode input survives", async () => {
  localStorage.clear();
  const config = {
    steps: [],
    merge: { enabled: false, prompt: "saved", agents: [] },
    extraction: { method: "", input_mode: "document" },
    orientation_prompt: "",
    parallel_context_template: "",
  };
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "get_pipeline_config") return config;
    if (cmd === "get_active_profile") return "saved";
    if (cmd === "list_profiles") return [];
    if (cmd === "save_pipeline_config") return;
    throw new Error(cmd);
  });
  const changed = vi.fn();
  const { result } = renderHook(() => {
    const editor = useWorkflowEditor();
    return { editor, ops: useProfileOperations(editor, null, changed) };
  });
  await waitFor(() => expect(result.current.ops.loading).toBe(false));
  await act(async () => await result.current.ops.handleSave());
  expect(changed).toHaveBeenCalledTimes(1);
  expect(changed.mock.calls[0][0]?.extraction.input_mode).toBe("document");
  expect(changed.mock.calls[0][0]).toBe(result.current.editor.config);
});

it("clears the saved indicator timer when the editor unmounts", async () => {
  localStorage.clear();
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === "get_pipeline_config")
      return { steps: [], merge: { enabled: false, prompt: "", agents: [] } };
    if (command === "get_active_profile") return "saved";
    if (command === "list_profiles") return [];
    if (command === "save_pipeline_config") return;
    throw new Error(command);
  });
  const { result, unmount } = renderHook(() => {
    const editor = useWorkflowEditor();
    return useProfileOperations(editor, null);
  });
  await waitFor(() => expect(result.current.loading).toBe(false));
  vi.useFakeTimers();
  try {
    await act(async () => await result.current.handleSave());
    expect(result.current.saved).toBe(true);
    expect(vi.getTimerCount()).toBeGreaterThan(0);
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  } finally {
    unmount();
    vi.useRealTimers();
  }
});

it("gives an imported step a unique id the backend accepts", async () => {
  localStorage.clear();
  const { base, taken, id } = stepIds[2];
  const step = (stepId: string) => ({
    id: stepId,
    label: "Imported",
    prompt: "Check",
    enabled: true,
    phase: "parallel",
    tools: [],
    agents: [],
    context: { include: [] },
  });
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "get_pipeline_config")
      return {
        steps: taken.map(step),
        merge: { enabled: false, prompt: "", agents: [] },
        extraction: { method: "" },
        orientation_prompt: "",
        parallel_context_template: "",
      };
    if (cmd === "get_active_profile") return "A";
    if (cmd === "list_profiles") return [];
    if (cmd === "import_item")
      return { type: "step", data: step(base), providerAttempts: 600 };
    throw new Error(cmd);
  });
  const { result } = renderHook(() => {
    const editor = useWorkflowEditor();
    return { editor, ops: useProfileOperations(editor, null) };
  });
  await waitFor(() => expect(result.current.ops.loading).toBe(false));
  await act(async () => await result.current.ops.handleImport());
  expect(mocks.confirm).toHaveBeenCalledWith(
    expect.stringContaining("Most model calls, with retries: 600"),
    expect.anything(),
  );
  expect(result.current.editor.config?.steps.map((item) => item.id)).toEqual([
    ...taken,
    id,
  ]);
});

it("numbers an imported step that has an Auto Review specialist’s id", async () => {
  localStorage.clear();
  const step = {
    id: "instrumental_variables",
    label: "Instrumental Variables",
    prompt: "Check",
    enabled: true,
    phase: "parallel",
    tools: [],
    agents: [],
    context: { include: [] },
  };
  const role = { level: "method", description: "", exclusions: "" };
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "get_pipeline_config")
      return {
        steps: [{ ...step, id: "technical", label: "Technical" }],
        merge: { enabled: false, prompt: "", agents: [] },
        extraction: { method: "" },
        orientation_prompt: "",
        orientation_schema: { "x-pipeline-contract": "auto-review-v2" },
        parallel_context_template: "",
      };
    if (cmd === "get_active_profile") return "A";
    if (cmd === "list_profiles") return [];
    if (cmd === "import_item") return { type: "step", data: step };
    if (cmd === "get_auto_review_catalog")
      return {
        disciplines: [],
        methodFamilies: [
          {
            id: "causal",
            label: "Causal",
            roles: [{ ...role, id: "instrumental_variables", label: "IV" }],
          },
        ],
      };
    throw new Error(cmd);
  });
  const { result } = renderHook(() => {
    const editor = useWorkflowEditor();
    return { editor, ops: useProfileOperations(editor, null) };
  });
  await waitFor(() => expect(result.current.ops.loading).toBe(false));
  await act(async () => await result.current.ops.handleImport());
  expect(result.current.editor.config?.steps.map((item) => item.id)).toEqual([
    "technical",
    "instrumental_variables_2",
  ]);
});

describe("saving while the workflow changes", () => {
  const config = (prompt: string) => ({
    steps: [],
    merge: { enabled: false, prompt, agents: [] },
    extraction: { method: "" },
    orientation_prompt: "",
    parallel_context_template: "",
  });
  const setup = (save: () => Promise<unknown>) => {
    localStorage.clear();
    mocks.notify.mockReset();
    mocks.confirm.mockReset().mockResolvedValue(true);
    mocks.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "get_pipeline_config") return config("A");
      if (cmd === "get_active_profile") return "P";
      if (cmd === "list_profiles") return [];
      if (cmd === "save_pipeline_config") return save();
      if (cmd === "export_profile") return;
      throw new Error(cmd);
    });
    return renderHook(() => {
      const editor = useWorkflowEditor();
      return { editor, ops: useProfileOperations(editor, null) };
    });
  };
  const edit = (result: ReturnType<typeof setup>["result"], prompt: string) =>
    act(() => {
      result.current.editor.setConfig(config(prompt) as never);
      result.current.editor.setDirty(true);
    });

  it("measures undo against the version the save wrote", async () => {
    let finish: () => void = () => undefined;
    const { result } = setup(
      () => new Promise<void>((resolve) => (finish = resolve)),
    );
    await waitFor(() => expect(result.current.ops.loading).toBe(false));
    edit(result, "B");
    let saving: Promise<void> = Promise.resolve();
    act(() => {
      saving = result.current.ops.handleSave();
    });
    edit(result, "C");
    await act(async () => {
      finish();
      await saving;
    });
    expect(result.current.editor.dirty).toBe(true);
    act(() => result.current.editor.history.undo());
    expect(result.current.editor.config?.merge.prompt).toBe("B");
    expect(result.current.editor.dirty).toBe(false);
    act(() => result.current.editor.history.undo());
    expect(result.current.editor.config?.merge.prompt).toBe("A");
    expect(result.current.editor.dirty).toBe(true);
  });

  it("reports only the save failure when saving before export fails", async () => {
    const { result } = setup(() =>
      Promise.reject(new Error("invalid workflow")),
    );
    await waitFor(() => expect(result.current.ops.loading).toBe(false));
    edit(result, "B");
    await act(async () => await result.current.ops.handleExportProfile());
    expect(mocks.notify).toHaveBeenCalledTimes(1);
    expect(mocks.notify).toHaveBeenCalledWith(
      "Couldn’t save the workflow. invalid workflow",
      "error",
    );
    expect(mocks.invoke).not.toHaveBeenCalledWith(
      "export_profile",
      expect.anything(),
    );
  });
});

describe("workflow draft recovery", () => {
  const key = (profile: string) => `pipeline.workflowDraft.${profile}`;
  const config = (prompt: string) => ({
    steps: [],
    merge: { enabled: false, prompt, agents: [] },
    extraction: { method: "" },
    orientation_prompt: "",
    parallel_context_template: "",
  });
  let active = "A";
  const setup = () => {
    active = "A";
    mocks.confirm.mockReset().mockResolvedValue(true);
    mocks.invoke.mockImplementation(
      async (cmd: string, args?: { id: string }) => {
        if (cmd === "get_pipeline_config") return config(`${active} saved`);
        if (cmd === "get_active_profile") return active;
        if (cmd === "list_profiles") return [];
        // The designer opens a workflow without making it New review's.
        if (cmd === "get_profile_config") {
          if (args?.id === "broken") throw new Error("refused");
          return config(`${args!.id} saved`);
        }
        throw new Error(cmd);
      },
    );
    return renderHook(() => {
      const editor = useWorkflowEditor();
      const ops = useProfileOperations(editor, null);
      useWorkflowShortcuts(editor, ops);
      return { editor, ops };
    });
  };
  const dirty = (result: ReturnType<typeof setup>["result"]) =>
    act(() => {
      result.current.editor.setConfig(config("A edited") as never);
      result.current.editor.setDirty(true);
    });

  beforeEach(() => localStorage.clear());

  it.each(["read", "recovery"])(
    "keeps edits made during the destination %s and blocks shortcuts",
    async (stage) => {
      const { result, unmount } = setup();
      await waitFor(() => expect(result.current.ops.loading).toBe(false));
      let release!: () => void;
      const pending = new Promise<void>((resolve) => (release = resolve));
      if (stage === "read")
        mocks.invoke.mockImplementationOnce(() =>
          pending.then(() => config("B saved")),
        );
      else {
        localStorage.setItem(key("B"), JSON.stringify(config("B unsaved")));
        mocks.confirm.mockImplementationOnce(() => pending.then(() => true));
      }
      let switching!: Promise<void>;
      await act(async () => {
        switching = result.current.ops.handleSwitchProfile("B");
      });
      expect(result.current.ops.profileMutationPending).toBe(true);
      dirty(result);
      act(() => {
        for (const key of ["s", "z"])
          window.dispatchEvent(
            new KeyboardEvent("keydown", { key, metaKey: true }),
          );
      });
      expect(result.current.editor.config?.merge.prompt).toBe("A edited");
      expect(result.current.ops.saving).toBe(false);
      await act(async () => {
        release();
        await switching;
      });
      expect(result.current.editor.activeProfile).toBe("A");
      expect(localStorage.getItem(key("A"))).toContain("A edited");
      unmount();
      const next = setup();
      await waitFor(() => expect(next.result.current.ops.loading).toBe(false));
      expect(next.result.current.editor.config?.merge.prompt).toBe("A edited");
    },
  );

  it("does not offer edits discarded by switching, on the next visit", async () => {
    const first = setup();
    await waitFor(() => expect(first.result.current.ops.loading).toBe(false));
    dirty(first.result);
    expect(localStorage.getItem(key("A"))).toContain("A edited");
    await act(() => first.result.current.ops.handleSwitchProfile("B"));
    expect(localStorage.getItem(key("A"))).toBeNull();
    first.unmount();

    const second = setup();
    await waitFor(() => expect(second.result.current.ops.loading).toBe(false));
    expect(mocks.confirm).not.toHaveBeenCalled();
    expect(second.result.current.editor.config?.merge.prompt).toBe("A saved");
    expect(
      mocks.invoke.mock.calls.some(([command]) => command === "switch_profile"),
    ).toBe(false);
  });

  it("keeps the recovery copy when the switch fails", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.ops.loading).toBe(false));
    dirty(result);
    await act(() => result.current.ops.handleSwitchProfile("broken"));
    expect(localStorage.getItem(key("A"))).toContain("A edited");
  });

  it("offers a stored draft on switching to its workflow", async () => {
    localStorage.setItem(key("B"), JSON.stringify(config("B crash draft")));
    const { result } = setup();
    await waitFor(() => expect(result.current.ops.loading).toBe(false));
    await act(() => result.current.ops.handleSwitchProfile("B"));
    expect(mocks.confirm).toHaveBeenCalledWith(
      expect.stringContaining("your last edits"),
      expect.objectContaining({ confirmLabel: "Restore draft" }),
    );
    expect(result.current.editor.activeProfile).toBe("B");
    expect(result.current.editor.config?.merge.prompt).toBe("B crash draft");
    expect(result.current.editor.dirty).toBe(true);
    expect(localStorage.getItem(key("B"))).toContain("B crash draft");
  });

  it("removes a declined draft only after asking", async () => {
    localStorage.setItem(key("B"), JSON.stringify(config("B crash draft")));
    const { result } = setup();
    await waitFor(() => expect(result.current.ops.loading).toBe(false));
    let answer: (value: boolean) => void = () => undefined;
    mocks.confirm.mockImplementationOnce(
      () => new Promise((resolve) => (answer = resolve)),
    );
    const switching = result.current.ops.handleSwitchProfile("B");
    await waitFor(() => expect(mocks.confirm).toHaveBeenCalled());
    expect(localStorage.getItem(key("B"))).toContain("B crash draft");
    await act(async () => {
      answer(false);
      await switching;
    });
    expect(result.current.editor.config?.merge.prompt).toBe("B saved");
    expect(localStorage.getItem(key("B"))).toBeNull();
  });
});

describe("Use for a new review", () => {
  it("makes the open workflow New review’s only when asked", async () => {
    localStorage.clear();
    const config = {
      steps: [],
      merge: { enabled: false, prompt: "", agents: [] },
      extraction: { method: "" },
      orientation_prompt: "",
      parallel_context_template: "",
    };
    mocks.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "get_pipeline_config") return config;
      if (cmd === "get_profile_config") return config;
      if (cmd === "get_active_profile") return "A";
      if (cmd === "list_profiles") return [];
      if (cmd === "switch_profile") return config;
      throw new Error(cmd);
    });
    const changed = vi.fn();
    const { result } = renderHook(() => {
      const editor = useWorkflowEditor();
      return { editor, ops: useProfileOperations(editor, null, changed) };
    });
    await waitFor(() => expect(result.current.ops.loading).toBe(false));
    expect(result.current.ops.reviewProfile).toBe("A");
    await act(() => result.current.ops.handleSwitchProfile("B"));
    expect(result.current.editor.activeProfile).toBe("B");
    expect(result.current.ops.reviewProfile).toBe("A");
    expect(changed).not.toHaveBeenCalled();
    await act(() => result.current.ops.handleUseForReview());
    expect(mocks.invoke).toHaveBeenCalledWith("switch_profile", { id: "B" });
    expect(result.current.ops.reviewProfile).toBe("B");
    expect(changed).toHaveBeenCalledWith(config);
  });
});
