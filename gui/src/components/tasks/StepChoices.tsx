/** The choices a step makes from the conversation it runs in: a command to run
 * as a check, and a model with its thinking level. Both are read when a step
 * that needs them opens, so opening setup never connects a provider. */
import { useEffect, useState } from "react";
import { loadCatalog } from "../../hooks/useWorkspaceModelCatalog";
import { describeSelection } from "../../lib/modelSelection";
import type { SessionChoice } from "../../lib/taskTypes";
import { executionClient } from "../../lib/workbench/executionClient";
import type { ExecutionProfile } from "../../lib/workbench/executionTypes";
import type { WorkspaceModel } from "../../lib/workbench/runtimeTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import SelectField from "./SelectField";

/** Where an automation's steps run, as far as their choices depend on it. */
export type StepPlace = Pick<SessionChoice, "workspaceId" | "connectionId">;

/** Reads a list once for each source, and says why it couldn't. */
function useChoices<T>(source: string | null, read: () => Promise<T[]>) {
  const [items, setItems] = useState<T[] | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setItems(null);
    setError("");
    if (source === null) return;
    void read()
      .then((found) => {
        if (live) setItems(found);
      })
      .catch((cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      });
    return () => {
      live = false;
    };
    // `source` names everything `read` depends on.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source]);
  return { items, error };
}

/** Only a command that passed its test can run without the researcher. */
const untested = (profile: ExecutionProfile) =>
  profile.testStatus === "failed"
    ? "Its last test failed"
    : profile.testStatus === null
      ? "Not tested yet"
      : undefined;

export function CheckField({
  place,
  value,
  onChange,
}: {
  place: StepPlace | null;
  value: string;
  onChange: (profileId: string, name: string) => void;
}) {
  const workspaceId = place?.workspaceId ?? null;
  const { items, error } = useChoices(workspaceId, () =>
    executionClient.listExecutionProfiles(workspaceId!),
  );
  const missing =
    !!value && items !== null && !items.some((p) => p.id === value);
  return (
    <>
      <SelectField
        label="Check"
        placeholder={
          items?.length === 0 ? "No commands in this project" : "Select a check"
        }
        disabled={!items?.length && !missing}
        value={items ? value : ""}
        onChange={(id) =>
          onChange(id, items?.find((p) => p.id === id)?.name ?? id)
        }
        options={[
          ...(missing ? [{ value, label: "Not found in this project" }] : []),
          ...(items ?? []).map((profile) => ({
            value: profile.id,
            label: profile.name,
            description: untested(profile),
          })),
        ]}
      />
      {error ? (
        <p role="alert">{error}</p>
      ) : !workspaceId ? (
        <p className="task-muted">
          Choose a conversation in a project to see its checks.
        </p>
      ) : (
        items?.length === 0 && (
          <p className="task-muted">
            Add one in Project settings → Commands, then test it.
          </p>
        )
      )}
    </>
  );
}

export function ModelFields({
  place,
  model,
  effort,
  onChange,
}: {
  place: StepPlace | null;
  model: string;
  effort: string;
  onChange: (choice: { model?: string; effort?: string }) => void;
}) {
  const connection = place?.connectionId ?? null;
  const { items, error } = useChoices<WorkspaceModel>(connection, () =>
    loadCatalog(connection!).then((catalog) => catalog.models),
  );
  const known = items ?? [];
  const { effortOptions } = describeSelection(
    known,
    model,
    effort,
    connection ?? "codex",
  );
  return (
    <>
      <div className="automation-step-row">
        <SelectField
          label="Model"
          disabled={!connection}
          value={model}
          onChange={(next) => onChange(next ? { model: next } : {})}
          options={[
            { value: "", label: "The conversation's model" },
            ...(model && !known.some((item) => item.model === model)
              ? [{ value: model, label: model }]
              : []),
            ...known.map((item) => ({
              value: item.model,
              label: item.displayName,
            })),
          ]}
        />
        {model && (
          <SelectField
            label="Thinking"
            value={effort}
            onChange={(next) =>
              onChange(next ? { model, effort: next } : { model })
            }
            options={effortOptions}
          />
        )}
      </div>
      {error && <p role="alert">{error}</p>}
    </>
  );
}
