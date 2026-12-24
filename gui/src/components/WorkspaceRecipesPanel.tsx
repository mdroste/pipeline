import { useCallback, useEffect, useId, useState, type ReactNode } from "react";
import { conversationClient } from "../lib/workbench/conversationClient";
import { executionClient } from "../lib/workbench/executionClient";
import { recipeClient } from "../lib/workbench/recipeClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { confirmDialog, promptDialog } from "./DialogService";
import type {
  ConversationSnapshot,
  SessionSnapshot,
} from "../lib/workbench/sessionTypes";
import type {
  RecipeInputCheck,
  RecipeRun,
  ResearchRecipe,
} from "../lib/workbench/releaseTypes";
import type { ResearchExecution } from "../lib/workbench/executionTypes";
import Button from "../ui/Button";
import Checkbox from "../ui/Checkbox";
import { input } from "../ui/classes";
import Tag from "../ui/Tag";
import Select from "../ui/Select";
import { conversationProvider } from "../lib/workspaceProviders";
import { assistantLabel } from "../lib/secondModel";
import { accessLabel } from "./workspace/conversationAccess";

function operation(prefix: string) {
  return `${prefix}-${crypto.randomUUID()}`;
}

function lines(value: string) {
  return value
    .split("\n")
    .map((item) => item.trim())
    .filter(Boolean);
}

type AccessMode = "inspect" | "edit";
const ACCESS_OPTIONS: { value: AccessMode; label: string }[] = [
  { value: "inspect", label: "Read only" },
  { value: "edit", label: "Allow edits" },
];

/** The recipe form's access choice; the form reads it as "mode". */
function SuggestedAccessField({ initial }: { initial: AccessMode }) {
  const [mode, setMode] = useState(initial);
  const labelId = useId();
  return (
    <div className="space-y-1 text-ui-label">
      <span id={labelId} className="block">
        Suggested access
      </span>
      <Select
        labelledBy={labelId}
        value={mode}
        onChange={setMode}
        className="w-full"
        options={ACCESS_OPTIONS}
      />
      <input type="hidden" name="mode" value={mode} />
    </div>
  );
}

/**
 * A guided task suggests reading or editing; the composer's Access selector
 * names what that means with the conversation's approvals.
 */
function accessName(
  mode: AccessMode,
  overrides: Record<string, unknown>,
): string {
  const runtime = conversationProvider(overrides.runtime);
  return accessLabel({ ...overrides, mode }, runtime, assistantLabel(runtime))!;
}

/** Asks before a guided task changes this conversation's access. */
function confirmRecipeAccess(
  suggested: AccessMode,
  overrides: Record<string, unknown>,
  current?: AccessMode,
) {
  const next = accessName(suggested, overrides);
  const keep = current ? accessName(current, overrides) : "current access";
  return confirmDialog(
    suggested === "edit"
      ? `This guided task works best when assistants can change files. Switch this conversation to ${next}?`
      : "This guided task works best with Read only. Switch this conversation to Read only? Assistants can then read project files but not change them.",
    {
      title: "Change access for this guided task?",
      confirmLabel: `Switch to ${next}`,
      cancelLabel: `Keep ${keep}`,
    },
  );
}

/**
 * Overrides for a conversation that leaves its recipe. When the recipe set the
 * Access mode and nobody changed it since, the earlier mode comes back.
 */
function withoutRecipe(current: Record<string, unknown>) {
  const {
    recipeId: _recipe,
    recipePriorMode: prior,
    recipeSetMode: set,
    ...overrides
  } = current;
  if (set !== undefined && overrides.mode === set) {
    if (typeof prior === "string") overrides.mode = prior;
    else delete overrides.mode;
  }
  return overrides;
}

interface WorkspaceRecipesPanelProps {
  snapshot: ConversationSnapshot;
  /** The Access mode this conversation resolves to now, when known. */
  effectiveMode?: AccessMode;
  onSnapshot: (snapshot: SessionSnapshot) => void;
  onError: (message: string) => void;
}

const countLabel = (count: number, one: string) =>
  `${count} ${count === 1 ? one : `${one}s`}`;

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="block space-y-1 text-ui-label">
      <span>{label}</span>
      {children}
    </label>
  );
}

