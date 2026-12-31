import { act, renderHook } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { useReviewSetup } from "./useReviewSetup";
import { useReviewLaunch } from "./useReviewLaunch";
import type { PipelineConfig } from "../../lib/workflowTypes";
import type { RunModelOverrides } from "../../lib/reviewModelTypes";
import { settingsClient } from "../../lib/settingsClient";
import { router } from "../../lib/router";
import { notify } from "../../components/DialogService";

const client = vi.hoisted(() => ({
  runSetup: vi.fn(),
  executionPlan: vi.fn(),
  pipelineConfig: vi.fn(),
  switchProfile: vi.fn(),
  profileConfig: vi.fn(),
  reviewProject: vi.fn(),
  inputFiles: vi.fn(),
}));
vi.mock("../../lib/appClient", () => ({ appClient: client }));
vi.mock("../../lib/settingsClient", () => ({
  settingsClient: {
    load: vi.fn(async () => ({
      settings: {
        preferred_provider: "claude",
        default_model: "primary-model",
        default_effort: "high",
      },
    })),
  },
}));
vi.mock("../../lib/workflowProfileClient", () => ({
  workflowProfileClient: {
    config: client.pipelineConfig,
    switch: client.switchProfile,
    profileConfig: client.profileConfig,
  },
}));
vi.mock("../../lib/workbench/releaseClient", () => ({
  releaseClient: { reviewProject: client.reviewProject },
}));
vi.mock("../../components/DialogService", () => ({ notify: vi.fn() }));
vi.mock("../../lib/router", () => ({
  router: {
    route: { page: "main" },
    navigate: vi.fn(async () => true),
    apply: vi.fn(),
  },
}));
vi.mock("./rerunRequirements", () => ({ confirmRerunRequirements: vi.fn() }));

const queue = {
  enqueue: vi.fn(),
  enqueueBatch: vi.fn(),
  enqueueRerun: vi.fn(),
};
const navigation = { setPage: vi.fn(), clearHistorySourceSelection: vi.fn() };
const config = {
  steps: [],
  merge: { enabled: false, agents: [], prompt: "" },
} as unknown as PipelineConfig;
const selection = {
  paths: ["/paper.pdf"],
  interpretation: "document" as const,
  selectionKind: "file" as const,
};

beforeEach(() => {
  vi.clearAllMocks();
  client.runSetup.mockResolvedValue({
    profileId: "paper",
    profileConfigSnapshotId: "config",
    inputMode: "document",
    variables: [],
    inputSlots: [],
  });
  client.pipelineConfig.mockResolvedValue(config);
  client.executionPlan.mockResolvedValue({
    readiness: { ready: true, deps: [] },
    stages: [],
    parallelAgents: [],
    profileSnapshotId: "prepared",
    profileConfigSnapshotId: "config",
  });
  queue.enqueue.mockResolvedValue({ key: "queued" });
  queue.enqueueBatch.mockResolvedValue([
    { key: "batch-a" },
    { key: "batch-b" },
  ]);
});

async function setupReview() {
  const hook = renderHook(() => {
    const setup = useReviewSetup();
    return { setup, launch: useReviewLaunch(setup, queue, navigation) };
  });
  await act(async () => {
    await hook.result.current.setup.loadRunSetup();
  });
  act(() => {
    hook.result.current.setup.setPaperPath("/paper.pdf");
    hook.result.current.setup.setInputSelection(selection);
    hook.result.current.setup.setAuthorNote("  Model\r\n{var:literal}  ");
  });
  return hook;
}

it("starts the normalized note that Review details showed", async () => {
  const { result } = await setupReview();
  await act(async () => {
    await result.current.launch.handleStart();
  });
  expect(client.executionPlan).toHaveBeenLastCalledWith(
    expect.objectContaining({ authorNote: "Model\n{var:literal}" }),
  );
  // The plan was not shown before, so Review details opens to confirm it.
  expect(result.current.launch.summary.confirming).toBe(true);
  expect(queue.enqueue).not.toHaveBeenCalled();
  await act(async () => {
    await result.current.launch.startPreparedLaunch();
  });
  expect(queue.enqueue).toHaveBeenCalledWith(
    expect.objectContaining({
      authorNote: "Model\n{var:literal}",
      expectedProfileSnapshotId: "prepared",
    }),
  );
});

