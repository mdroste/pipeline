import { describe, expect, it } from "vitest";
import type { DepStatus, DepsReport } from "../../lib/settingsTypes";
import { makeSettings } from "../../test/settingsFixtures";
import {
  bundledPdfTools,
  connectionRows,
  connectionSummary,
  foundToolNames,
  fullParserInstalled,
  pdfMethodStatus,
  readyConnections,
  setupSummary,
} from "./guide";

const dep = (overrides: Partial<DepStatus>): DepStatus => ({
  name: "Claude CLI",
  found: true,
  version: "1.0.0",
  path: "/usr/local/bin/claude",
  required: false,
  hint: "",
  ...overrides,
});

const report = (deps: DepStatus[]): DepsReport => ({ deps, ready: true });

describe("connection rows", () => {
  it("describes each connection’s state and what it is for", () => {
    const settings = { ...makeSettings(), openai_api_key: "sk-test" };
    const rows = connectionRows({
      dependencies: report([
        dep({ cli_auth_status: "signed_out" }),
        dep({ name: "Local LLM server", found: true }),
      ]),
      dependenciesLoading: false,
      account: {
        account: {
          status: "chatgpt",
          email: null,
          planType: null,
          unsupportedAccountType: null,
          requiresOpenaiAuth: false,
        },
        epoch: 1,
        version: "0.165.0",
        loginInProgress: false,
      },
      accountError: null,
      settings,
    });
    expect(rows.map((row) => [row.name, row.state])).toEqual([
      ["ChatGPT", "connected"],
      ["Claude", "sign-in-needed"],
      ["API key", "not-checked"],
      ["Local models", "connected"],
    ]);
    expect(rows[0].use).toBe("Use your ChatGPT plan.");
    expect(rows[1].detail).toBe(
      "Run `claude auth login` in Terminal, then choose Check again.",
    );
    expect(rows[2].use).toMatch(/The provider bills each use/);
    expect(rows[2].detail).toMatch(/^Saved: OpenAI\. Verify/);
    expect(connectionSummary(rows)).toMatch(/A model is connected/);
    expect(readyConnections(rows)).toEqual(["ChatGPT", "Local models"]);
  });

  it("holds a signed-in Claude plan until its notice is confirmed", () => {
    const inputs = {
      dependencies: report([dep({ cli_auth_status: "signed_in" })]),
      dependenciesLoading: false,
      account: null,
      accountError: null,
    };
    const claude = (settings: ReturnType<typeof makeSettings> | null) =>
      connectionRows({ ...inputs, settings })[1];
    const unconfirmed = { ...makeSettings(), claude_plan_notice: 0 };
    expect(claude(unconfirmed).state).toBe("confirmation-needed");
    expect(readyConnections([claude(unconfirmed)])).toEqual([]);
    expect(claude(makeSettings()).state).toBe("connected");
    // With Console billing the sign-in is not a plan.
    expect(
      claude({ ...unconfirmed, claude_access_mode: "code_api" }).state,
    ).toBe("connected");
    // Reviews on an API key leave the plan to conversations, which still wait.
    expect(claude({ ...unconfirmed, claude_access_mode: "api" }).state).toBe(
      "confirmation-needed",
    );
    // Before the settings load, the readiness check's own flag answers.
    expect(claude(null).state).toBe("connected");
    expect(
      connectionRows({
        ...inputs,
        dependencies: report([
          dep({ cli_auth_status: "signed_in", plan_notice_needed: true }),
        ]),
        settings: null,
      })[1].state,
    ).toBe("confirmation-needed");
  });

  it("reports missing connections without claiming readiness", () => {
    const rows = connectionRows({
      dependencies: report([
        dep({ found: false }),
        dep({ name: "Local LLM server", found: false }),
      ]),
      dependenciesLoading: false,
      account: null,
      accountError: "Another Pipeline process is using ChatGPT.",
      settings: makeSettings(),
    });
    // Nothing is set up: rows that only offer an action have no status.
    expect(rows.map((row) => row.state)).toEqual(["problem", null, null, null]);
    expect(rows[0].detail).toBe("Another Pipeline process is using ChatGPT.");
    expect(rows[1].detail).toMatch(/^Install Claude Code/);
    expect(connectionSummary(rows)).toMatch(/examples need no connection/);
    expect(readyConnections(rows)).toEqual([]);
    const apiOnly = connectionRows({
      dependencies: null,
      dependenciesLoading: true,
      account: undefined,
      accountError: null,
      settings: { ...makeSettings(), google_api_key: "g" },
    });
    expect(apiOnly[0].state).toBe("checking");
    expect(apiOnly[1].state).toBe("checking");
    expect(connectionSummary(apiOnly)).toMatch(/API key saved/);
    expect(readyConnections(apiOnly)).toEqual([]);
    // A finished request that returned nothing is not shown as loading.
    const unavailable = connectionRows({
      dependencies: null,
      dependenciesLoading: false,
      account: null,
      accountError: null,
      settings: null,
    });
    expect(unavailable.map((row) => row.state)).toEqual([
      "not-checked",
      "not-checked",
      "not-checked",
      "not-checked",
    ]);
  });

  it("counts a saved key as connected only after a live check", () => {
    const inputs = {
      dependencies: null,
      dependenciesLoading: false,
      account: null,
      accountError: null,
      settings: {
        ...makeSettings(),
        anthropic_api_key: "k",
        google_api_key: "g",
      },
    };
    const api = (apiCheck?: {
      verified: string[];
      failed: string[];
      checking: boolean;
    }) => connectionRows({ ...inputs, apiCheck })[2];
    expect(api().state).toBe("not-checked");
    expect(api({ checking: true, verified: [], failed: [] }).state).toBe(
      "checking",
    );
    expect(
      api({ checking: false, verified: [], failed: ["Anthropic"] }),
    ).toMatchObject({
      state: "problem",
      detail: expect.stringMatching(/^Couldn’t verify Anthropic\./),
    });
    expect(
      api({ checking: false, verified: ["Gemini"], failed: ["Anthropic"] }),
    ).toMatchObject({
      state: "connected",
      detail: "Verified: Gemini. Couldn’t verify Anthropic.",
    });
    expect(
      setupSummary({
        ...inputs,
        apiCheck: {
          checking: false,
          verified: ["Gemini"],
          failed: ["Anthropic"],
        },
      }).model,
    ).toMatchObject({
      status: "Gemini API key",
      detail: "Couldn’t verify Anthropic.",
    });
  });

  it("describes a ChatGPT sign-in in progress and a signed-in account", () => {
    const account = (loginInProgress: boolean, status = "signedOut") => ({
      account: {
        status: status as "signedOut" | "chatgpt",
        email: "you@example.edu",
        planType: "plus",
        unsupportedAccountType: null,
        requiresOpenaiAuth: false,
      },
      epoch: 1,
      version: "0.165.0",
      loginInProgress,
    });
    const chatgpt = (value: ReturnType<typeof account>) =>
      connectionRows({
        dependencies: null,
        dependenciesLoading: false,
        account: value,
        accountError: null,
        settings: makeSettings(),
      })[0];
    expect(chatgpt(account(false)).state).toBeNull();
    expect(chatgpt(account(true))).toMatchObject({
      state: "sign-in-needed",
      detail: "Finish signing in to ChatGPT in your browser.",
    });
    expect(chatgpt(account(false, "chatgpt"))).toMatchObject({
      state: "connected",
      detail: "Signed in as you@example.edu.",
    });
  });
});

