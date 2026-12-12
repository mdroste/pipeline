// Content and pure status derivation for the Get started sheet.

import type { AccountStatus } from "../../lib/chatgptAccountClient";
import type { DepsReport, DepStatus, Settings } from "../../lib/settingsTypes";
import type { ToolchainKind } from "../../lib/workbench/toolchains";

export const TOOL_NOTES: Record<ToolchainKind, { name: string; use: string }> =
  {
    latex: {
      name: "TeX",
      use: "Build your manuscript and preview its PDF in Projects.",
    },
    stata: {
      name: "Stata",
      use: "Run Stata do-files.",
    },
    r: {
      name: "R",
      use: "Run R scripts.",
    },
    python: {
      name: "Python",
      use: "Run Python scripts in your project’s environment.",
    },
    jupyter: {
      name: "Jupyter",
      use: "Run notebooks into an executed copy; the original is never overwritten.",
    },
    julia: {
      name: "Julia",
      use: "Run Julia scripts in your project’s environment.",
    },
    typst: { name: "Typst", use: "Compile Typst documents to PDF." },
    quarto: {
      name: "Quarto",
      use: "Render Quarto or R Markdown documents as a check.",
    },
    matlab: {
      name: "MATLAB",
      use: "Run MATLAB scripts as commands. Pipeline checks only the outputs you list.",
    },
  };

/** The order the Project tools step lists tools in. */
export const TOOL_ORDER: readonly ToolchainKind[] = [
  "latex",
  "stata",
  "r",
  "python",
  "jupyter",
  "julia",
  "quarto",
  "typst",
  "matlab",
];

/** Names of the kinds of tool found, in TOOL_ORDER, each once. */
export function foundToolNames(kinds: readonly ToolchainKind[]): string[] {
  return TOOL_ORDER.filter((kind) => kinds.includes(kind)).map(
    (kind) => TOOL_NOTES[kind].name,
  );
}

export type Tone = "ok" | "attention" | "error" | "idle";

export interface ConnectionRow {
  id: "chatgpt" | "claude" | "api" | "local";
  name: string;
  use: string;
  status: string;
  tone: Tone;
  detail?: string;
  /** Settings → Models anchor. */
  target: string;
}

export interface ApiCheck {
  verified: string[];
  failed: string[];
  checking: boolean;
}

const apiProviders = [
  {
    label: "Anthropic",
    provider: "claude",
    field: "anthropic_api_key",
    target: "anthropic-provider",
  },
  {
    label: "OpenAI",
    provider: "codex",
    field: "openai_api_key",
    target: "openai-provider",
  },
  {
    label: "Google",
    provider: "antigravity",
    field: "google_api_key",
    target: "google-provider",
  },
] as const;

export function savedApiProviders(settings: Settings) {
  return apiProviders.filter(({ field }) => settings[field]?.trim());
}

export interface ConnectionInputs {
  apiCheck?: ApiCheck;
  dependencies: DepsReport | null;
  dependenciesLoading: boolean;
  /** undefined while loading; null when no status was returned. */
  account: AccountStatus | null | undefined;
  accountError: string | null;
  /** undefined while loading; null when settings could not be read. */
  settings: Settings | null | undefined;
}

const dep = (report: DepsReport | null, name: string): DepStatus | undefined =>
  report?.deps.find((item) => item.name === name);

function chatgptRow({
  account,
  accountError,
}: ConnectionInputs): ConnectionRow {
  const row = {
    id: "chatgpt" as const,
    name: "ChatGPT",
    use: "Your ChatGPT subscription",
    target: "workspace-provider",
  };
  if (accountError)
    return {
      ...row,
      status: "Could not check",
      tone: "error",
      detail:
        "Install the Codex command-line tool, then choose Sign in to ChatGPT in Settings.",
    };
  if (account === undefined)
    return { ...row, status: "Checking…", tone: "idle" };
  if (!account?.account)
    return {
      ...row,
      status: "Could not check",
      tone: "idle",
      detail: "Open Settings to see the ChatGPT account.",
    };
  if (account.account.status === "chatgpt")
    return { ...row, status: "Signed in", tone: "ok" };
  if (account.loginInProgress)
    return { ...row, status: "Sign-in in progress", tone: "attention" };
  return {
    ...row,
    status: "Not signed in",
    tone: "idle",
    detail: "Choose Sign in to ChatGPT in Settings.",
  };
}