it("excludes attached references when discovering papers in a batch folder", async () => {
  const { result } = await setupReview();
  const attachments = ["/papers/appendix.pdf"];
  client.inputFiles.mockResolvedValueOnce(["/papers/a.pdf", "/papers/b.pdf"]);
  act(() => {
    result.current.setup.setInputSelection({
      paths: ["/papers"],
      interpretation: "batch",
      selectionKind: "folder",
    });
    result.current.setup.setAttachments(attachments);
  });
  await act(async () => {
    await result.current.launch.handleStart();
  });
  expect(client.inputFiles).toHaveBeenCalledWith("/papers", attachments);
  expect(
    client.executionPlan.mock.calls.map(([plan]) => plan.paperPath),
  ).toEqual(["/papers/a.pdf", "/papers/b.pdf"]);
});

it.each([false, true])(
  "shares optional documents across planning and launch (batch=%s)",
  async (batch) => {
    const { result } = await setupReview();
    const attachments = ["/supplement.pdf", "/scripts"];
    act(() => {
      if (batch)
        result.current.setup.setInputSelection({
          paths: ["/a.pdf", "/b.pdf"],
          interpretation: "batch",
          selectionKind: "file",
        });
      result.current.setup.setAttachments(attachments);
    });
    await act(async () => {
      await result.current.launch.handleStart();
    });
    expect(client.executionPlan).toHaveBeenCalledTimes(batch ? 2 : 1);
    for (const [request] of client.executionPlan.mock.calls) {
      expect(request.attachments).toEqual(attachments);
      expect(request.extraInputs).toBeNull();
    }
    expect(
      result.current.launch.summary.prepared?.snapshot.attachments,
    ).toEqual(attachments);
    await act(async () => {
      await result.current.launch.startPreparedLaunch();
    });
    expect(batch ? queue.enqueueBatch : queue.enqueue).toHaveBeenCalledWith(
      expect.objectContaining({ attachments }),
    );
    await act(async () => {
      await result.current.launch.handleNewRun();
    });
    expect(result.current.setup.attachments).toEqual([]);
  },
);

it("invalidates a quiet estimate when a reference is removed", async () => {
  const { result } = await setupReview();
  act(() => result.current.setup.setAttachments(["/notes.md"]));
  await act(async () => result.current.launch.summary.onEstimate());
  expect(result.current.launch.summary.prepared?.snapshot.attachments).toEqual([
    "/notes.md",
  ]);
  act(() => result.current.setup.setAttachments([]));
  expect(result.current.launch.summary.prepared).toBeNull();
  await act(async () => {
    await result.current.launch.startPreparedLaunch();
  });
  expect(queue.enqueue).not.toHaveBeenCalled();
  expect(client.executionPlan.mock.lastCall?.[0]).not.toHaveProperty(
    "attachments",
  );
});

it("prepares again instead of starting a plan the draft no longer matches", async () => {
  const { result } = await setupReview();
  await act(async () => {
    await result.current.launch.handleStart();
  });
  act(() => result.current.setup.setAuthorNote("Next draft"));
  expect(result.current.launch.summary.prepared).toBeNull();
  await act(async () => {
    await result.current.launch.startPreparedLaunch();
  });
  expect(queue.enqueue).not.toHaveBeenCalled();
  expect(client.executionPlan).toHaveBeenLastCalledWith(
    expect.objectContaining({ authorNote: "Next draft" }),
  );
});

