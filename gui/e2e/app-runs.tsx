// Development-only fixture: the full app (app-full-shim.ts) plus a live review
// run queue. Two reviews run, two wait, one finished, one failed; running
// reviews receive synthetic `pipeline:*` events so progress, console, and the
// sidebar list behave as they do against the real backend. Queue commands
// (enqueue, cancel, dismiss) mutate the fixture queue and publish
// `runs:queue`. Open /e2e/app-runs.html?page=home (theme=dark supported).
import "./app-full-shim";
import { createRoot } from "react-dom/client";
import App from "../src/App";
import ErrorBoundary from "../src/components/ErrorBoundary";
import DialogService from "../src/components/DialogService";
import type { QueuedRun } from "../src/lib/reviewTypes";
import { makeSettings } from "../src/test/settingsFixtures";
import "katex/dist/katex.min.css";
import "../src/App.css";

type Callback = (event: {
  event: string;
  id: number;
  payload: unknown;
}) => void;
const internals = (window as any).__TAURI_INTERNALS__;
const baseInvoke = internals.invoke as (
  command: string,
  args?: any,
) => Promise<unknown>;
const callbacks = new Map<number, Callback>();
const listeners = new Map<string, Set<number>>();
let nextCallback = 50_000;
internals.transformCallback = (callback: Callback) => {
  const id = nextCallback++;
  callbacks.set(id, callback);
  return id;
};
(window as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
  unregisterListener: (event: string, id: number) =>
    listeners.get(event)?.delete(id),
};
function emit(event: string, payload: unknown) {
  for (const id of listeners.get(event) ?? [])
    callbacks.get(id)?.({ event, id, payload });
}

const now = Date.now();
const minutes = (count: number) => count * 60_000;
function run(
  key: string,
  label: string,
  status: QueuedRun["status"],
  extra: Partial<QueuedRun> = {},
): QueuedRun {
  return {
    key,
    kind: "review",
    label,
    inputPath: `/Users/mike/Papers/${label}`,
    profileName: "Auto Paper Review",
    status,
    stage: null,
    stageLabel: null,
    waiting: null,
    queuedAt: now - minutes(20),
    startedAt: null,
    finishedAt: null,
    runId: null,
    error: null,
    partial: false,
    resultAvailable: false,
    ...extra,
  };
}
const queue: { sequence: number; limit: number; runs: QueuedRun[] } = {
  sequence: 0,
  limit: 2,
  runs: [
    run("run-health", "health-insurance-rct.pdf", "done", {
      startedAt: now - minutes(48),
      finishedAt: now - minutes(6),
      resultAvailable: true,
      runId: "run-2026-09-28-a",
    }),
    run("run-fiscal", "fiscal-multipliers.docx", "failed", {
      startedAt: now - minutes(40),
      finishedAt: now - minutes(31),
      error:
        "Claude CLI exited with status 1: usage limit reached for this billing period.",
    }),
    run("run-monetary", "monetary-policy-draft.pdf", "running", {
      startedAt: now - minutes(14) - 12_000,
      stage: "dispatching",
      stageLabel: "Parallel review",
    }),
    run("run-trade", "trade-elasticities.tex", "running", {
      startedAt: now - 64_000,
      stage: "extracting",
      stageLabel: "Extract document",
    }),
    run("run-labor", "labor-search-appendix.pdf", "queued", {
      queuedAt: now - minutes(3),
    }),
    run("run-climate", "climate-risk-pricing.pdf", "queued", {
      queuedAt: now - minutes(1),
    }),
  ],
};
const publish = () => {
  queue.sequence++;
  emit("runs:queue", structuredClone(queue));
};
const finished = (status: QueuedRun["status"]) =>
  !["queued", "running"].includes(status);
let enqueued = 0;
function enqueue(paperPath: string, batchId?: string): QueuedRun {
  const label = paperPath.split("/").pop() || "Review";
  const entry = run(`run-new-${++enqueued}`, label, "queued", {
    queuedAt: Date.now(),
    batchId,
    inputPath: paperPath,
  });
  queue.runs.push(entry);
  if (!batchId) setTimeout(publish, 0);
  return entry;
}

