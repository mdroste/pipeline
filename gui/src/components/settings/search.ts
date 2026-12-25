import { NAV_RAIL_MODES, readNavRailMode } from "../../lib/navRailPreferences";
import type { EngineStatus } from "../../lib/engineTypes";
import type { Settings } from "../../lib/settingsTypes";
import type { AppPreferences } from "../../lib/appPreferences";
import { TYPEFACE_OPTIONS, typefaceOption } from "../../lib/typefaces";
import {
  COLOR_THEMES,
  themeOption,
  type ThemePreference,
} from "../../lib/theme";
import type { Section } from "./navigation";
import { connectionDescription } from "../../lib/connections";
import {
  defaultConnectionId,
  defaultOrientationAgent,
  defaultParallelAgents,
  defaultMergeAgent,
  defaultSequentialAgent,
} from "../../lib/providers";
import { localModelLabel } from "../../lib/localModels";
import { stageModelSummary } from "../../lib/modelChoice";

export interface SettingsSearchEntry {
  section: Section;
  target: string;
  label: string;
  description: string;
  keywords?: string;
  value: string;
}

const SEARCH_DESCRIPTIONS: Record<string, string> = {
  "general-preferences": "Choose the interface theme and palette.",
  "interface-typeface": "Choose a font for the interface and reading.",
  "interface-scale": "Adjust interface text size.",
  "report-scale": "Set the reading size for reports.",
  "sidebar-mode": "Choose how the sidebar expands.",
  "startup-page": "Choose where to start when Pipeline opens.",
  "guided-setup": "Connect your accounts and try an example review.",
  "dashboard-connections":
    "Manage read-only calendars and issue lists for Dashboard.",
  "about-you-background": "Set the context assistants know about you.",
  "about-you-writing": "Add examples of your writing.",
  "about-you-style": "Set your writing style preferences.",
  "send-shortcut": "Choose the keyboard shortcut for sending messages.",
  "answer-bubbles": "Show assistant answers in softly shaded bubbles.",
  "composer-controls": "Group model and approval controls in one menu.",
  "anthropic-provider": "Connect Claude with an account or API key.",
  "openai-provider": "Connect reviews to OpenAI.",
  "workspace-provider": "Manage your ChatGPT account connection.",
  "local-provider": "Use models on this computer or a server you run.",
  "workflow-models": "Set review defaults and stage exceptions.",
  "default-model": "Choose the default for reviews and new conversations.",
  "review-limits": "Limit review spending, calls, and time.",
  "workflow-extraction": "Choose how Pipeline reads PDF documents.",
  "pangram-account": "Connect your Pangram account with an API key.",
  "dropbox-sync":
    "Keep your projects and conversations in sync across computers.",
  "workspace-research-data": "Back up, restore, or clean up research data.",
};

/** Parser controls that exist only where the graphics engine does. */
export interface ParserControls {
  graphicsCard: boolean;
  processorCores: boolean;
}
export const NO_PARSER_CONTROLS: ParserControls = {
  graphicsCard: false,
  processorCores: false,
};
export function parserControls(engines: EngineStatus[]): ParserControls {
  // Only Windows lists this component, and only Windows reads pages with the
  // processor.
  const graphics = engines.find((engine) => engine.id === "paddleocr-vl-gpu");
  return {
    graphicsCard: Boolean(graphics),
    processorCores: Boolean(graphics),
  };
}

