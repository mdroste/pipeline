// Content and pure status derivation for the Get started sheet.

import type { AccountStatus } from "../../lib/chatgptAccountClient";
import {
  chatgptConnectionState,
  dependencyConnectionState,
  type ConnectionState,
} from "../../lib/connectionStatus";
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

/** The order the guide lists research tools in. */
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
  /** null when nothing is set up yet; the row then offers its action alone. */
  state: ConnectionState | null;
  /** Plain text; `code` spans are commands to type in Terminal. */
  detail?: string;
  /** Settings → Models anchor. */
  target: string;
}

export interface ApiCheck {
  verified: string[];
  failed: string[];
  checking: boolean;
}

export const API_PROVIDERS = [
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

export type ApiKeyField = (typeof API_PROVIDERS)[number]["field"];

export function savedApiProviders(settings: Settings) {
  return API_PROVIDERS.filter(({ field }) => settings[field]?.trim());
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
    use: "Use your ChatGPT plan.",
    target: "workspace-provider",
  };
  const state = chatgptConnectionState(account, accountError);
  switch (state) {
    case "checking":
      return { ...row, state };
    case "not-checked":
      return { ...row, state, detail: "Couldn't read the ChatGPT account." };
    case "problem":
      return {
        ...row,
        state,
        detail: accountError
          ? "Couldn't check the ChatGPT account. Install the Codex command-line tool, then choose Retry."
          : (account?.error ??
            "Pipeline can't use this kind of ChatGPT account. Sign in with a ChatGPT plan."),
      };
    case "connected": {
      const { email, planType } = account!.account;
      return {
        ...row,
        state,
        detail: `Signed in${email ? ` as ${email}` : ""}${planType ? ` (${planType})` : ""}.`,
      };
    }
    default:
      return account?.loginInProgress
        ? {
            ...row,
            state,
            detail: "Finish signing in to ChatGPT in your browser.",
          }
        : { ...row, state: null };
  }
}

function claudeRow({
  dependencies,
  dependenciesLoading,
}: ConnectionInputs): ConnectionRow {
  const row = {
    id: "claude" as const,
    name: "Claude",
    use: "Use your Claude plan through Claude Code.",
    target: "anthropic-provider",
  };
  const claude = dep(dependencies, "Claude CLI");
  if (!claude)
    return {
      ...row,
      state: dependencyConnectionState(undefined, dependenciesLoading),
    };
  if (!claude.found)
    return {
      ...row,
      state: null,
      detail:
        "Install Claude Code, run `claude auth login` in Terminal, then choose Check again.",
    };
  if (claude.cli_auth_status === "signed_in")
    return { ...row, state: "connected" };
  if (claude.cli_auth_status === "signed_out")
    return {
      ...row,
      state: "sign-in-needed",
      detail: "Run `claude auth login` in Terminal, then choose Check again.",
    };
  return {
    ...row,
    state: "not-checked",
    detail:
      "Run `claude auth status` in Terminal to confirm the sign-in, then choose Check again.",
  };
}

function apiRow({ settings, apiCheck }: ConnectionInputs): ConnectionRow {
  const row = {
    id: "api" as const,
    name: "API key",
    use: "Anthropic, OpenAI, or Gemini. The provider bills each use.",
    target: "anthropic-provider",
  };
  if (settings === undefined) return { ...row, state: "checking" };
  if (!settings)
    return {
      ...row,
      state: "not-checked",
      detail: "Couldn't read your saved keys.",
    };
  const saved = savedApiProviders(settings);
  if (!saved.length) return { ...row, state: null };
  row.target = saved[0].target;
  const names = saved.map((provider) => provider.label).join(", ");
  if (apiCheck?.checking)
    return {
      ...row,
      state: "checking",
      detail: `Contacting ${names}.`,
    };
  if (apiCheck?.verified.length)
    return {
      ...row,
      state: "connected",
      detail: `Verified: ${apiCheck.verified.join(", ")}.${
        apiCheck.failed.length
          ? ` Couldn't verify ${apiCheck.failed.join(", ")}.`
          : ""
      }`,
    };
  if (apiCheck?.failed.length)
    return {
      ...row,
      state: "problem",
      detail: `Couldn't verify ${apiCheck.failed.join(", ")}. Check the key and your network connection, then verify again.`,
    };
  return {
    ...row,
    state: "not-checked",
    detail: `Saved: ${names}. Verify the key before your first review.`,
  };
}

function localRow({
  dependencies,
  dependenciesLoading,
}: ConnectionInputs): ConnectionRow {
  const row = {
    id: "local" as const,
    name: "Local server",
    use: "Ollama, LM Studio, or another server you run.",
    target: "local-provider",
  };
  const local = dep(dependencies, "Local LLM server");
  if (!local)
    return {
      ...row,
      state: dependencyConnectionState(undefined, dependenciesLoading),
    };
  return local.found ? { ...row, state: "connected" } : { ...row, state: null };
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
  if (rows.some((row) => row.state === "connected"))
    return "A model is connected, so reviews and conversations can run.";
  if (rows.some((row) => row.id === "api" && row.state === "not-checked"))
    return "API key saved. Verify it before starting a review.";
  return "Connect at least one model before your first review. The examples need no connection.";
}

/** Names of the connections that are ready to use. */
export function readyConnections(rows: ConnectionRow[]): string[] {
  return rows.filter((row) => row.state === "connected").map((row) => row.name);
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
