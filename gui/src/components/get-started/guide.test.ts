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
  it("describes each connection's state and what it is for", () => {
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
    expect(rows.map((row) => [row.name, row.status, row.tone])).toEqual([
      ["ChatGPT", "Signed in", "ok"],
      ["Claude Code", "Installed, not signed in", "attention"],
      ["API keys", "Saved: OpenAI", "attention"],
      ["Local model server", "Running", "ok"],
    ]);
    expect(rows[0].use).toBe("Your ChatGPT subscription");
    expect(rows[2].use).toBe("The provider bills each use");
    expect(connectionSummary(rows)).toMatch(/A model is connected/);
    expect(readyConnections(rows)).toEqual(["ChatGPT", "Local model server"]);
  });

  it("reports missing connections without claiming readiness", () => {
    const rows = connectionRows({
      dependencies: report([
        dep({ found: false }),
        dep({ name: "Local LLM server", found: false }),
      ]),
      dependenciesLoading: false,
      account: null,
      accountError: "codex not found",
      settings: makeSettings(),
    });
    expect(rows.map((row) => row.status)).toEqual([
      "Could not check",
      "Not installed",
      "None saved",
      "Not running",
    ]);
    expect(connectionSummary(rows)).toMatch(/examples .* need no connection/);
    expect(readyConnections(rows)).toEqual([]);
    const apiOnly = connectionRows({
      dependencies: null,
      dependenciesLoading: true,
      account: undefined,
      accountError: null,
      settings: { ...makeSettings(), google_api_key: "g" },
    });
    expect(apiOnly[0].status).toBe("Checking…");
    expect(apiOnly[1].status).toBe("Checking…");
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
    expect(unavailable.map((row) => row.status)).toEqual([
      "Could not check",
      "Not yet checked",
      "Could not check",
      "Not yet checked",
    ]);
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

  it("resolves Automatic the way reviews do", () => {
    const auto = { ...makeSettings(), pdf_extractor: "auto" };
    expect(
      pdfMethodStatus({ settings: auto, parserInstalled: true }),
    ).toMatchObject({ method: "the Full Parser on this computer", tone: "ok" });
    const model = pdfMethodStatus({ settings: auto, parserInstalled: false });
    expect(model).toMatchObject({
      method: "your selected model",
      tone: "idle",
    });
    expect(model.detail).toMatch(/sent to your model's provider/);
    expect(model.detail).toMatch(/Install the Full Parser/);
    // A local server can't read PDFs, so Automatic without the parser fails.
    expect(
      pdfMethodStatus({
        settings: { ...auto, preferred_provider: "local" },
        parserInstalled: false,
      }).tone,
    ).toBe("attention");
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
    ).toMatchObject({ method: "your selected model", tone: "ok" });
    expect(
      pdfMethodStatus({ settings: chosen("pdftotext"), parserInstalled: true })
        .method,
    ).toBe("pdftotext");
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