export function settingsSearchEntries(
  s: Settings,
  p: AppPreferences,
  theme: ThemePreference,
  controls: ParserControls = NO_PARSER_CONTROLS,
): SettingsSearchEntry[] {
  const entries: SettingsSearchEntry[] = [];
  const add = (
    section: Section,
    target: string,
    label: string,
    description: string,
    value: unknown,
  ) =>
    entries.push({
      section,
      target,
      label,
      keywords: description,
      description:
        SEARCH_DESCRIPTIONS[target] ??
        (description.includes(",")
          ? `Configure ${label.charAt(0).toLowerCase() + label.slice(1)}.`
          : description),
      value:
        typeof value === "boolean"
          ? value
            ? "On"
            : "Off"
          : String(value ?? "Default"),
    });
  add(
    "connections",
    "dashboard-connections",
    "Dashboard sources",
    "Google Calendar, Trello, iCalendar, GitHub issues, private repositories, fine-grained token, sign-in, calendars, connections",
    "Manage",
  );
  add(
    "general",
    "general-preferences",
    "Appearance",
    `Theme, system, light or dark mode, custom color palette, scheme, ${COLOR_THEMES.map((palette) => palette.name).join(", ")}`,
    themeOption(theme).label,
  );
  add(
    "general",
    "interface-typeface",
    "Typeface",
    `Fonts, typography, reading, serif, ${TYPEFACE_OPTIONS.map((option) => option.label).join(", ")}`,
    typefaceOption(p.typeface).label,
  );
  add(
    "general",
    "interface-scale",
    "Interface text size",
    "Scale, zoom, accessibility",
    `${p.interfaceScale}%`,
  );
  add(
    "general",
    "report-scale",
    "Default report text size",
    "Reading, reports, font, zoom",
    `${p.reportScale}%`,
  );
  add(
    "general",
    "sidebar-mode",
    "Sidebar",
    "Automatic expanded icons navigation width",
    NAV_RAIL_MODES.find((mode) => mode.value === readNavRailMode())!.label,
  );
  add(
    "general",
    "interface-density",
    "Spacing",
    "Comfortable or compact interface density",
    p.density,
  );
  add(
    "general",
    "editor-font",
    "Editor font size",
    "Source files and manuscript editing",
    `${p.editorFontSize} px`,
  );
  add(
    "general",
    "editor-wrap",
    "Wrap long lines",
    "Word wrap in source editors",
    p.editorWrap,
  );
  add(
    "general",
    "startup-page",
    "When Pipeline opens",
    "Startup, restore last project or conversation, Home overview, Dashboard",
    p.startup === "restore"
      ? "Continue where I left off"
      : p.startup === "dashboard"
        ? "Dashboard"
        : "Home overview",
  );
  add(
    "general",
    "guided-setup",
    "Guided setup",
    "Get started, set up Pipeline, check connections, PDF parser, Full Parser, research tools, Stata, R, Python, TeX, example review, example project",
    "Set up Pipeline",
  );
  add(
    "about",
    "about-you-background",
    "Background",
    "About me, bio, profile, field, discipline, methods, audience, preferences, memory, what assistants know about you",
    "",
  );
  add(
    "about",
    "about-you-writing",
    "Your writing",
    "Past papers, writing samples, publications, voice, style, examples",
    "",
  );
  add(
    "about",
    "about-you-style",
    "Style notes",
    "Writing style, voice, tone, prose, house style, how I write",
    "",
  );
  add(
    "conversations",
    "answer-bubbles",
    "Show answer bubbles",
    "Chat, messages, assistant responses, background, rounded borders, appearance, layout",
    p.answerBubbles,
  );
  add(
    "conversations",
    "send-shortcut",
    "Send message with",
    "Enter, Command, Ctrl, keyboard shortcut",
    p.sendShortcut === "enter" ? "Enter" : "Command/Ctrl+Enter",
  );
  add(
    "conversations",
    "composer-controls",
    "Combine model settings in one menu",
    "Message box, composer, provider, model, thinking, effort, tool approvals, separate selectors",
    p.composerControls === "combined",
  );
  add(
    "conversations",
    "conversation-titles",
    "Conversation titles",
    "Automatically name conversations; title model and thinking level",
    "",
  );
  add(
    "providers",
    "anthropic-provider",
    "Anthropic connection",
    "Claude account, subscription, API key, Claude plan notice, Anthropic terms",
    `${s.claude_access_mode} · ${s.anthropic_api_key ? "Key saved" : "No API key"}`,
  );
  add(
    "providers",
    "openai-provider",
    "OpenAI for reviews",
    "ChatGPT account, subscription, API key",
    `${s.codex_access_mode} · ${s.openai_api_key ? "Key saved" : "No API key"}`,
  );
  add(
    "providers",
    "workspace-provider",
    "ChatGPT account",
    "ChatGPT sign-in, account, models, usage limits",
    "",
  );
  add(
    "providers",
    "google-provider",
    "Google connection",
    "Gemini API key",
    s.google_api_key ? "API key saved" : "API key required",
  );
  add(
    "providers",
    "local-provider",
    "Local models",
    "Local server, Ollama, LM Studio, llama.cpp, OpenAI-compatible server, local model, endpoint, API key",
    localModelLabel(s.local_model) || "No model selected",
  );
  // The control exists only with a subscription connection.
  if (s.codex_access_mode !== "api")
    add(
      "providers",
      "Reviews connection",
      "Reviews connection",
      "Standard or terminal sign-in, Codex App Server, legacy Codex CLI, compatibility",
      s.codex_backend === "legacy_cli"
        ? "Terminal sign-in (older)"
        : "Standard",
    );
  add(
    "workflow",
    "workflow-models",
    "Review models",
    "Default review model, second opinion, stage exceptions, reading the document, specialist reviewers, combining reviewer findings, follow-up steps, document bundle preparation, parallel steps, combine results, sequential steps, provider, thinking, reasoning",
    "",
  );
  for (const [label, target, agents, models, efforts] of [
    [
      "Reading the document",
      "Reading the document providers",
      [defaultOrientationAgent(s)],
      s.default_orientation_model_overrides,
      s.default_orientation_effort_overrides,
    ],
    [
      "Specialist reviewers",
      "Specialist reviewers providers",
      defaultParallelAgents(s),
      s.default_parallel_model_overrides,
      s.default_parallel_effort_overrides,
    ],
    [
      "Combining reviewer findings",
      "Combining reviewer findings providers",
      [defaultMergeAgent(s)],
      s.default_merge_model_overrides,
      s.default_merge_effort_overrides,
    ],
    [
      "Follow-up steps",
      "Follow-up steps providers",
      [defaultSequentialAgent(s)],
      s.default_sequential_model_overrides,
      s.default_sequential_effort_overrides,
    ],
  ] as const) {
    const value = agents
      .map((agent) => stageModelSummary(s, agent, models, efforts, {}))
      .join("; ");
    add(
      "workflow",
      target,
      label,
      "Review stage provider, model, and thinking level",
      value,
    );
  }
  add(
    "workflow",
    "usage-limit-fallback",
    "Continue after an account usage limit",
    "Backup provider, fallback, subscription window, API quota, credits",
    s.usage_limit_fallback_agent || "Off",
  );
  add(
    "providers",
    "default-model",
    "Default model",
    "Preferred provider, connection, model, thinking, effort, reviews and new conversations",
    connectionDescription(defaultConnectionId(s)).label,
  );
  add(
    "workflow",
    "Model calls at once",
    "Model calls at once",
    "Concurrent agents, execution concurrency, parallel workers",
    s.max_workers,
  );
  add(
    "workflow",
    "Step time limit",
    "Step time limit",
    "Timeout, maximum time for a model call",
    `${s.step_timeout_secs / 60} minutes`,
  );
  add(
    "workflow",
    "Step retries",
    "Step retries",
    "Retry failed calls",
    s.max_retries,
  );
  add(
    "workflow",
    "max-concurrent-reviews",
    "Reviews at once",
    "Simultaneous reviews, queue, concurrency, parallel reviews",
    s.max_concurrent_reviews ?? 2,
  );
  add(
    "workflow",
    "review-limits",
    "Review limits",
    "Cost limit, spending cap, budget, maximum calls, time limit, stop a review",
    [
      s.review_max_cost_usd ? `$${s.review_max_cost_usd}` : "",
      s.review_max_calls ? `${s.review_max_calls} calls` : "",
      s.review_max_minutes ? `${s.review_max_minutes} minutes` : "",
    ]
      .filter(Boolean)
      .join(" · ") || "No limits",
  );
  add(
    "workflow",
    "review-reader",
    "Document read limits",
    "Advanced reader settings, checking findings, validation, pages, equations, images",
    `${s.review_max_reads ?? 128} per call · ${s.review_validation_max_reads ?? 256} for validation`,
  );
  add(
    "workflow",
    "workflow-extraction",
    "PDF extraction",
    "OCR, document reading, extraction method, Full Parser, PaddleOCR, pdftotext",
    s.pdf_extractor,
  );
  add(
    "workflow",
    "pangram-account",
    "Pangram",
    "AI detection, AI-generated text, detector, API key, credits",
    "",
  );
  add(
    "workflow",
    "PDF extraction time limit",
    "Extraction time limit",
    "Time budget, timeout for reading a complete PDF",
    `${s.pdf_extraction_timeout_secs / 60} minutes`,
  );
  add(
    "workflow",
    "Compare with the previous report",
    "Compare with the previous report",
    "Revision reconciliation, addressed, remaining and new concerns between revisions",
    s.auto_revision_reconciliation,
  );
  add(
    "storage",
    "general-storage",
    "Research data folder",
    "Storage directory, restart, active and pending folder",
    "",
  );
  add(
    "storage",
    "dropbox-sync",
    "Dropbox sync",
    "Sync projects, conversations, documents, workspace layouts across computers; conflicts, offline folders, resume workspace",
    "",
  );
  add(
    "storage",
    "workspace-research-data",
    "Research backups & cleanup",
    "Backup, restore archive, conversations, retention, disk usage, Trash",
    "",
  );
  add(
    "workflow",
    "Maximum saved reports",
    "Maximum saved reports",
    "Report history retention, cleanup, Trash",
    s.max_saved_runs || "Unlimited",
  );
  add(
    "workflow",
    "Review history size limit in GB",
    "Report history size limit",
    "Retention, disk usage, cleanup",
    s.max_saved_run_bytes ? `${s.max_saved_run_bytes / 1e9} GB` : "Unlimited",
  );
  add(
    "workflow",
    "storage-cache",
    "Reuse earlier PDF extractions",
    "Extraction cache, temporary PDF data, avoid repeating extraction",
    s.reuse_pdf_extraction_cache,
  );
  for (const [key, label, description] of [
    [
      "notifyCompletion",
      "Work completed",
      "Reply, review, batch and automation completion notifications",
    ],
    ["notifyFailure", "Failures", "Error notifications"],
    [
      "notifyAttention",
      "Attention required",
      "Approval, input and research check notifications",
    ],
    [
      "suppressFocused",
      "Quiet while I’m using Pipeline",
      "Suppress notifications when focused",
    ],
    ["notificationSound", "Play a sound", "Notification audio tone"],
    [
      "desktopNotifications",
      "Desktop notifications",
      "System notification permission",
    ],
  ] as const)
    add(
      "notifications",
      key === "notificationSound"
        ? "notification-sound"
        : key === "desktopNotifications"
          ? "desktop-notifications"
          : key,
      label,
      description,
      p[key],
    );
  add(
    "advanced",
    "Verbose console logging",
    "Verbose console logging",
    "Diagnostics, commands, subprocess output",
    s.verbose_logging,
  );
  add(
    "advanced",
    "welcome-card",
    "Welcome card",
    "Show the welcome again, first launch, provider terms, Claude plan notice",
    "",
  );
  add(
    "pipeline",
    "app-version",
    "Version & updates",
    "About Pipeline, check for update, automatic updates, download, release notes",
    "",
  );
  add(
    "advanced",
    "command-line-tools",
    "Command-line tools",
    "CLI, terminal, scripts, install command, PATH, repair, uninstall",
    "",
  );
  add(
    "advanced",
    "workspace-diagnostics",
    "Installed tools",
    "Diagnostics, capabilities, Git, LaTeX, PDF tools, Stata",
    "",
  );
  const parser = [
    ["Concurrent pages", "Concurrent pages", "paddle_page_concurrency"],
    ["Image batch size", "Image batch size", "paddle_mtmd_batch_tokens"],
    ["Maximum page output", "Maximum page output", "paddle_max_output_tokens"],
    ["Page retries", "Page retries", "paddle_page_retries"],
    ["Flash Attention", "Flash Attention", "paddle_flash_attention"],
    [
      "Layout detection and reading order",
      "Layout detection and reading order",
      "paddle_full_layout_detection",
    ],
    [
      "Layout confidence threshold",
      "Layout confidence threshold",
      "paddle_full_layout_threshold",
    ],
    [
      "Remove overlapping regions",
      "Remove overlapping regions",
      "paddle_full_layout_nms",
    ],
    [
      "Overlapping layout boxes",
      "Overlapping layout boxes",
      "paddle_full_layout_merge_bboxes_mode",
    ],
    [
      "Merge split regions",
      "Merge split regions",
      "paddle_full_merge_layout_blocks",
    ],
    [
      "Read text inside images",
      "Read text inside images",
      "paddle_full_ocr_image_blocks",
    ],
    [
      "Save regions as Markdown",
      "Save regions as Markdown",
      "paddle_full_format_block_content",
    ],
    [
      "Merge tables across pages",
      "Merge tables across pages",
      "paddle_full_merge_tables",
    ],
    ["Fix heading levels", "Fix heading levels", "paddle_full_relevel_titles"],
    [
      "Keep equation numbers",
      "Keep equation numbers",
      "paddle_full_show_formula_numbers",
    ],
  ] as const;
  // Technical names stay searchable behind the plain labels.
  const parserTerms: Partial<Record<(typeof parser)[number][2], string>> = {
    paddle_mtmd_batch_tokens: ", vision encoder",
    paddle_full_layout_nms: ", NMS, suppress layout detections",
    paddle_full_merge_layout_blocks: ", layout blocks",
    paddle_full_format_block_content: ", format block content",
    paddle_full_relevel_titles: ", relevel titles",
    paddle_full_show_formula_numbers: ", formula numbers",
  };
  const describe = (terms = "") =>
    `Full Parser tuning, advanced PDF extraction, PaddleOCR${terms}`;
  for (const [target, label, key] of parser)
    add("workflow", target, label, describe(parserTerms[key]), s[key]);
  if (controls.graphicsCard)
    add(
      "workflow",
      "Use graphics card",
      "Use graphics card",
      describe(),
      s.paddle_use_gpu,
    );
  if (controls.processorCores)
    add(
      "workflow",
      "Processor cores",
      "Processor cores",
      describe(),
      s.paddle_cpu_threads,
    );
  return entries;
}

export function searchSettings(entries: SettingsSearchEntry[], query: string) {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return words.length
    ? entries.filter((entry) =>
        words.every((word) =>
          `${entry.label} ${entry.description} ${entry.keywords ?? ""} ${entry.value}`
            .toLowerCase()
            .includes(word),
        ),
      )
    : [];
}