describe("PDF reading", () => {
  it("reports the bundled PDF tools and whether the Full Parser is installed", () => {
    expect(bundledPdfTools(null)).toBeNull();
    expect(fullParserInstalled(null)).toBeUndefined();
    const deps = report([
      dep({ name: "pdftoppm" }),
      dep({ name: "pdftotext" }),
      dep({ name: "PaddleOCR-VL Full Parser", found: false }),
    ]);
    expect(bundledPdfTools(deps)).toBe("ready");
    expect(fullParserInstalled(deps)).toBe(false);
    expect(
      bundledPdfTools(report([dep({ name: "pdftoppm", found: false })])),
    ).toBe("missing");
  });

  it("distinguishes an account error from an unverified key", () => {
    const summary = setupSummary({
      dependencies: null,
      dependenciesLoading: false,
      account: null,
      accountError: "Another Pipeline process is using ChatGPT.",
      settings: { ...makeSettings(), google_api_key: "key" },
    });
    expect(summary.model.tone).toBe("error");
    expect(summary.model.detail).toMatch(
      /Check your ChatGPT connection. Saved: Gemini/,
    );
    expect(summary.summaryTone).toBe("error");
  });

  it("identifies a missing connection when the selected model reads PDFs", () => {
    const summary = setupSummary({
      dependencies: report([
        dep({ name: "pdftoppm" }),
        dep({ name: "pdftotext" }),
      ]),
      dependenciesLoading: false,
      account: null,
      accountError: null,
      settings: { ...makeSettings(), pdf_extractor: "llm" },
    });
    expect(summary.pdf).toMatchObject({
      status: "Needs a model",
      tone: "attention",
    });
    expect(summary.summaryTone).toBe("attention");
  });

  it("resolves Automatic the way reviews do", () => {
    const auto = { ...makeSettings(), pdf_extractor: "auto" };
    expect(pdfMethodStatus({ settings: auto, parserInstalled: true })).toEqual({
      method: "the Full Parser on this computer",
      tone: "ok",
    });
    const model = pdfMethodStatus({ settings: auto, parserInstalled: false });
    expect(model).toMatchObject({
      method: "your model",
      tone: "idle",
    });
    expect(model.detail).toMatch(/sent to your model’s provider/);
    expect(model.detail).toMatch(/Install the Full Parser/);
    // A damaged parser is still the method, so nothing is sent to a model.
    const damaged = pdfMethodStatus({
      settings: auto,
      parserInstalled: false,
      parserDamaged: true,
    });
    expect(damaged).toMatchObject({
      method: "the Full Parser, which is damaged",
      tone: "attention",
    });
    expect(damaged.detail).toMatch(/stop with an error until you repair it/);
    // A local server can't read PDFs, so Automatic without the parser fails.
    const local = pdfMethodStatus({
      settings: { ...auto, preferred_provider: "local" },
      parserInstalled: false,
    });
    expect(local.tone).toBe("attention");
    // One of the two ways out has a limit of its own.
    expect(local.detail).toContain("Text layer can’t read scanned pages");
    expect(
      pdfMethodStatus({ settings: auto, parserInstalled: undefined }).checking,
    ).toBe(true);
    expect(
      pdfMethodStatus({ settings: undefined, parserInstalled: true }).checking,
    ).toBe(true);
  });

  it("respects a method chosen in Settings", () => {
    const chosen = (pdf_extractor: string) => ({
      ...makeSettings(),
      pdf_extractor,
    });
    const missing = pdfMethodStatus({
      settings: chosen("paddleocr-vl-full"),
      parserInstalled: false,
    });
    expect(missing.tone).toBe("attention");
    expect(missing.detail).toMatch(/stop with an error/);
    expect(
      pdfMethodStatus({ settings: chosen("llm"), parserInstalled: true }),
    ).toMatchObject({ method: "your model", tone: "ok" });
    expect(
      pdfMethodStatus({ settings: chosen("pdftotext"), parserInstalled: true })
        .method,
    ).toBe("the PDF’s text layer");
    expect(
      pdfMethodStatus({ settings: chosen("mystery"), parserInstalled: true })
        .tone,
    ).toBe("attention");
  });
});

describe("project tools", () => {
  it("names each kind of tool found once, in a fixed order", () => {
    expect(foundToolNames(["python", "latex", "python", "stata"])).toEqual([
      "TeX",
      "Stata",
      "Python",
    ]);
    expect(foundToolNames([])).toEqual([]);
  });
});