it.each([false, true])(
  "binds and freezes the primary-only default before the inspector loads (batch=%s)",
  async (batch) => {
    const { result } = await setupReview();
    if (batch)
      act(() =>
        result.current.setup.setInputSelection({
          paths: ["/a.pdf", "/b.pdf"],
          interpretation: "batch",
          selectionKind: "file",
        }),
      );
    act(() =>
      result.current.setup.setParallelOverrides({
        agents: [],
        model_overrides: {},
        effort_overrides: {},
        extraction_method: "pdftotext",
      }),
    );
    await act(async () => {
      await result.current.launch.handleStart();
    });
    const expected = {
      review: { provider: "claude", model: "primary-model", effort: "high" },
      agents: [],
      model_overrides: {},
      effort_overrides: {},
      clear_settings_exceptions: true,
      override_workflow_pins: true,
      extraction_method: "pdftotext",
    };
    expect(client.executionPlan).toHaveBeenLastCalledWith(
      expect.objectContaining({ runParallelOverrides: expected }),
    );
    await act(async () => {
      await result.current.launch.startPreparedLaunch();
    });
    expect(batch ? queue.enqueueBatch : queue.enqueue).toHaveBeenCalledWith(
      expect.objectContaining({ runParallelOverrides: expected }),
    );
  },
);

it.each([
  { batch: false, legacy: false },
  { batch: true, legacy: false },
  { batch: false, legacy: true },
  { batch: true, legacy: true },
])(
  "drops obsolete combining choices before preview and launch ($batch, $legacy)",
  async ({ batch, legacy }) => {
    const { result } = await setupReview();
    const team: RunModelOverrides = {
      review: { provider: "codex", model: "chosen-primary", effort: "max" },
      agents: ["codex", "claude"],
      model_overrides: { "claude:cli": { mode: "pinned", model: "reviewer" } },
      effort_overrides: { "claude:cli": "high" },
      clear_settings_exceptions: true,
      override_workflow_pins: true,
      extraction_method: "pdftotext",
    };
    act(() => {
      if (batch)
        result.current.setup.setInputSelection({
          paths: ["/a.pdf", "/b.pdf"],
          interpretation: "batch",
          selectionKind: "file",
        });
      result.current.setup.setParallelOverrides({
        ...(legacy
          ? {
              agents: [],
              model_overrides: {},
              effort_overrides: {},
              extraction_method: "pdftotext" as const,
            }
          : team),
        merge_agent: "antigravity",
        merge_model_overrides: {
          "antigravity:cli": { mode: "pinned", model: "old-combiner" },
        },
        merge_effort_overrides: { "antigravity:cli": "high" },
      });
    });
    await act(async () => {
      await result.current.launch.handleStart();
    });
    const expected = legacy
      ? {
          ...team,
          review: {
            provider: "claude",
            model: "primary-model",
            effort: "high",
          },
          agents: [],
          model_overrides: {},
          effort_overrides: {},
        }
      : team;
    expect(client.executionPlan).toHaveBeenLastCalledWith(
      expect.objectContaining({ runParallelOverrides: expected }),
    );
    expect(result.current.launch.summary.prepared?.parallelOverrides).toEqual(
      expected,
    );
    await act(async () => {
      await result.current.launch.startPreparedLaunch();
    });
    expect(batch ? queue.enqueueBatch : queue.enqueue).toHaveBeenCalledWith(
      expect.objectContaining({ runParallelOverrides: expected }),
    );
  },
);

it("does not fall back to workflow models when primary defaults cannot be loaded", async () => {
  const { result } = await setupReview();
  vi.mocked(settingsClient.load).mockRejectedValueOnce(
    new Error("Settings unavailable"),
  );
  await act(async () => {
    await result.current.launch.handleStart();
  });
  expect(client.executionPlan).not.toHaveBeenCalled();
  expect(result.current.launch.summary.prepared).toBeNull();
  expect(result.current.launch.launchError).toContain("Settings unavailable");
});