const result = {
  run_id: "run-2026-09-28-a",
  markdown:
    "# Referee report\n\nThe paper estimates the effect of a randomized insurance offer on utilization.\n\n## Major comments\n\n1. The attrition analysis needs bounds.\n2. The pre-registered outcomes differ from the reported ones.\n",
  extracted_text: "Health insurance RCT draft",
  report: {
    orientation: null,
    step_outputs: [],
    failed_steps: [],
    report_date: "2026-10-26",
    paper_hash: "a1b2c3d4e5f60718",
  },
};

// Saved evidence and report content for the no-model Review journey.
const reviewArtifacts = [
  {
    rel_path: "report.md",
    label: "Referee report",
    kind: "markdown",
    bytes: result.markdown.length,
    sha256: "fixture",
    group: "report",
  },
  {
    rel_path: "context/document.md",
    label: "Extracted document",
    kind: "markdown",
    bytes: result.extracted_text.length,
    sha256: "fixture",
    group: "context",
  },
];

internals.invoke = async (command: string, args?: any) => {
  switch (command) {
    case "plugin:event|listen": {
      const set = listeners.get(args.event) ?? new Set<number>();
      set.add(args.handler);
      listeners.set(args.event, set);
      return args.handler;
    }
    case "plugin:event|unlisten":
      listeners.get(args.event)?.delete(args.eventId);
      return null;
    case "list_run_queue":
      return structuredClone(queue);
    case "get_queued_run_result":
      return args.key === "run-health" ? structuredClone(result) : null;
    case "get_run_report":
      return structuredClone(result.report);
    case "get_run_manifest":
      return {
        run_id: args.runId,
        created: "2026-09-28T21:14:00Z",
        input_path: "/fixtures/review-layout-paper.pdf",
        input_mode: "document",
        profile_name: "Auto Paper Review",
        provider: "claude",
        status: "done",
        artifacts: reviewArtifacts,
      };
    case "read_artifact": {
      const text =
        args.relPath === "report.md" ? result.markdown : result.extracted_text;
      return {
        kind: "markdown",
        bytes: text.length,
        text,
        base64: null,
        truncated: false,
        abs_path: `/fixtures/${args.relPath}`,
      };
    }
    case "enqueue_run":
      return enqueue(args.paperPath);
    case "enqueue_batch": {
      const batchId = `batch-${enqueued}`;
      const rows = (args.paths as string[]).map((path) =>
        enqueue(path, batchId),
      );
      setTimeout(publish, 0);
      return rows;
    }
    case "cancel_review_batch":
      for (const entry of queue.runs) {
        if (entry.batchId !== args.batchId || finished(entry.status)) continue;
        entry.status = "cancelled";
        entry.finishedAt = Date.now();
      }
      publish();
      return null;
    case "rerun_requirements":
      return { secrets: [], notice: null };
    case "enqueue_rerun":
      return enqueue(`Re-run · ${args.runId}`);
    case "cancel_pipeline": {
      const entry = queue.runs.find(
        (candidate) => candidate.key === args.runKey,
      );
      if (entry && !finished(entry.status)) {
        if (entry.status === "running") entry.error = "Pipeline cancelled";
        entry.status = "cancelled";
        entry.finishedAt = Date.now();
        publish();
      }
      return null;
    }
    case "dismiss_queued_runs":
      queue.runs = queue.runs.filter(
        (entry) =>
          !finished(entry.status) || (args.key && args.key !== entry.key),
      );
      publish();
      return null;
    case "cancel_pass":
      return null;
    // The shared shim returns bare settings; Settings needs the envelope.
    case "get_settings":
      return {
        settings: {
          ...makeSettings(),
          ...((await baseInvoke(command, args)) as object),
          max_concurrent_reviews: queue.limit,
        },
        warnings: [],
      };
    default:
      return baseInvoke(command, args);
  }
};