function claudeRow({
  dependencies,
  dependenciesLoading,
}: ConnectionInputs): ConnectionRow {
  const row = {
    id: "claude" as const,
    name: "Claude Code",
    use: "Your Claude subscription",
    target: "anthropic-provider",
  };
  const claude = dep(dependencies, "Claude CLI");
  if (!claude)
    return {
      ...row,
      status: dependenciesLoading ? "Checking…" : "Not yet checked",
      tone: "idle",
    };
  if (!claude.found)
    return {
      ...row,
      status: "Not installed",
      tone: "idle",
      detail: "Install Claude Code, then run claude auth login.",
    };
  if (claude.cli_auth_status === "signed_in")
    return { ...row, status: "Installed and signed in", tone: "ok" };
  if (claude.cli_auth_status === "signed_out")
    return {
      ...row,
      status: "Installed, not signed in",
      tone: "attention",
      detail: "Run claude auth login in a terminal.",
    };
  return {
    ...row,
    status: "Installed; sign-in not confirmed",
    tone: "attention",
    detail: "Run claude auth status in a terminal.",
  };
}

function apiRow({ settings, apiCheck }: ConnectionInputs): ConnectionRow {
  const row = {
    id: "api" as const,
    name: "API keys",
    use: "The provider bills each use",
    target: "anthropic-provider",
  };
  if (settings === undefined)
    return { ...row, status: "Checking…", tone: "idle" };
  if (!settings)
    return {
      ...row,
      status: "Could not check",
      tone: "idle",
      detail: "Open Settings to see saved keys.",
    };
  const saved = savedApiProviders(settings);
  if (!saved.length) return { ...row, status: "None saved", tone: "idle" };
  row.target = saved[0].target;
  if (apiCheck?.checking)
    return {
      ...row,
      status: "Checking…",
      tone: "idle",
      detail: "Contacting the saved providers.",
    };
  if (apiCheck?.verified.length)
    return {
      ...row,
      status: `Verified: ${apiCheck.verified.join(", ")}`,
      tone: "ok",
      detail: apiCheck.failed.length
        ? `Could not verify: ${apiCheck.failed.join(", ")}.`
        : undefined,
    };
  if (apiCheck?.failed.length)
    return {
      ...row,
      status: "Connection check failed",
      tone: "attention",
      detail: `Could not verify ${apiCheck.failed.join(", ")}. Check your key and network connection, then retry.`,
    };
  return {
    ...row,
    status: `Saved: ${saved.map((provider) => provider.label).join(", ")}`,
    tone: "attention",
    detail: "Connection unverified.",
  };
}

function localRow({
  dependencies,
  dependenciesLoading,
}: ConnectionInputs): ConnectionRow {
  const row = {
    id: "local" as const,
    name: "Local model server",
    use: "A server you run, such as Ollama",
    target: "local-provider",
  };
  const local = dep(dependencies, "Local LLM server");
  if (!local)
    return {
      ...row,
      status: dependenciesLoading ? "Checking…" : "Not yet checked",
      tone: "idle",
    };
  return local.found
    ? { ...row, status: "Running", tone: "ok" }
    : { ...row, status: "Not running", tone: "idle" };
}

export function connectionRows(inputs: ConnectionInputs): ConnectionRow[] {
  return [
    chatgptRow(inputs),
    claudeRow(inputs),
    apiRow(inputs),
    localRow(inputs),
  ];
}