it("rebuilds an edited preview while retaining entered workflow options", async () => {
  const { result } = await setupReview();
  act(() => result.current.setup.setAttachments(["/code"]));
  client.runSetup.mockResolvedValue({
    profileId: "paper",
    profileConfigSnapshotId: "config",
    inputMode: "document",
    variables: [{ key: "audience" }],
    inputSlots: [{ key: "rubric" }],
  });
  await act(async () => {
    await result.current.launch.handleStart();
  });
  const pending = result.current.setup.pendingRun!;
  await act(async () => {
    await result.current.launch.launch(
      pending,
      { audience: "economists" },
      { rubric: "/guide.pdf" },
    );
  });
  act(() => result.current.launch.summary.onEditAuthorNote());
  expect(result.current.launch.summary.detailsOpen).toBe(false);
  expect(result.current.setup.authorNoteFocusKey).toBe(1);
  act(() => result.current.setup.setAuthorNote("Focus on assumptions"));
  await act(async () => {
    await result.current.launch.handleStart();
  });
  expect(client.executionPlan).toHaveBeenLastCalledWith(
    expect.objectContaining({
      authorNote: "Focus on assumptions",
      variables: { audience: "economists" },
      extraInputs: { rubric: "/guide.pdf" },
      attachments: ["/code"],
    }),
  );
});

it("copies the note and preview fingerprint into a batch and resets for New review", async () => {
  const { result } = await setupReview();
  act(() =>
    result.current.setup.setInputSelection({
      paths: ["/a.pdf", "/b.pdf"],
      interpretation: "batch",
      selectionKind: "file",
    }),
  );
  await act(async () => {
    await result.current.launch.handleStart();
  });
  await act(async () => {
    await result.current.launch.startPreparedLaunch();
  });
  expect(queue.enqueueBatch).toHaveBeenCalledWith(
    expect.objectContaining({
      authorNote: "Model\n{var:literal}",
      paths: ["/a.pdf", "/b.pdf"],
      expectedProfileSnapshotId: "prepared",
    }),
  );
  const { router } = await import("../../lib/router");
  expect(router.apply).toHaveBeenCalledWith({ page: "batch" });
  expect(
    JSON.parse(localStorage.getItem("pipeline.review.latestBatch")!),
  ).toMatchObject({ keys: ["batch-a", "batch-b"] });
  await act(async () => {
    await result.current.launch.handleNewRun();
  });
  expect(result.current.setup.authorNote).toBe("");
});

it("opens the batch returned by the queue, even with another batch still running", async () => {
  const { result } = await setupReview();
  queue.enqueueBatch.mockResolvedValueOnce([
    { key: "a", batchId: "latest" },
    { key: "b", batchId: "latest" },
  ]);
  act(() =>
    result.current.setup.setInputSelection({
      paths: ["/a.pdf", "/b.pdf"],
      interpretation: "batch",
      selectionKind: "file",
    }),
  );
  await act(async () => {
    await result.current.launch.handleStart();
  });
  await act(async () => {
    await result.current.launch.startPreparedLaunch();
  });
  expect(router.apply).toHaveBeenCalledWith({
    page: "batch",
    batchId: "latest",
  });
});

it("retains a note after a queue failure, and blocks overlong drafts", async () => {
  const { result } = await setupReview();
  queue.enqueue.mockRejectedValueOnce(new Error("Queue unavailable"));
  await act(async () => {
    await result.current.launch.handleStart();
  });
  await act(async () => {
    await result.current.launch.startPreparedLaunch();
  });
  expect(result.current.setup.authorNote).toContain("Model");
  expect(result.current.launch.launchError).toContain("Queue unavailable");
  client.executionPlan.mockClear();
  act(() => result.current.setup.setAuthorNote("x".repeat(4001)));
  await act(async () => {
    await result.current.launch.handleStart();
  });
  expect(client.executionPlan).not.toHaveBeenCalled();
});