// Replay the running reviews' history once the app has subscribed.
function replay() {
  if (!listeners.get("pipeline:stage")?.size) {
    setTimeout(replay, 100);
    return;
  }
  const runKey = "run-monetary";
  const stage = (
    stageKind: string,
    id: string,
    label: string,
    stepIds: string[] = [],
    stepLabels: string[] = [],
  ) =>
    emit("pipeline:stage", {
      stage: stageKind,
      id,
      label,
      stepIds,
      stepLabels,
      runKey,
    });
  const pass = (name: string, status: string, key = runKey) =>
    emit("pipeline:pass", { name, status, runKey: key });
  const log = (
    line: string,
    session: number | null = null,
    label: string | null = null,
    key = runKey,
    extra: Record<string, unknown> = {},
  ) =>
    emit("pipeline:log", {
      line,
      session,
      label,
      level: line.startsWith("WARNING") ? "warn" : "info",
      runKey: key,
      ...extra,
    });
  // One model call: its request line, then progress lines filed under the pass.
  const call = (
    session: number,
    label: string,
    passKey: string,
    provider: "claude" | "codex",
  ) => {
    const providerLabel = provider === "claude" ? "Claude" : "Codex";
    const model = provider === "claude" ? "claude-opus-5-5" : "gpt-5.5";
    log(
      `LLM request · ${providerLabel} CLI · model ${model} · effort high · 61,204 prompt characters`,
      session,
      label,
      runKey,
      {
        pass: passKey,
        request: {
          provider,
          provider_label: providerLabel,
          transport: "cli",
          model,
          model_basis: "requested",
          model_policy: "workflow default",
          effort: "high",
          tools: ["Read", "Grep"],
          timeout_secs: 1800,
          max_output_tokens: null,
          output_format: "markdown",
          prompt: `You are the ${label} reviewer. Read the document bundle and write numbered comments.`,
          prompt_chars: 61_204,
          system_prompt: null,
          shared_context: null,
          shared_context_chars: 0,
          pdf_attached: false,
          write_enabled: false,
          working_directory: "/Users/mike/Papers",
          read_directories: ["/Users/mike/Papers/bundle"],
          write_directory: null,
          local_endpoint: null,
        },
      },
    );
    return {
      line: (line: string) =>
        log(line, session, label, runKey, { pass: passKey }),
      respond: (text: string, state: "streaming" | "complete") =>
        log(
          state === "complete"
            ? "Model response available"
            : "Model output updated",
          session,
          label,
          runKey,
          { pass: passKey, response: { text, state } },
        ),
    };
  };
  const comments = (heading: string, items: string[]) =>
    `## ${heading}\n\n${items.map((item, index) => `${index + 1}. ${item}`).join("\n")}\n`;
  stage("extracting", "extracting", "Extract document");
  log("Extracting document from /Users/mike/Papers/monetary-policy-draft.pdf");
  log("Extracted via paddleocr-vl-full (184,220 chars, 212s)");
  stage("orienting", "orientation", "Choosing reviewers");
  const orientation = call(1, "Choosing reviewers", "orientation", "claude");
  orientation.line("Reading the abstract, introduction and section headings…");
  orientation.respond(
    comments("Review plan", [
      "Primary domain: Economics (labor macroeconomics, monetary economics).",
      "Methods: shift-share exposure design (§3.2), a wage-posting model (§2), and two propositions with proofs (Appendix B).",
      "Route to five specialists; skip the empirical-IO reviewer because the paper estimates no demand system.",
    ]),
    "complete",
  );
  orientation.line("Review plan ready: 5 specialists");
  // Same grouped shape the executor emits (subjects, then methods).
  emit("pipeline:routing", {
    primaryDomain: "Economics",
    subject:
      "Strategic complementarity in employers' posted wages and its implications for wage inflation and monetary transmission",
    subjectIds: ["subject_economics_labor_macro", "subject_economics_monetary"],
    subjectLabels: [
      "Economics — Labor Macroeconomics",
      "Economics — Monetary Economics & Banking",
    ],
    methodIds: ["shift_share", "economic_model_logic", "formal_proofs"],
    methodLabels: [
      "Method — Shift-Share & Exposure Designs",
      "Method — Economic Model Logic",
      "Method — Formal Proofs",
    ],
    specialistIds: [
      "subject_economics_labor_macro",
      "subject_economics_monetary",
      "shift_share",
      "economic_model_logic",
      "formal_proofs",
    ],
    specialistLabels: [
      "Economics — Labor Macroeconomics",
      "Economics — Monetary Economics & Banking",
      "Method — Shift-Share & Exposure Designs",
      "Method — Economic Model Logic",
      "Method — Formal Proofs",
    ],
    runKey,
  });
  stage(
    "dispatching",
    "wave-1",
    "Parallel review",
    ["first_pass", "methods_pass"],
    ["First reading", "Methods deep dive"],
  );
  log("Starting 4 reviewer calls (2 at a time per provider)");
  for (const name of [
    "first_pass/claude",
    "first_pass/codex",
    "methods_pass/claude",
    "methods_pass/codex",
  ])
    pass(name, "running");
  const firstCodex = call(
    2,
    "First reading · codex",
    "first_pass/codex",
    "codex",
  );
  const methodsClaude = call(
    3,
    "Methods deep dive · claude",
    "methods_pass/claude",
    "claude",
  );
  const firstClaude = call(
    4,
    "First reading · claude",
    "first_pass/claude",
    "claude",
  );
  const methodsCodex = call(
    5,
    "Methods deep dive · codex",
    "methods_pass/codex",
    "codex",
  );
  firstCodex.line("Reading sections 1–3…");
  firstCodex.respond(
    comments("First reading", [
      "The introduction promises a causal estimate of wage complementarity, but §4 identifies a reduced-form correlation; align the claim with the design.",
      "Table 2 reports 11 specifications without saying which one the abstract quotes.",
      "The pass-through number in the conclusion (0.42) does not match Table 4 (0.38).",
    ]),
    "complete",
  );
  pass("first_pass/codex", "done");
  firstCodex.line("First reading: 11 findings drafted");
  firstClaude.line("Checking the abstract's claims against Tables 2–4…");
  methodsCodex.line(
    "Exposure shares: checking they are built from pre-period data (§3.2)…",
  );
  methodsClaude.line("Reading section 4 (identification)…");
  let methodsText = comments("Methods deep dive", [
    "The shift-share instrument uses 2015 shares, but the sample starts in 2014; the shares are not pre-period.",
  ]);
  methodsClaude.respond(methodsText, "streaming");
  emit("pipeline:usage", {
    session: 2,
    input_tokens: 182_000,
    output_tokens: 14_400,
    cached_input_tokens: 96_000,
    runKey,
  });
  emit("pipeline:usage", {
    session: 1,
    input_tokens: 41_000,
    output_tokens: 2_100,
    runKey,
  });
  emit("pipeline:stage", {
    stage: "extracting",
    id: "extracting",
    label: "Extract document",
    stepIds: [],
    runKey: "run-trade",
  });
  log(
    "Extracting document from /Users/mike/Papers/trade-elasticities.tex",
    null,
    null,
    "run-trade",
  );
  // Keep the page alive: the methods reviewer streams, the other passes finish
  // one by one, then validation runs as a single step.
  const more = [
    "Lemma 3's fixed-point argument needs the wage-posting map to be a contraction; state the modulus.",
    "Proposition 2, step (B.7): the inequality flips sign when the elasticity exceeds one.",
    "Report first-stage F statistics for each exposure measure, not only the pooled one.",
  ];
  const stream = setInterval(() => {
    const next = more.shift();
    if (!next) return clearInterval(stream);
    methodsText += `${methodsText.split("\n").filter((row) => /^\d+\./.test(row)).length + 1}. ${next}\n`;
    methodsClaude.respond(methodsText, "streaming");
    methodsClaude.line(`Drafted comment: ${next.slice(0, 48)}…`);
  }, 3000);
  const finish: Array<[string, () => void]> = [
    [
      "first_pass/claude",
      () =>
        firstClaude.respond(
          comments("First reading", [
            "The abstract overstates external validity.",
          ]),
          "complete",
        ),
    ],
    [
      "methods_pass/codex",
      () =>
        methodsCodex.respond(
          comments("Methods deep dive", [
            "Cluster at the commuting-zone level, not the county.",
          ]),
          "complete",
        ),
    ],
    [
      "methods_pass/claude",
      () => methodsClaude.respond(methodsText, "complete"),
    ],
  ];
  const timer = setInterval(() => {
    const next = finish.shift();
    if (!next) {
      clearInterval(timer);
      stage(
        "synthesizing",
        "wave-2",
        "Sequential agent wave",
        ["validate"],
        ["Validate feedback"],
      );
      pass("validate", "running");
      const validate = call(6, "Validate feedback", "validate", "claude");
      let checked = 0;
      const checking = setInterval(() => {
        checked += 1;
        validate.line(`Checking C${checked} of 23 against the document…`);
        if (checked >= 23) clearInterval(checking);
      }, 2500);
      return;
    }
    next[1]();
    pass(next[0], "done");
    log(`${next[0]} finished`, null, null);
  }, 8000);
}
replay();

createRoot(document.getElementById("root")!).render(
  <ErrorBoundary>
    <DialogService>
      <App />
    </DialogService>
  </ErrorBoundary>,
);