export function connectionSummary(rows: ConnectionRow[]) {
  const ready = (id: ConnectionRow["id"]) =>
    rows.some((row) => row.id === id && row.tone === "ok");
  const conversations =
    ready("chatgpt") || ready("claude") || ready("api") || ready("local");
  if (conversations)
    return "A model is connected, so reviews and conversations can run.";
  if (rows.some((row) => row.id === "api" && row.tone === "attention"))
    return "API key saved. Verify the connection before starting a review.";
  return "Connect at least one model before your first review. The examples at the end of this guide need no connection.";
}

/** Names of the connections that are ready to use. */
export function readyConnections(rows: ConnectionRow[]): string[] {
  return rows.filter((row) => row.tone === "ok").map((row) => row.name);
}

/** Whether the PDF tools bundled with Pipeline are present; null before the check. */
export function bundledPdfTools(
  report: DepsReport | null,
): "ready" | "missing" | null {
  const tools = ["pdftoppm", "pdftotext"].map((name) => dep(report, name));
  if (!tools.some(Boolean)) return null;
  return tools.every((item) => item?.found) ? "ready" : "missing";
}

/** Whether the Full Parser is installed; undefined before the check. */
export function fullParserInstalled(
  report: DepsReport | null,
): boolean | undefined {
  return dep(report, "PaddleOCR-VL Full Parser")?.found;
}

export interface PdfMethodStatus {
  /** True while settings or the parser check are still loading. */
  checking?: boolean;
  /** Completes "Reviews read PDFs with …". */
  method: string;
  detail: string;
  tone: Tone;
}

/**
 * How reviews will read a PDF, from the saved method and whether the Full
 * Parser is installed. Mirrors settings::resolve_pdf_extractor: Automatic uses
 * the Full Parser when it is installed and the selected model otherwise.
 */
export function pdfMethodStatus({
  settings,
  parserInstalled,
}: {
  /** undefined while loading; null when settings could not be read. */
  settings:
    Pick<Settings, "pdf_extractor" | "preferred_provider"> | null | undefined;
  parserInstalled: boolean | undefined;
}): PdfMethodStatus {
  if (settings === undefined)
    return {
      checking: true,
      method: "",
      detail: "Checking your PDF settings.",
      tone: "idle",
    };
  if (!settings)
    return {
      method: "the method chosen in Settings",
      detail: "Pipeline could not read your PDF settings.",
      tone: "idle",
    };
  const automatic = settings.pdf_extractor === "auto";
  if (automatic && parserInstalled === undefined)
    return {
      checking: true,
      method: "",
      detail: "Checking whether the Full Parser is installed.",
      tone: "idle",
    };
  const method = automatic
    ? parserInstalled
      ? "paddleocr-vl-full"
      : "llm"
    : settings.pdf_extractor;
  const chosen = automatic ? "" : "You chose this in Settings. ";
  switch (method) {
    case "paddleocr-vl-full":
      return parserInstalled === false
        ? {
            method: "the Full Parser, which isn't installed",
            detail:
              "You chose it in Settings. Reviews of PDFs stop with an error until you install it.",
            tone: "attention",
          }
        : {
            method: "the Full Parser on this computer",
            detail: `${chosen}It keeps equations, tables, and reading order, and the PDF stays on this computer while it's read.`,
            tone: "ok",
          };
    case "llm":
      return settings.preferred_provider === "local"
        ? {
            method: "your selected model, which can't read PDFs",
            detail:
              "A local model server can't read PDFs. Install the Full Parser, or choose pdftotext in Settings.",
            tone: "attention",
          }
        : {
            method: "your selected model",
            detail: `${chosen}The PDF is sent to your model's provider, and reading it uses model calls.${
              automatic
                ? " Install the Full Parser to read PDFs on this computer instead."
                : ""
            }`,
            tone: automatic ? "idle" : "ok",
          };
    case "pdftotext":
      return {
        method: "pdftotext",
        detail: `${chosen}It's fast, but it loses page layout and usually loses equations.`,
        tone: "ok",
      };
    default:
      return {
        method: "a method Pipeline doesn't recognize",
        detail: "Choose a PDF extraction method in Settings.",
        tone: "attention",
      };
  }
}
