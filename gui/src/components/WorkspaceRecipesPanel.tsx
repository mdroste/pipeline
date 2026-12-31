import { useCallback, useEffect, useState } from "react";
import { conversationClient } from "../lib/workbench/conversationClient";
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
import Button from "../ui/Button";
import Checkbox from "../ui/Checkbox";
import { Fact, Facts } from "../ui/Facts";
import Field from "../ui/Field";
import Fold from "../ui/Fold";
import SectionHeading from "../ui/SectionHeading";
import Select from "../ui/Select";
import TextField from "../ui/TextField";
import { plainLabel } from "./research-panel/format";
import { conversationProvider } from "../lib/workspaceProviders";
import { assistantLabel } from "../lib/secondModel";
import { accessLabel } from "./workspace/conversationAccess";
import {
  ACCESS_LEVELS,
  FILE_CHANGES_ALLOWED,
  READ_ONLY_MEANING,
  type AccessMode,
} from "../lib/assistantAccess";
import { plural } from "../lib/format";

function operation(prefix: string) {
  return `${prefix}-${crypto.randomUUID()}`;
}

function lines(value: string) {
  return value
    .split("\n")
    .map((item) => item.trim())
    .filter(Boolean);
}

/** A suggestion only: starting the task asks before it changes the access. */
const SUGGESTED_ACCESS: { value: AccessMode; label: string }[] = [
  { value: "inspect", label: ACCESS_LEVELS.read },
  { value: "edit", label: FILE_CHANGES_ALLOWED },
];

/** The recipe form's access choice, which the form reads as "mode". */
function SuggestedAccessField({ initial }: { initial: AccessMode }) {
  const [mode, setMode] = useState(initial);
  return (
    <Field label="Suggested access">
      {(field) => (
        <>
          <Select
            id={field.id}
            labelledBy={field.labelId}
            value={mode}
            onChange={setMode}
            className="w-full"
            options={SUGGESTED_ACCESS}
          />
          <input type="hidden" name="mode" value={mode} />
        </>
      )}
    </Field>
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
      : `This guided task works best with ${ACCESS_LEVELS.read}. ${READ_ONLY_MEANING} Switch this conversation to ${ACCESS_LEVELS.read}?`,
    {
      title: "Change access for this guided task?",
      confirmLabel: `Switch to ${next}`,
      cancelLabel: `Keep ${keep}`,
    },
  );
}

/**
 * Overrides for a conversation that leaves its recipe. When the recipe set the
 * access mode and nobody changed it since, the earlier mode comes back.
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
  /** The access mode this conversation resolves to now, when known. */
  effectiveMode?: AccessMode;
  onSnapshot: (snapshot: SessionSnapshot) => void;
  onError: (message: string) => void;
}

/** How a task's run stands. Its checks are the researcher's own record. */
const RUN_STATUS: Record<string, string> = {
  active: "In progress",
  completed: "Complete",
  incomplete: "Incomplete",
};

