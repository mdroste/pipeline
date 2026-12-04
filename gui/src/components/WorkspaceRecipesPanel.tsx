import { useCallback, useEffect, useState } from "react";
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

const ACCESS_LABEL: Record<AccessMode, string> = {
  inspect: "Read only",
  edit: "Allow edits",
};

/** Asks before a recipe changes this conversation's Access mode. */
function confirmRecipeAccess(suggested: AccessMode, current?: AccessMode) {
  const keep = current ? ACCESS_LABEL[current] : "current access";
  return confirmDialog(
    suggested === "edit"
      ? "This recipe works best with Allow edits. Switch this conversation to Allow edits? Assistants can then change files in this project."
      : "This recipe works best with Read only. Switch this conversation to Read only? Assistants can then read project files but not change them.",
    {
      title: "Change access for this recipe?",
      confirmLabel: ACCESS_LABEL[suggested],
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
      <label className="block">
        <span className="text-xs font-medium">Recipe</span>
        <select
          value={selectedId}
          onChange={(event) => setSelectedId(event.target.value)}
          className="mt-1 w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
        >
          {recipes.map((recipe) => (
            <option key={recipe.id} value={recipe.id}>
              {recipe.name} · v{recipe.version}
              {recipe.builtIn ? "" : " · custom"}
            </option>
          ))}
        </select>
      </label>

      {selected && (
        <div className="rounded border bg-white p-3 dark:bg-neutral-950">
          <p className="text-xs">{selected.description}</p>
          <div className="mt-2 flex flex-wrap gap-1">
            <span className="rounded bg-gray-100 px-2 py-1 text-ui-meta dark:bg-neutral-800">
              Suggested access: {ACCESS_LABEL[selected.suggestedPermissionMode]}
            </span>
            {selected.expectedChecks.map((check) => (
              <span
                key={check}
                className="rounded bg-gray-100 px-2 py-1 text-ui-meta dark:bg-neutral-800"
              >
                {check.replaceAll("_", " ")}
              </span>
            ))}
          </div>
        </div>
      )}

      <div className="space-y-1">
        {checks.map((check) => (
          <div
            key={check.input}
            className={`rounded border p-2 text-xs ${check.available ? "border-success text-success dark:border-neutral-700" : "border-warning text-warning dark:border-neutral-700"}`}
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
        <button
          type="button"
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
                (await confirmRecipeAccess(suggested, mode))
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
          className="ui-button ui-button--primary ui-button--sm"
        >
          Use in this conversation
        </button>
        <button
          type="button"
          disabled={!selected || busy}
          onClick={() =>
            void act(async () => {
              const name = (
                await promptDialog(
                  "The copy is saved as a custom recipe you can edit.",
                  {
                    title: "Copy recipe",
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
          className="rounded border px-3 py-2 text-ui-label"
        >
          Copy and edit
        </button>
        <button
          type="button"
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
          className="rounded border px-3 py-2 text-ui-label"
        >
          Disable recipe
        </button>
      </div>

      {selected && !selected.builtIn && (
        <details>
          <summary className="cursor-pointer text-ui-label font-semibold">
            Edit custom recipe
          </summary>
          <form
            // Remount per recipe and revision so uncontrolled fields never
            // carry another recipe's values into this save.
            key={`${selected.id}:${selected.revision}`}
            className="mt-2 space-y-2"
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
            <input
              name="name"
              defaultValue={selected.name}
              className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
            />
            <textarea
              name="description"
              defaultValue={selected.description}
              rows={2}
              className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
            />
            <textarea
              name="instructions"
              defaultValue={selected.instructions}
              rows={7}
              className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
            />
            <textarea
              name="requiredInputs"
              defaultValue={selected.requiredInputs.join("\n")}
              rows={3}
              className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
            />
            <textarea
              name="requiredTools"
              defaultValue={selected.requiredTools.join("\n")}
              rows={3}
              className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
            />
            <textarea
              name="expectedChecks"
              defaultValue={selected.expectedChecks.join("\n")}
              rows={4}
              className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
            />
            <select
              name="mode"
              defaultValue={selected.suggestedPermissionMode}
              className="w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
            >
              <option value="inspect">Read only</option>
              <option value="edit">Allow edits</option>
            </select>
            <button
              type="submit"
              className="rounded border px-3 py-2 text-ui-label"
            >
              Save recipe version
            </button>
          </form>
        </details>
      )}

      <section>
        <h3 className="text-xs font-semibold uppercase tracking-wide text-gray-500">
          Recipe progress
        </h3>
        <div className="mt-2 space-y-2">
          {runs.map((run) => (
            <div
              key={run.id}
              className="rounded border bg-white p-3 dark:bg-neutral-950"
            >
              <div className="flex items-center gap-2">
                <span className="font-medium">{run.recipe.name}</span>
                <span
                  className={`text-ui-meta ${run.status === "completed" ? "text-success" : run.status === "incomplete" ? "text-warning" : "text-blue-600 dark:text-blue-400"}`}
                >
                  {run.status}
                </span>
              </div>
              <p className="mt-1 text-ui-meta text-gray-500">
                {run.artifacts.length} artifact(s) · {run.checks.length} check
                record(s) · {run.unresolvedIssues.length} unresolved ·{" "}
                {run.missingEvidence.length} missing evidence
              </p>
              {run.status === "active" && (
                <div className="mt-2 space-y-2">
                  {run.recipe.expectedChecks.map((check) => (
                    <label key={check} className="block text-ui-label">
                      <input
                        type="checkbox"
                        checked={(recordedChecks[run.id] ?? []).includes(check)}
                        onChange={(event) =>
                          setRecordedChecks((current) => {
                            const prior = current[run.id] ?? [];
                            return {
                              ...current,
                              [run.id]: event.target.checked
                                ? [...prior, check]
                                : prior.filter((item) => item !== check),
                            };
                          })
                        }
                        className="mr-2"
                      />
                      {check.replaceAll("_", " ")} actually checked
                    </label>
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
                      className="mt-1 w-full rounded border bg-white p-2 text-ui-label dark:bg-neutral-950"
                    />
                  </label>
                  <button
                    type="button"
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
                    className="rounded border px-2 py-1 text-ui-label"
                  >
                    Record completion
                  </button>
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