it("keeps a Workspace handoff’s identity through review preview and queuing", async () => {
  const { result } = await setupReview();
  act(() => result.current.setup.setAttachments(["/previous.pdf"]));
  await act(async () => {
    await result.current.launch.handleWorkspaceReviewHandoff({
      version: 1,
      id: "review_handoff_a",
      workspaceId: "project",
      sessionId: null,
      paperId: "paper",
      revisionId: "revision",
      contentHash: "hash",
      mediaKind: "tex",
      stagedPath: "/workspace/handoffs/review_handoff_a/hash.tex",
      inputInterpretation: "document",
      metadata: {},
      externalReference: null,
      createdAt: "now",
      linkedAt: null,
    });
  });
  await act(async () => {
    await result.current.launch.startPreparedLaunch();
  });
  expect(queue.enqueue).toHaveBeenCalledWith(
    expect.objectContaining({
      paperPath: "/workspace/handoffs/review_handoff_a/hash.tex",
      reviewHandoffId: "review_handoff_a",
    }),
  );
  expect(queue.enqueue.mock.lastCall?.[0]).not.toHaveProperty("attachments");
  expect(result.current.setup.attachments).toEqual([]);
});

it("leaves the review setup alone when the page cannot be left", async () => {
  const { router } = await import("../../lib/router");
  const { result } = await setupReview();
  vi.mocked(router.navigate).mockResolvedValueOnce(false);
  await act(async () => {
    await result.current.launch.handleWorkspaceReviewHandoff({
      version: 1,
      id: "handoff",
      workspaceId: "ws",
      sessionId: null,
      paperId: "doc",
      revisionId: "rev",
      contentHash: "hash",
      mediaKind: "pdf",
      stagedPath: "/deck.pdf",
      inputInterpretation: "document",
      metadata: { documentType: "slides" },
      externalReference: null,
      createdAt: "now",
      linkedAt: null,
    });
  });
  expect(router.navigate).toHaveBeenCalledWith({ page: "main" });
  expect(result.current.setup.paperPath).toBe("/paper.pdf");
  expect(result.current.setup.inputSelection).toEqual(selection);
  expect(client.switchProfile).not.toHaveBeenCalled();
  expect(result.current.setup.pendingRun).toBeNull();
});

it("uses Slide Review for a slide document and Paper Review for a paper", async () => {
  const { result } = await setupReview();
  for (const [type, profile] of [
    ["slides", "slide-review"],
    ["paper", "auto-paper-review"],
  ]) {
    await act(async () => {
      await result.current.launch.handleWorkspaceReviewHandoff({
        version: 1,
        id: "handoff",
        workspaceId: "ws",
        sessionId: null,
        paperId: "doc",
        revisionId: "rev",
        contentHash: "hash",
        mediaKind: "pdf",
        stagedPath: "/deck.pdf",
        inputInterpretation: "document",
        metadata: { documentType: type },
        externalReference: null,
        createdAt: "now",
        linkedAt: null,
      });
    });
    expect(client.switchProfile).toHaveBeenLastCalledWith({ id: profile });
  }
});

it.each([false, true])(
  "clears a previous secret when the workflow changes (masked %s)",
  async (secret) => {
    const { result } = await setupReview();
    client.executionPlan.mockRejectedValueOnce(Error("changed"));
    client.runSetup.mockResolvedValueOnce({
      profileId: "paper",
      profileConfigSnapshotId: "updated",
      inputMode: "document",
      variables: [{ key: "x", kind: "text", secret }],
      inputSlots: [],
    });
    await act(async () =>
      result.current.launch.launch(
        {
          profileId: "paper",
          profileConfigSnapshotId: "config",
          inputMode: "document",
          variables: [{ key: "x", kind: "text", secret: true }],
          inputSlots: [],
          paperPath: "/paper.pdf",
          inputSelection: selection,
        },
        { x: "synthetic" },
      ),
    );
    expect(
      result.current.launch.launchRetry?.snapshot.profileConfigSnapshotId,
    ).toBe("updated");
    expect(result.current.launch.launchRetry?.values.x).toBeUndefined();
  },
);

