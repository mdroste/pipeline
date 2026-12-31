import Button from "../ui/Button";
import { useEffect, useState } from "react";
import { harnessClient } from "../lib/workbench/harnessClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import type {
  EffectiveHarness,
  HarnessModule,
  InstructionSection,
} from "../lib/workbench/harnessTypes";
import Fold from "../ui/Fold";
import Spinner from "../ui/Spinner";
import Notice from "../ui/Notice";
import { moduleName } from "./harness-editor/harnessCopy";
import { isMac } from "../lib/platform";
import type { ConversationProvider } from "../lib/workspaceProviders";

/** The researcher's own words. They start open; Pipeline's text starts closed. */
const OWN_SECTIONS = new Set([
  "about_researcher",
  "field_conventions",
  "own_writing",
]);

const pre =
  "max-h-64 overflow-auto whitespace-pre-wrap break-words font-sans text-ui-meta leading-relaxed text-ink";

/** The instructions sent with the next message, in order. The sources among
 * them have a place of their own below. */
function sentInstructions(harness: EffectiveHarness): InstructionSection[] {
  const base = harness.preset.baseInstructions;
  return [
    ...(base ? [{ id: "base", label: "Base prompt", text: base }] : []),
    ...(harness.instructionSections ?? [])
      .filter((section) => section.id !== "context")
      .map((section) => ({
        ...section,
        label:
          section.id === "preset"
            ? `Assistant profile: ${harness.preset.name}`
            : section.id === "recipe"
              ? section.label.replace(/^Recipe: /, "Guided task: ")
              : section.label,
      })),
  ];
}

/** What the assistant can use besides its profile's modules, by the names the
 * settings use. ChatGPT and Claude Code bring their own command tool, which
 * the harness does not list. */
function sharedTools(
  harness: EffectiveHarness,
  runtime: ConversationProvider,
): string[] {
  const has = (name: string) =>
    harness.dynamicTools.some((tool) => tool.name === name);
  const claude = runtime === "claude" || runtime === "claude-code-api";
  return [
    has("project_edit")
      ? "Read and edit project files"
      : has("project_read") && "Read project files",
    harness.webSearch && "Web search",
    has("shell") || runtime === "codex" || (claude && isMac)
      ? "Commands"
      : claude && "Commands, where this computer can run them",
  ].filter((name): name is string => Boolean(name));
}

/** What Pipeline adds to the next message: the tools that are on, every
 * instruction, and the sources. The connection's own built-in prompt, the
 * conversation so far and the message itself are sent too, and not shown.
 * Nothing here is read until the researcher opens it. */
export default function WorkspaceContextInspector({
  sessionId,
  runtime,
  onOpenSettings,
}: {
  sessionId: string | null;
  runtime: ConversationProvider;
  onOpenSettings: () => void;
}) {
  const [harness, setHarness] = useState<EffectiveHarness | null>(null);
  const [modules, setModules] = useState<HarnessModule[]>([]);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setError(null);
    if (!sessionId) return;
    let stale = false;
    setHarness(null);
    // The catalog only names the tools, and its names are the same everywhere.
    Promise.all([
      harnessClient.effectiveHarness(sessionId),
      harnessClient.harnessCatalog(null),
    ])
      .then(([loaded, catalog]) => {
        if (stale) return;
        setModules(catalog.modules);
        setHarness(loaded);
      })
      .catch((cause) => {
        if (!stale) setError(workbenchErrorMessage(cause));
      });
    return () => {
      stale = true;
    };
  }, [sessionId]);
  const name = (id: string) => {
    const module = modules.find((candidate) => candidate.id === id);
    return module ? moduleName(module) : id;
  };
  const enabled = harness
    ? [...sharedTools(harness, runtime), ...harness.enabledModules.map(name)]
    : [];
  // What the profile asks for and this conversation can't have.
  const unavailable = (harness?.unavailableModules ?? []).map((id) => ({
    id,
    reasons:
      harness?.moduleAvailability?.find((module) => module.id === id)
        ?.reasons ?? [],
  }));
  const instructions = harness ? sentInstructions(harness) : [];
  return (
    <section
      className="workspace-simple-inspector"
      aria-label="What the assistant sees"
    >
      {!sessionId ? (
        <p className="text-ui-meta text-ink-muted">
          Start a conversation to inspect its context.
        </p>
      ) : error ? (
        <Notice role="alert" tone="error">
          {error}
        </Notice>
      ) : !harness ? (
        <Spinner inline label="Assembling context…" />
      ) : (
        <div className="space-y-3 overflow-y-auto text-ui-meta">
          <div>
            <h3 className="font-semibold text-ink">Tools</h3>
            {enabled.length > 0 ? (
              <ul className="mt-1 list-disc pl-4 text-ink-muted">
                {enabled.map((tool) => (
                  <li key={tool}>{tool}</li>
                ))}
              </ul>
            ) : (
              <p className="mt-1 text-ink-muted">None</p>
            )}
          </div>
          {unavailable.length > 0 && (
            <div>
              <h3 className="font-semibold text-ink">Not available</h3>
              <ul className="mt-1 list-disc pl-4 text-ink-muted">
                {unavailable.map((m) => (
                  <li key={m.id}>
                    {name(m.id)}
                    {m.reasons.length > 0 && `: ${m.reasons.join(" ")}`}
                  </li>
                ))}
              </ul>
            </div>
          )}
          {instructions.length > 0 && (
            <div>
              <h3 className="pb-1 font-semibold">Instructions</h3>
              {instructions.map((section) => (
                <Fold
                  key={section.id}
                  title={section.label}
                  open={OWN_SECTIONS.has(section.id)}
                >
                  <pre className={pre}>{section.text}</pre>
                </Fold>
              ))}
            </div>
          )}
          <div className="border-t border-line pt-3">
            <h3 className="font-semibold text-ink">
              Sources{harness.contextTruncated ? " (shortened to fit)" : ""}
            </h3>
            {harness.contextPreview ? (
              <pre className={`${pre} mt-1 py-2`}>{harness.contextPreview}</pre>
            ) : (
              <p className="mt-1 text-ink-muted">
                No sources yet. Use + below the message box to add one.
              </p>
            )}
          </div>
          <Button variant="link" onClick={onOpenSettings}>
            Assistant settings
          </Button>
        </div>
      )}
    </section>
  );
}
