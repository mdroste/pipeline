// Development-only geometry fixture. All IPC is replaced before mounting; no
// native runtime, credentials, files, commands, or model calls are used.
import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import WorkspacePage from "../src/components/WorkspacePage";
import { workspaceClient } from "../src/lib/workbench/workspaceClient";
import { conversationClient } from "../src/lib/workbench/conversationClient";
import { harnessClient } from "../src/lib/workbench/harnessClient";
import { researchClient } from "../src/lib/workbench/researchClient";
import { executionClient } from "../src/lib/workbench/executionClient";
import { recipeClient } from "../src/lib/workbench/recipeClient";
import { releaseClient } from "../src/lib/workbench/releaseClient";
import { runtimeClient } from "../src/lib/workbench/runtimeClient";
import { projectClient } from "../src/lib/projectClient";
import { deskClient } from "../src/lib/deskClient";
import { programClient } from "../src/lib/programClient";
import type {
  ConversationSnapshot,
  Workspace,
} from "../src/lib/workbench/sessionTypes";
import "../src/App.css";

const now = "2026-09-08T12:00:00Z";
const workspace: Workspace = {
  id: "layout-fixture",
  name: "Production networks",
  root: null,
  rootIdentity: null,
  revision: 1,
  settingsRevision: 1,
  archivedAt: null,
  missingRootAt: null,
  createdAt: now,
  updatedAt: now,
};
let snapshot: ConversationSnapshot = {
  workspace,
  sequence: 1,
  activeBinding: null,
  session: {
    id: "layout-conversation",
    title: "Aggregation assumptions and the role of network propagation",
    workspaceId: workspace.id,
    paperId: null,
    presetId: "research",
    overrides: {},
    draft: "",
    revision: 1,
    archivedAt: null,
    createdAt: now,
    updatedAt: now,
  },
  turns: [],
  items: [
    {
      id: "layout-message",
      turnId: null,
      providerItemId: "example",
      itemKind: "agentMessage",
      payload: {
        text: "Open a project tool alongside this conversation. Your draft stays here when you change destinations.\n\nUse the **gear beside your message** to adjust the assistant. Find any project tool from the workspace bar, or press Command/Ctrl K.",
      },
      isFinal: true,
      createdAt: now,
      updatedAt: now,
    },
  ],
};
// `?second` shows a conversation that has used its second model.
if (new URLSearchParams(location.search).has("second")) {
  const message = (
    id: string,
    turnId: string,
    itemKind: string,
    text: string,
    runtime?: string,
  ) => ({
    id,
    turnId,
    providerItemId: id,
    itemKind,
    payload: { text, ...(runtime ? { runtime } : {}) },
    isFinal: true,
    createdAt: now,
    updatedAt: now,
  });
  const turn = (id: string, clientSubmissionId: string) => ({
    id,
    bindingId: "layout-binding",
    clientSubmissionId,
    providerTurnId: id,
    state: "completed",
    error: null,
    createdAt: now,
    updatedAt: now,
    terminalAt: now,
  });
  snapshot = {
    ...snapshot,
    session: {
      ...snapshot.session,
      overrides: {
        secondModel: {
          runtime: "claude",
          model: "claude-opus",
          effort: "high",
        },
      },
    },
    turns: [
      turn("t3", "second-reply-1"),
      turn("t2", "second-opinion-1"),
      turn("t1", "submission-1"),
    ],
    items: [
      message(
        "q1",
        "t1",
        "userMessage",
        "Should the standard errors in Table 3 be clustered by firm?",
      ),
      message(
        "a1",
        "t1",
        "agentMessage",
        "Yes. The treatment varies at the firm level, so cluster by firm. With 412 firms the usual asymptotics apply.",
      ),
      message(
        "r1",
        "t2",
        "userMessage",
        "Second opinion on the answer above.",
        "claude",
      ),
      message(
        "o1",
        "t2",
        "agentMessage",
        "Holds with one correction.\n\n1. Treatment is assigned by firm (`analysis/assign.do`, line 41): confirmed.\n2. The panel is 412 firms over 9 years and shocks are common within a year, so two-way clustering by firm and year is the safer default: correction.\n\nNot checked: whether Table 4 uses the same sample.",
        "claude",
      ),
      message(
        "q2",
        "t3",
        "userMessage",
        "Would nine year clusters be enough for two-way clustering?",
        "claude",
      ),
      message(
        "a2",
        "t3",
        "agentMessage",
        "Nine is few. Report firm-clustered errors as the main specification and a wild cluster bootstrap by year as a check.",
        "claude",
      ),
    ],
  };
}
const modules = [
  {
    id: "paper_context",
    name: "Paper context",
    description: "Read the selected document.",
    kind: "context_provider",
  },
  {
    id: "paper_tools",
    name: "Paper tools",
    description: "Search project papers.",
    kind: "tool",
  },
];
const preset = {
  id: "research",
  workspaceId: null,
  name: "Research",
  description: "Work with project papers and notes.",
  instructions: "Preserve substantive claims and equations.",
  modules: ["paper_context", "paper_tools"],
  builtIn: true,
  sourcePresetId: null,
  revision: 1,
};
const catalog = {
  schemaVersion: 1,
  toolCatalogVersion: 4,
  presets: [preset],
  modules,
};
const home = {
  settings: {
    id: "home",
    workspaceId: workspace.id,
    kind: "home",
    revision: 1,
    updatedAt: now,
    body: {
      manuscriptRevisionId: null,
      baselineExecutionId: null,
      briefNoteIds: [],
      excludedNoteIds: [],
      ignoredPaths: [],
      layout: "reading",
    },
  },
  notes: [],
  noteHistory: [],
  tasks: [],
  anchors: [],
  papers: [],
  executions: [],
  ledger: {
    claims: [],
    evidence: [],
    staleClaims: [],
    unsupportedAcceptedClaims: [],
  },
  inventory: null,
  changes: [],
  applications: [],
  workingCopyStatus: "No folder attached",
  fileAcceptance: false,
  contextPreview: "",
};
Object.assign(window, {
  __TAURI_INTERNALS__: {
    transformCallback: () => 1,
    unregisterCallback: () => {},
    invoke: async (command: string) => {
      if (command.startsWith("plugin:event|")) return 1;
      throw new Error(`Unavailable in the layout fixture: ${command}`);
    },
  },
});
Object.assign(workspaceClient, {
  listWorkspaces: async () => ({ workspaces: [workspace] }),
  getWorkspace: async () => workspace,
});
Object.assign(runtimeClient, {
  pendingRequests: async () => [],
  connectCodex: async () => ({}),
  accountState: async () => ({ status: "chatgpt" }),
  modelCatalog: async () => ({
    models: [
      {
        id: "fixture-model",
        model: "fixture-model",
        displayName: "Example model",
        description: "Geometry fixture",
        isDefault: true,
        defaultReasoningEffort: "medium",
        supportedReasoningEfforts: [
          { reasoningEffort: "low", description: "Low" },
          { reasoningEffort: "medium", description: "Medium" },
          { reasoningEffort: "high", description: "High" },
        ],
      },
    ],
  }),
  // The second model's list in `?second`.
  claudeModelCatalog: async () => ({
    models: [
      {
        id: "claude-opus",
        model: "claude-opus",
        displayName: "Example Claude model",
        description: "Geometry fixture",
        isDefault: true,
        defaultReasoningEffort: "medium",
        supportedReasoningEfforts: [
          { reasoningEffort: "medium", description: "Medium" },
          { reasoningEffort: "high", description: "High" },
        ],
      },
    ],
  }),
  reconcileSession: async () => false,
  sendTurn: async () => {
    throw new Error("No messages are sent by this layout fixture.");
  },
});
Object.assign(conversationClient, {
  listSessions: async () => ({ sessions: [snapshot.session] }),
  conversationSnapshot: async () => snapshot,
  updateSession: async (request: Record<string, unknown>) => {
    snapshot = {
      ...snapshot,
      session: {
        ...snapshot.session,
        ...request,
        revision: snapshot.session.revision + 1,
      },
    };
    return { record: snapshot.session, sequence: ++snapshot.sequence };
  },
});
Object.assign(harnessClient, {
  harnessCatalog: async () => catalog,
  effectiveHarness: async () => ({
    schemaVersion: 1,
    sessionId: snapshot.session.id,
    workspaceId: workspace.id,
    preset,
    mode: "inspect",
    webSearch: false,
    commandNetwork: false,
    permissionProfile: "workbench-inspect",
    contextBudgetBytes: 65536,
    enabledModules: [],
    unavailableModules: preset.modules,
    moduleAvailability: modules.map((module) => ({
      id: module.id,
      available: false,
      reasons: ["Select a paper."],
    })),
    diagnostics: [],
    developerInstructions: preset.instructions,
    contextPreview: "",
    contextTruncated: false,
    dynamicTools: [],
    fingerprint: "fixture",
    valueSources: {},
  }),
});
Object.assign(researchClient, {
  listPapers: async () => [],
  listSources: async () => [],
  listNotes: async () => [],
  researchLedger: async () => home.ledger,
});
Object.assign(executionClient, {
  listExecutions: async () => [],
  listExecutionProfiles: async () => [],
});
Object.assign(recipeClient, {
  listRecipes: async () => [],
  listRecipeRuns: async () => [],
});
Object.assign(releaseClient, { performanceBudgets: async () => [] });
Object.assign(projectClient, { home: async () => home });
Object.assign(deskClient, {
  context: async () => ({ revision: 0, items: [] }),
});
Object.assign(programClient, { queue: async () => [], call: async () => [] });
localStorage.setItem("pipeline.workspace.workspaceId", workspace.id);
localStorage.setItem("pipeline.workspace.sessionId", snapshot.session.id);
localStorage.setItem("pipeline.workspace.sidebarWidth", "224");