it("estimates one document quietly and starts that plan from the bar", async () => {
  const { result } = await setupReview();
  expect(result.current.launch.summary.estimateKey).not.toBeNull();
  await act(async () => {
    result.current.launch.summary.onEstimate();
  });
  expect(client.executionPlan).toHaveBeenCalledTimes(1);
  expect(result.current.launch.summary.prepared).not.toBeNull();
  expect(result.current.launch.summary.detailsOpen).toBe(false);
  expect(result.current.launch.preparingRun).toBe(false);
  await act(async () => {
    await result.current.launch.handleStart();
  });
  expect(client.executionPlan).toHaveBeenCalledTimes(1);
  expect(queue.enqueue).toHaveBeenCalledWith(
    expect.objectContaining({ expectedProfileSnapshotId: "prepared" }),
  );
});

it("asks for confirmation in Review details when the estimate exceeds a limit", async () => {
  client.executionPlan.mockResolvedValue({
    readiness: { ready: true, deps: [] },
    stages: [],
    parallelAgents: [],
    profileSnapshotId: "prepared",
    profileConfigSnapshotId: "config",
    usageEstimate: {
      callsLow: 30,
      callsHigh: 40,
      inputTokensLow: 1,
      inputTokensHigh: 2,
      cachedInputTokensLow: 0,
      cachedInputTokensHigh: 0,
      outputTokensLow: 1,
      outputTokensHigh: 2,
      unpricedCalls: 0,
      subscriptionCallsHigh: 0,
      maxCalls: 20,
      exceedsCallLimit: true,
      exceedsCostLimit: false,
    },
  });
  const { result } = await setupReview();
  await act(async () => {
    result.current.launch.summary.onEstimate();
  });
  await act(async () => {
    await result.current.launch.handleStart();
  });
  expect(queue.enqueue).not.toHaveBeenCalled();
  expect(result.current.launch.summary.confirming).toBe(true);
  expect(result.current.launch.summary.confirmReasons[0]).toMatch(
    /may exceed your limit/,
  );
  await act(async () => {
    await result.current.launch.handleStart();
  });
  expect(queue.enqueue).toHaveBeenCalled();
});

it("reports a connection that stops the estimate without opening a dialog", async () => {
  client.executionPlan.mockResolvedValue({
    readiness: { ready: false, deps: [] },
    stages: [],
  });
  const { result } = await setupReview();
  await act(async () => {
    result.current.launch.summary.onEstimate();
  });
  expect(result.current.launch.summary.estimate?.status).toBe("blocked");
  expect(result.current.setup.showDeps).toBe(false);
  act(() => result.current.launch.summary.onShowReadiness());
  expect(result.current.setup.showDeps).toBe(true);
  expect(result.current.setup.depsScope).toBe("review");
});

it("leaves a batch to be prepared on Start", async () => {
  const { result } = await setupReview();
  act(() =>
    result.current.setup.setInputSelection({
      paths: ["/a.pdf", "/b.pdf"],
      interpretation: "batch",
      selectionKind: "file",
    }),
  );
  expect(result.current.launch.summary.estimateKey).toBeNull();
});

const left = {
  key: "run-1",
  title: "draft.pdf",
  inputPath: "/papers/draft.pdf",
  inputInterpretation: "document",
  profileId: "slide-review",
  profileName: "Slide Review",
  queuedAt: 1,
  runId: null,
  inputMissing: false,
};

const opens = (input_mode: string) => {
  const opened = { ...config, extraction: { input_mode } };
  client.profileConfig.mockResolvedValue(opened);
  client.switchProfile.mockResolvedValue(opened);
};