export default function WorkspaceRecipesPanel({
  snapshot,
  effectiveMode,
  onSnapshot,
  onError,
}: WorkspaceRecipesPanelProps) {
  const workspaceId = snapshot.session.workspaceId;
  const [recipes, setRecipes] = useState<ResearchRecipe[]>([]);
  const [runs, setRuns] = useState<RecipeRun[]>([]);
  const [executions, setExecutions] = useState<ResearchExecution[]>([]);
  const [checks, setChecks] = useState<RecipeInputCheck[]>([]);
  const [selectedId, setSelectedId] = useState("");
  const [recordedChecks, setRecordedChecks] = useState<
    Record<string, string[]>
  >({});
  const [unresolvedIssues, setUnresolvedIssues] = useState<
    Record<string, string>
  >({});
  const [busy, setBusy] = useState(false);
  const recipeLabelId = useId();

  const load = useCallback(async () => {
    if (!workspaceId) {
      setRecipes([]);
      setRuns([]);
      setExecutions([]);
      setSelectedId("");
      return;
    }
    const [nextRecipes, nextRuns, nextExecutions] = await Promise.all([
      recipeClient.listRecipes(workspaceId),
      recipeClient.listRecipeRuns(snapshot.session.id),
      executionClient.listExecutions(workspaceId),
    ]);
    setRecipes(nextRecipes);
    setRuns(nextRuns);
    setExecutions(nextExecutions);
    const activeRecipe =
      typeof snapshot.session.overrides.recipeId === "string"
        ? snapshot.session.overrides.recipeId
        : "";
    setSelectedId((current) => {
      if (nextRecipes.some((recipe) => recipe.id === current)) return current;
      if (nextRecipes.some((recipe) => recipe.id === activeRecipe))
        return activeRecipe;
      return nextRecipes[0]?.id ?? "";
    });
  }, [snapshot.session.id, snapshot.session.overrides.recipeId, workspaceId]);

  useEffect(() => {
    void load().catch((cause) => onError(workbenchErrorMessage(cause)));
  }, [load, onError]);

  useEffect(() => {
    // Checks belong to one recipe, so a slower answer for an earlier choice
    // must not replace the ones for the recipe selected now.
    setChecks([]);
    if (!workspaceId || !selectedId) return;
    let stale = false;
    void recipeClient
      .checkRecipeInputs(snapshot.session.id, selectedId)
      .then((next) => {
        if (!stale) setChecks(next);
      })
      .catch((cause) => {
        if (!stale) onError(workbenchErrorMessage(cause));
      });
    return () => {
      stale = true;
    };
  }, [onError, selectedId, snapshot.session.id, workspaceId]);

  const act = async (action: () => Promise<void>) => {
    setBusy(true);
    try {
      await action();
      await load();
    } catch (cause) {
      onError(workbenchErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  };

  // Overrides are built from the latest session, so a setting changed in
  // another panel since this one rendered is kept.
  const latestSession = () =>
    conversationClient.sessionSnapshot(snapshot.session.id);
  const patchSession = async (
    latest: SessionSnapshot,
    overrides: Record<string, unknown>,
  ) => {
    const updated = await conversationClient.updateSession({
      sessionId: latest.session.id,
      expectedRevision: latest.session.revision,
      operationId: operation("recipe-session"),
      overrides,
    });
    onSnapshot({
      ...latest,
      session: updated.record,
      sequence: updated.sequence,
    });
  };

  const selected = recipes.find((recipe) => recipe.id === selectedId);

  if (!workspaceId) {
    return (
      <p className="text-xs text-warning">
        Move this conversation to a project to use research recipes.
      </p>
    );
  }

  return (
    <div className="space-y-4">
      <div>
        <span id={recipeLabelId} className="text-ui-label font-medium">
          Guided task
        </span>
        <Select
          labelledBy={recipeLabelId}
          value={selectedId}
          onChange={setSelectedId}
          className="mt-1 w-full"
          options={recipes.map((recipe) => ({
            value: recipe.id,
            label: `${recipe.name} · v${recipe.version}${
              recipe.builtIn ? "" : " · custom"
            }`,
          }))}
        />
      </div>

      {selected && (
        <div className="rounded border bg-surface p-3">
          <p className="text-xs">{selected.description}</p>
          <div className="mt-2 flex flex-wrap gap-1">
            <Tag>
              Suggested access:{" "}
              {accessName(
                selected.suggestedPermissionMode,
                snapshot.session.overrides,
              )}
            </Tag>
            {selected.expectedChecks.map((check) => (
              <Tag key={check}>{check.replaceAll("_", " ")}</Tag>
            ))}
          </div>
        </div>
      )}

      <div className="space-y-1">
        {checks.map((check) => (
          <div
            key={check.input}
            className={`rounded-ui-sm border border-line p-2 text-ui-label ${check.available ? "text-success" : "text-warning"}`}
          >
            <span className="font-medium">
              {check.available ? "Ready" : "Missing"}:{" "}
              {check.input.replaceAll("_", " ")}
            </span>
            <span className="block text-ui-meta opacity-80">
              {check.detail}
            </span>
          </div>
        ))}
      </div>

      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          disabled={!selected || busy}
          onClick={() =>
            void act(async () => {
              const nextChecks = await recipeClient.checkRecipeInputs(
                snapshot.session.id,
                selected!.id,
              );
              setChecks(nextChecks);
              const latest = await latestSession();
              const current = latest.session.overrides;
              const overrides: Record<string, unknown> = {
                ...current,
                recipeId: selected!.id,
              };
              const suggested = selected!.suggestedPermissionMode;
              const mode =
                current.mode === "inspect" || current.mode === "edit"
                  ? current.mode
                  : effectiveMode;
              if (
                suggested !== mode &&
                (await confirmRecipeAccess(suggested, current, mode))
              ) {
                // Remember the mode from before the first recipe changed it,
                // so Disable recipe can put it back.
                if (!("recipePriorMode" in current))
                  overrides.recipePriorMode =
                    typeof current.mode === "string" ? current.mode : null;
                overrides.mode = suggested;
                overrides.recipeSetMode = suggested;
              }
              await patchSession(latest, overrides);
              await recipeClient.startRecipe({
                sessionId: snapshot.session.id,
                recipeId: selected!.id,
                operationId: operation("recipe-run"),
              });
            })
          }
          variant="primary"
        >
          Use in this conversation
        </Button>
        <Button
          size="sm"
          disabled={!selected || busy}
          onClick={() =>
            void act(async () => {
              const name = (
                await promptDialog(
                  "The copy is saved as a custom guided task you can edit.",
                  {
                    title: "Copy guided task",
                    label: "Name for the copy",
                    defaultValue: `${selected!.name} copy`,
                    confirmLabel: "Create copy",
                  },
                )
              )?.trim();
              if (!name) return;
              const created = await recipeClient.cloneRecipe({
                workspaceId,
                sourceRecipeId: selected!.id,
                name,
              });
              setSelectedId(created.id);
            })
          }
        >
          Copy and edit
        </Button>
        <Button
          size="sm"
          disabled={busy || !snapshot.session.overrides.recipeId}
          onClick={() =>
            void act(async () => {
              const latest = await latestSession();
              await patchSession(
                latest,
                withoutRecipe(latest.session.overrides),
              );
            })
          }
        >
          Turn off guided task
        </Button>
      </div>

      {selected && !selected.builtIn && (
        <details>
          <summary className="cursor-pointer text-ui-label font-semibold">
            Edit custom guided task
          </summary>
          <form
            // Remount per recipe and revision so uncontrolled fields never
            // carry another recipe's values into this save.
            key={`${selected.id}:${selected.revision}`}
            className="mt-2 space-y-3"
            onSubmit={(event) => {
              event.preventDefault();
              const data = new FormData(event.currentTarget);
              void act(async () => {
                await recipeClient.updateRecipe({
                  recipeId: selected.id,
                  expectedRevision: selected.revision,
                  name: String(data.get("name")),
                  description: String(data.get("description")),
                  instructions: String(data.get("instructions")),
                  requiredInputs: lines(String(data.get("requiredInputs"))),
                  requiredTools: lines(String(data.get("requiredTools"))),
                  suggestedPermissionMode: String(data.get("mode")) as
                    "inspect" | "edit",
                  expectedChecks: lines(String(data.get("expectedChecks"))),
                });
              });
            }}
          >
            <Field label="Name">
              <input
                name="name"
                defaultValue={selected.name}
                className={input}
              />
            </Field>
            <Field label="Description">
              <textarea
                name="description"
                defaultValue={selected.description}
                rows={2}
                className={input}
              />
            </Field>
            <Field label="Instructions">
              <textarea
                name="instructions"
                defaultValue={selected.instructions}
                rows={7}
                className={input}
              />
            </Field>
            <Field label="Required inputs (one per line)">
              <textarea
                name="requiredInputs"
                defaultValue={selected.requiredInputs.join("\n")}
                rows={3}
                className={input}
              />
            </Field>
            <Field label="Required tools (one per line)">
              <textarea
                name="requiredTools"
                defaultValue={selected.requiredTools.join("\n")}
                rows={3}
                className={input}
              />
            </Field>
            <Field label="Expected checks (one per line)">
              <textarea
                name="expectedChecks"
                defaultValue={selected.expectedChecks.join("\n")}
                rows={4}
                className={input}
              />
            </Field>
            <SuggestedAccessField initial={selected.suggestedPermissionMode} />
            <Button type="submit" variant="primary">
              Save guided task
            </Button>
          </form>
        </details>
      )}

      <section>
        <h3 className="text-ui-label font-semibold text-ink-muted">Progress</h3>
        <div className="mt-2 space-y-2">
          {runs.map((run) => (
            <div key={run.id} className="rounded border bg-surface p-3">
              <div className="flex items-center gap-2">
                <span className="font-medium">{run.recipe.name}</span>
                <span
                  className={`text-ui-meta ${run.status === "completed" ? "text-success" : run.status === "incomplete" ? "text-warning" : "text-running"}`}
                >
                  {run.status}
                </span>
              </div>
              <p className="mt-1 text-ui-meta text-ink-muted">
                {countLabel(run.artifacts.length, "output")} ·{" "}
                {countLabel(run.checks.length, "check")} recorded ·{" "}
                {run.unresolvedIssues.length} unresolved ·{" "}
                {run.missingEvidence.length} missing evidence
              </p>
              {run.status === "active" && (
                <div className="mt-2 space-y-2">
                  {run.recipe.expectedChecks.map((check) => (
                    <Checkbox
                      key={check}
                      checked={(recordedChecks[run.id] ?? []).includes(check)}
                      onChange={(checked) =>
                        setRecordedChecks((current) => {
                          const prior = current[run.id] ?? [];
                          return {
                            ...current,
                            [run.id]: checked
                              ? [...prior, check]
                              : prior.filter((item) => item !== check),
                          };
                        })
                      }
                      label={`${check.replaceAll("_", " ")} actually checked`}
                    />
                  ))}
                  <label className="block text-ui-label">
                    Unresolved issues, one per line
                    <textarea
                      rows={3}
                      value={unresolvedIssues[run.id] ?? ""}
                      onChange={(event) =>
                        setUnresolvedIssues((current) => ({
                          ...current,
                          [run.id]: event.target.value,
                        }))
                      }
                      placeholder="Leave empty if nothing is unresolved."
                      className="mt-1 w-full rounded border border-line-control bg-surface p-2 text-ui-label"
                    />
                  </label>
                  <Button
                    size="sm"
                    disabled={busy}
                    onClick={() =>
                      void act(async () => {
                        const unresolved = lines(
                          unresolvedIssues[run.id] ?? "",
                        );
                        const completed = new Set(recordedChecks[run.id] ?? []);
                        const currentInputs =
                          await recipeClient.checkRecipeInputs(
                            snapshot.session.id,
                            run.recipe.id,
                          );
                        const checkRecords = run.recipe.expectedChecks.map(
                          (name) => ({
                            name,
                            status: completed.has(name)
                              ? "recorded"
                              : "not_recorded",
                          }),
                        );
                        const missingEvidence = [
                          ...currentInputs
                            .filter((input) => !input.available)
                            .map((input) => input.detail),
                          ...run.recipe.expectedChecks
                            .filter((name) => !completed.has(name))
                            .map(
                              (name) =>
                                `Check not recorded: ${name.replaceAll("_", " ")}`,
                            ),
                        ];
                        await recipeClient.completeRecipe({
                          recipeRunId: run.id,
                          artifacts: executions
                            .filter(
                              (item) =>
                                item.sessionId === snapshot.session.id &&
                                item.outcome === "completed",
                            )
                            .map((item) => ({
                              executionId: item.id,
                              outputManifest: item.outputManifest,
                            })),
                          checks: checkRecords,
                          unresolvedIssues: unresolved,
                          missingEvidence,
                        });
                        setUnresolvedIssues(
                          ({ [run.id]: _recorded, ...current }) => current,
                        );
                      })
                    }
                  >
                    Record completion
                  </Button>
                </div>
              )}
              {(run.unresolvedIssues.length > 0 ||
                run.missingEvidence.length > 0) && (
                <ul className="mt-2 list-disc pl-4 text-ui-meta text-warning">
                  {[...run.unresolvedIssues, ...run.missingEvidence].map(
                    (item, index) => (
                      <li key={`${item}-${index}`}>{item}</li>
                    ),
                  )}
                </ul>
              )}
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