function Fixture() {
  const [width, setWidth] = useState(1400);
  const [dark, setDark] = useState(false);
  const [metrics, setMetrics] = useState("");
  useEffect(() => {
    document.documentElement.classList.toggle("dark", dark);
  }, [dark]);
  useEffect(() => {
    const timer = setInterval(() => {
      const shell = document.querySelector<HTMLElement>(
        ".workspace-chat-shell",
      );
      if (!shell) return;
      const box = shell.getBoundingClientRect();
      const panels = Array.from(
        shell.querySelectorAll<HTMLElement>(
          ".workspace-assistant-inspector, .workspace-desk-assistant, .workspace-desk-project",
        ),
      )
        .filter(
          (el) =>
            el.getClientRects().length &&
            getComputedStyle(el).display !== "none",
        )
        .map((el) => {
          const r = el.getBoundingClientRect();
          return `${el.className.split(" ")[0]}: ${Math.round(r.width)}px ${r.left >= box.left - 1 && r.right <= box.right + 1 ? "in bounds" : "OUT OF BOUNDS"}`;
        });
      setMetrics(
        `Shell ${Math.round(box.width)}px; overflow ${shell.scrollWidth - shell.clientWidth}px. ${panels.join("; ")}`,
      );
    }, 300);
    return () => clearInterval(timer);
  }, []);
  return (
    <>
      <div
        style={{
          padding: 12,
          display: "flex",
          gap: 18,
          flexWrap: "wrap",
          background: dark ? "#222" : "#eee",
          color: dark ? "#eee" : "#222",
        }}
      >
        <label>
          Window width{" "}
          <select
            aria-label="Test window width"
            value={width}
            onChange={(event) => setWidth(Number(event.target.value))}
          >
            {[1024, 1280, 1400, 1600].map((value) => (
              <option key={value}>{value}</option>
            ))}
          </select>
        </label>
        <label>
          <input
            type="checkbox"
            checked={dark}
            onChange={(event) => setDark(event.target.checked)}
          />{" "}
          Dark appearance
        </label>
        <span>Development fixture · no model or native calls</span>
      </div>
      <div
        style={{
          display: "flex",
          width,
          maxWidth: "100%",
          height: "calc(100vh - 100px)",
          minHeight: 600,
          border: "1px solid #888",
        }}
      >
        <nav
          style={{
            width: 176,
            flexShrink: 0,
            padding: 20,
            color: dark ? "#ddd" : "#333",
            background: dark ? "#202020" : "#f5f5f5",
          }}
        >
          Pipeline
          <br />
          <br />
          Workspace
        </nav>
        <div style={{ flex: 1, minWidth: 0 }}>
          <WorkspacePage onOpenSettings={() => {}} />
        </div>
      </div>
      <output
        aria-label="Layout measurements"
        style={{ display: "block", padding: 12, fontSize: 12 }}
      >
        {metrics}
      </output>
    </>
  );
}
createRoot(document.getElementById("root")!).render(<Fixture />);