it("sets a review that never started up again without starting it", async () => {
  const { result } = await setupReview();
  opens("document");
  client.reviewProject.mockResolvedValue("project-1");
  await act(async () => {
    expect(
      await result.current.launch.setUpAgain([
        { ...left, reviewHandoffId: "handoff-1" },
      ]),
    ).toBe(true);
  });
  expect(client.switchProfile).toHaveBeenCalledWith({ id: "slide-review" });
  expect(result.current.setup.paperPath).toBe("/papers/draft.pdf");
  expect(result.current.setup.inputSelection).toEqual({
    reviewHandoffId: "handoff-1",
    paths: ["/papers/draft.pdf"],
    interpretation: "document",
    selectionKind: "file",
  });
  expect(result.current.setup.authorNote).toBe("");
  expect(queue.enqueue).not.toHaveBeenCalled();
  expect(notify).not.toHaveBeenCalled();
});

it("sets the documents of one workflow up together", async () => {
  const { result } = await setupReview();
  opens("document");
  await act(async () => {
    await result.current.launch.setUpAgain([
      left,
      { ...left, key: "run-2", inputPath: "/papers/other.pdf" },
      { ...left, key: "run-3" },
    ]);
  });
  expect(result.current.setup.inputSelection).toEqual({
    paths: ["/papers/draft.pdf", "/papers/other.pdf"],
    interpretation: "batch",
    selectionKind: "file",
  });
});

it("sets a review up without a project link that is gone, and says so", async () => {
  const { result } = await setupReview();
  opens("document");
  client.reviewProject.mockResolvedValue(null);
  await act(async () => {
    expect(
      await result.current.launch.setUpAgain([
        { ...left, reviewHandoffId: "handoff-1" },
      ]),
    ).toBe(true);
  });
  expect(result.current.setup.inputSelection).not.toHaveProperty(
    "reviewHandoffId",
  );
  expect(notify).toHaveBeenCalledExactlyOnceWith(
    expect.stringContaining("project is gone"),
    "info",
  );
});

it("keeps New review as it was, and says why, when the workflow is gone or takes another input", async () => {
  const { result } = await setupReview();
  const attempt = async () =>
    act(async () => {
      expect(await result.current.launch.setUpAgain([left])).toBe(false);
    });
  client.profileConfig.mockRejectedValueOnce(new Error("Profile not found"));
  await attempt();
  expect(notify).toHaveBeenLastCalledWith(
    "Couldn’t set up draft.pdf again. The workflow Slide Review can’t be opened. It may have been deleted.",
    "error",
  );
  opens("folder");
  await attempt();
  expect(notify).toHaveBeenLastCalledWith(
    "Couldn’t set up draft.pdf again. Slide Review now takes a folder.",
    "error",
  );
  expect(client.switchProfile).not.toHaveBeenCalled();
  expect(result.current.setup.paperPath).toBe("/paper.pdf");
});

it("changes nothing when the open page refuses to close", async () => {
  const { result } = await setupReview();
  opens("document");
  vi.mocked(router.navigate).mockResolvedValueOnce(false);
  await act(async () => {
    expect(await result.current.launch.setUpAgain([left])).toBe(false);
  });
  expect(client.switchProfile).not.toHaveBeenCalled();
  expect(result.current.setup.paperPath).toBe("/paper.pdf");
});

it("counts a filled New review as unstarted until it is started", async () => {
  const { result } = await setupReview();
  const unstarted = () => result.current.launch.hasUnstartedReview();
  expect(unstarted()).toBe(true);
  await act(async () => {
    await result.current.launch.handleStart();
  });
  await act(async () => {
    await result.current.launch.startPreparedLaunch();
  });
  expect(queue.enqueue).toHaveBeenCalledOnce();
  // The page still holds the document it started.
  expect(result.current.setup.paperPath).toBe("/paper.pdf");
  expect(unstarted()).toBe(false);
  act(() => result.current.setup.setAuthorNote("Check the instruments."));
  expect(unstarted()).toBe(true);
  await act(async () => {
    await result.current.launch.handleNewRun();
  });
  expect(unstarted()).toBe(false);
  // The same document again is a new review to set up.
  act(() => result.current.setup.setInputSelection(selection));
  expect(unstarted()).toBe(true);
});
