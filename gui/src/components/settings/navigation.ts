export type Section =
  | "general"
  | "about"
  | "providers"
  | "connections"
  | "conversations"
  | "workflow"
  | "storage"
  | "notifications"
  | "advanced"
  | "pipeline";
// Keep existing entry points (dependency repair and Workspace sign-in) working.
export type SettingsSection =
  Section | "workspace" | "llm" | "api-keys" | "extraction";

/** Sidebar order: accounts first, then how each kind of work behaves. */
export const SECTION_ORDER: readonly Section[] = [
  "general",
  "providers",
  "about",
  "conversations",
  "workflow",
  "connections",
  "storage",
  "notifications",
  "advanced",
  "pipeline",
];

export function resolveSection(section: SettingsSection): Section {
  if (section === "workspace" || section === "api-keys") return "providers";
  // "llm" opened the review models, which now live under Reviews.
  if (section === "extraction" || section === "llm") return "workflow";
  // A saved or typed route can name a section that no longer exists.
  return SECTION_ORDER.includes(section) ? section : "general";
}

/** Every section has a title and a one-line description of what it holds. */
export const SECTION_INFO: Record<
  Section,
  { title: string; description: string }
> = {
  general: {
    title: "General",
    description: "Theme, text size, editor, and what opens at startup.",
  },
  about: {
    title: "About you",
    description: "Background, writing samples, and style notes for assistants.",
  },
  providers: {
    title: "Models",
    description:
      "Sign in to the model accounts Pipeline uses and choose the default model.",
  },
  // The ID predates the label; links and saved routes still use it.
  connections: {
    title: "Dashboard sources",
    description: "Read-only calendars and issue lists shown on Dashboard.",
  },
  workflow: {
    title: "Reviews",
    description:
      "How reviews choose models, read PDFs, and keep history. A workflow can override these.",
  },
  conversations: {
    title: "Conversations",
    description: "Message layout, send shortcut, and automatic titles.",
  },
  storage: {
    title: "Data & Storage",
    description: "Where research data lives, sync, backups, and cleanup.",
  },
  notifications: {
    title: "Notifications",
    description: "When and how Pipeline tells you that work has finished.",
  },
  advanced: {
    title: "Advanced",
    description:
      "Diagnostics, research tools on this computer, and command-line tools.",
  },
  pipeline: {
    title: "About Pipeline",
    description: "Version, updates, and licenses.",
  },
};

export const PROVIDER_LINKS = [
  { id: "default-model", label: "Default model" },
  { id: "anthropic-provider", label: "Anthropic" },
  { id: "openai-provider", label: "OpenAI" },
  { id: "google-provider", label: "Google" },
  { id: "local-provider", label: "Local server" },
];

/** Every link stays on the Reviews page. */
export const WORKFLOW_LINKS = [
  { id: "workflow-models", label: "Review models" },
  { id: "workflow-execution", label: "Limits & speed" },
  { id: "workflow-extraction", label: "PDF extraction" },
  { id: "pangram-account", label: "Pangram" },
  { id: "review-comparison", label: "Revision comparison" },
  { id: "workflow-history", label: "Review history" },
];

// Targets that moved between sections keep working in links made earlier:
// review models left Models, and review history and the extraction cache left
// Data & Storage, for Reviews. Stage targets are the old stage names too.
const REVIEW_TARGETS = new Set([
  "workflow-models",
  "usage-limit-fallback",
  "workflow-history",
  "storage-cache",
  "Maximum saved reports",
  "Review history size limit in GB",
  "Document bundle preparation providers",
  "Parallel steps providers",
  "Combine results providers",
  "Sequential steps providers",
  "Reading the document providers",
  "Specialist reviewers providers",
  "Combining reviewer findings providers",
  "Follow-up steps providers",
]);
const ABOUT_TARGETS = new Set(["app-version"]);

export function sectionForTarget(
  section: SettingsSection,
  target?: string,
): Section {
  if (target && REVIEW_TARGETS.has(target)) return "workflow";
  if (target && ABOUT_TARGETS.has(target)) return "pipeline";
  return resolveSection(section);
}

/** Old targets name a control by its former label. */
const RENAMED_TARGETS: Record<string, string> = {
  "Document bundle preparation providers": "Reading the document providers",
  "Parallel steps providers": "Specialist reviewers providers",
  "Combine results providers": "Combining reviewer findings providers",
  "Sequential steps providers": "Follow-up steps providers",
  "Reviews Codex backend": "Reviews connection",
  "PaddleOCR-VL processor cores": "Processor cores",
  "PaddleOCR-VL concurrent pages": "Concurrent pages",
  "PaddleOCR-VL image batch size": "Image batch size",
  "PaddleOCR-VL maximum page output": "Maximum page output",
  "PaddleOCR-VL page retries": "Page retries",
  "PaddleOCR-VL Flash Attention": "Flash Attention",
  "PaddleOCR-VL layout confidence threshold": "Layout confidence threshold",
  "PaddleOCR-VL overlapping layout boxes": "Overlapping layout boxes",
};

export function focusSettingsTarget(requested: string) {
  const id = RENAMED_TARGETS[requested] ?? requested;
  const target =
    document.getElementById(id) ??
    Array.from(document.querySelectorAll<HTMLElement>("[aria-label]")).find(
      (element) => element.getAttribute("aria-label") === id,
    );
  if (!target) return;
  let ancestor: HTMLElement | null = target;
  while (ancestor) {
    if (ancestor instanceof HTMLDetailsElement) ancestor.open = true;
    ancestor = ancestor.parentElement;
  }
  const control = target.matches("input,select,button,textarea")
    ? target
    : target.querySelector<HTMLElement>(
        "input:not([disabled]),select:not([disabled]),button:not([disabled]),summary",
      );
  (control ?? target).focus({ preventScroll: true });
  target.scrollIntoView?.({ block: "center" });
}
