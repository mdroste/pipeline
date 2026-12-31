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

function resolveSection(section: SettingsSection): Section {
  if (section === "workspace" || section === "api-keys") return "providers";
  // "llm" opened the review models, which now live under Reviews.
  if (section === "extraction" || section === "llm") return "workflow";
  // A saved or typed route can name a section that no longer exists.
  return SECTION_ORDER.includes(section) ? section : "general";
}

/** The section names, in the sidebar, page titles and search results. */
export const SECTION_INFO: Record<Section, { title: string }> = {
  general: { title: "General" },
  about: { title: "About you" },
  providers: { title: "Models" },
  // The ID predates the label; links and saved routes still use it.
  connections: { title: "Dashboard sources" },
  workflow: { title: "Reviews" },
  conversations: { title: "Conversations" },
  storage: { title: "Data and storage" },
  notifications: { title: "Notifications" },
  advanced: { title: "Advanced" },
  pipeline: { title: "About Pipeline" },
};

export const PROVIDER_LINKS = [
  { id: "default-model", label: "Default model" },
  { id: "anthropic-provider", label: "Claude" },
  { id: "openai-provider", label: "ChatGPT" },
  { id: "google-provider", label: "Gemini" },
  { id: "local-provider", label: "Local models" },
];

/** Every link stays on the Reviews page. */
export const WORKFLOW_LINKS = [
  { id: "workflow-models", label: "Review models" },
  { id: "workflow-execution", label: "Limits and speed" },
  { id: "workflow-extraction", label: "PDF reading" },
  { id: "pangram-account", label: "Pangram" },
  { id: "workflow-history", label: "Review history" },
];

// Targets that moved between sections keep working in links made earlier:
// review models left Models, and review history and the extraction cache left
// Data and storage, for Reviews. Stage targets are the old stage names too.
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
// The welcome card left Advanced for General.
const GENERAL_TARGETS = new Set(["welcome-card"]);

export function sectionForTarget(
  section: SettingsSection,
  target?: string,
): Section {
  if (target && REVIEW_TARGETS.has(target)) return "workflow";
  if (target && ABOUT_TARGETS.has(target)) return "pipeline";
  if (target && GENERAL_TARGETS.has(target)) return "general";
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

/** A target is an element's ID or the name of a control. */
export function findSettingsTarget(requested: string): HTMLElement | null {
  const id = RENAMED_TARGETS[requested] ?? requested;
  const named = (selector: string, name: (element: HTMLElement) => unknown) =>
    Array.from(document.querySelectorAll<HTMLElement>(selector)).find(
      (element) => name(element) === id,
    );
  const label = () =>
    named("label[for]", (element) => element.textContent?.trim()) as
      HTMLLabelElement | undefined;
  return (
    document.getElementById(id) ??
    named("[aria-label]", (element) => element.getAttribute("aria-label")) ??
    document.getElementById(label()?.htmlFor ?? "")
  );
}

export function focusSettingsTarget(requested: string) {
  const target = findSettingsTarget(requested);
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