export default function WorkspaceRecipesPanel({
  snapshot,
  effectiveMode,
  onSnapshot,
  onError,
}: WorkspaceRecipesPanelProps) {
  const workspaceId = snapshot.session.workspaceId;
  const [recipes, setRecipes] = useState<ResearchRecipe[]>([]);
  const [runs, setRuns] = useState<RecipeRun[]>([]);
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
      setSelectedId("");
      return;
    }
    const [nextRecipes, nextRuns] = await Promise.all([
      recipeClient.listRecipes(workspaceId),
      recipeClient.listRecipeRuns(snapshot.session.id),
    ]);
    setRecipes(nextRecipes);
    setRuns(nextRuns);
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

  // The panel around this one says to move the conversation to a project.
  if (!workspaceId) return null;

  return (
    <div className="space-y-4">
      <Field label="Guided task">
        {(field) => (
          <Select
            id={field.id}
            labelledBy={field.labelId}
            value={selectedId}
            onChange={setSelectedId}
            className="w-full"
            options={recipes.map((recipe) => ({
              value: recipe.id,
              label: recipe.name,
              badge: recipe.builtIn ? undefined : "Custom",
            }))}
          />
        )}
      </Field>

      {selected && (
        <div className="space-y-2 text-ui-meta">
          {selected.description && (
            <p className="text-ui-label text-ink">{selected.description}</p>
          )}
          <Facts>
            <Fact label="Suggested access">
              {accessName(
                selected.suggestedPermissionMode,
                snapshot.session.overrides,
              )}
            </Fact>
            {selected.expectedChecks.length > 0 && (
              <Fact label="Expected checks">
                {selected.expectedChecks.map(plainLabel).join(", ")}
              </Fact>
            )}
            {checks.map((check) => (
              <Fact key={check.input} label={plainLabel(check.input)}>
                <span className={check.available ? undefined : "text-warning"}>
                  {check.available ? "Ready" : "Missing"}
                </span>
                {check.detail && (
                  <span className="block text-ink-muted">{check.detail}</span>
                )}
              </Fact>
            ))}
          </Facts>
        </div>
      )}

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
        <Fold title="Edit custom guided task">
          <form
            // Remount per recipe and revision so uncontrolled fields never
            // carry another recipe's values into this save.
            key={`${selected.id}:${selected.revision}`}
            className="space-y-3"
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
            <TextField label="Name" name="name" defaultValue={selected.name} />
            <TextField
              multiline
              label="Description"
              name="description"
              defaultValue={selected.description}
              rows={2}
            />
            <TextField
              multiline
              label="Instructions"
              name="instructions"
              defaultValue={selected.instructions}
              rows={7}
            />
            <TextField
              multiline
              label="Required inputs (one per line)"
              name="requiredInputs"
              defaultValue={selected.requiredInputs.join("\n")}
              rows={3}
            />
            <TextField
              multiline
              label="Required tools (one per line)"
              name="requiredTools"
              defaultValue={selected.requiredTools.join("\n")}
              rows={3}
            />
            <TextField
              multiline
              label="Expected checks (one per line)"
              name="expectedChecks"
              defaultValue={selected.expectedChecks.join("\n")}
              rows={4}
            />
            <SuggestedAccessField initial={selected.suggestedPermissionMode} />
            <Button type="submit" variant="primary">
              Save guided task
            </Button>
          </form>
        </Fold>
      )}

      <section>
        <SectionHeading level={3} look="label">
          Progress
        </SectionHeading>
        <ul className="divide-y divide-line">
          {runs.map((run) => (
            <li key={run.id} className="py-2.5">
              <div className="flex flex-wrap items-baseline justify-between gap-x-3">
                <span className="text-ui-label font-medium text-ink">
                  {run.recipe.name}
                </span>
                <span
                  className={`text-ui-meta ${run.status === "incomplete" ? "text-warning" : "text-ink-muted"}`}
                >
                  {RUN_STATUS[run.status] ?? plainLabel(run.status)}
                </span>
              </div>
              <p className="mt-1 text-ui-meta text-ink-muted">
                {plural(run.artifacts.length, "output")} ·{" "}
                {plural(run.checks.length, "check")} recorded ·{" "}
                {run.unresolvedIssues.length} unresolved ·{" "}
                {run.missingEvidence.length} missing evidence
              </p>
              {run.status === "active" && (
                <div className="mt-2 space-y-2">
                  {run.recipe.expectedChecks.length > 0 && (
                    <fieldset className="space-y-1.5">
                      <legend className="mb-1 text-ui-meta text-ink-muted">
                        Checks you made
                      </legend>
                      {run.recipe.expectedChecks.map((check) => (
                        <Checkbox
                          key={check}
                          checked={(recordedChecks[run.id] ?? []).includes(
                            check,
                          )}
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
                          label={plainLabel(check)}
                        />
                      ))}
                    </fieldset>
                  )}
                  <TextField
                    multiline
                    label="Unresolved issues, one per line"
                    rows={3}
                    value={unresolvedIssues[run.id] ?? ""}
                    onChange={(event) =>
                      setUnresolvedIssues((current) => ({
                        ...current,
                        [run.id]: event.target.value,
                      }))
                    }
                    placeholder="Leave empty if nothing is unresolved."
                  />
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
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}
