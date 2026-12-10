import { useEffect, useState } from "react";
import Select, { type SelectOption } from "../../ui/Select";
import ModelIdField from "../ModelIdField";
import { describeSelection } from "../../lib/modelSelection";
import { secondModelChoices, type SecondChoice } from "../../lib/secondModel";
import {
  isApiProvider,
  type ConversationProvider,
} from "../../lib/workspaceProviders";
import { loadCatalog } from "../../hooks/useWorkspaceModelCatalog";
import type { WorkspaceModel } from "../../lib/workbench/runtimeTypes";

/** The second model's models, read when the picker shows them. */
function useSecondCatalog(runtime: ConversationProvider | null) {
  const [catalog, setCatalog] = useState<{
    runtime: ConversationProvider;
    models: WorkspaceModel[];
  } | null>(null);
  const [failed, setFailed] = useState<ConversationProvider | null>(null);
  useEffect(() => {
    if (!runtime) return;
    let live = true;
    setFailed(null);
    // A connection that throws before it answers is a failed read too.
    void Promise.resolve(runtime)
      .then(loadCatalog)
      .then(
        ({ models }) => {
          if (live) setCatalog({ runtime, models });
        },
        () => {
          if (live) setFailed(runtime);
        },
      );
    return () => {
      live = false;
    };
  }, [runtime]);
  const models = catalog?.runtime === runtime ? catalog.models : null;
  return { models, failed: Boolean(runtime) && failed === runtime };
}

/**
 * The model that gives second opinions and answers messages addressed with
 * `@`: its connection, then its model and thinking level, like the first
 * model's above.
 */
export default function SecondModelSettings({
  runtime,
  second,
  disabled,
  onSecondChange,
}: {
  runtime: ConversationProvider;
  second: SecondChoice | null;
  disabled: boolean;
  onSecondChange: (second: SecondChoice | null) => void;
}) {
  const { models, failed } = useSecondCatalog(second?.runtime ?? null);
  const selection = second
    ? describeSelection(
        models ?? [],
        second.model,
        second.effort,
        second.runtime,
      )
    : null;
  const set = (model: string, effort: string) => {
    if (second) onSecondChange({ ...second, model, effort });
  };
  const modelOptions: SelectOption[] = [
    { value: "", label: "Automatic" },
    ...(second?.model && !models?.some((item) => item.model === second.model)
      ? [
          {
            value: second.model,
            label: models ? `${second.model} · unavailable` : second.model,
          },
        ]
      : []),
    ...(models ?? []).map((item) => ({
      value: item.model,
      label: item.displayName || item.model,
    })),
  ];
  return (
    <div className="border-t border-line px-3 py-2.5">
      <div className="workspace-model-thinking">
        <span className="text-ui-label font-medium">Second model</span>
        <Select
          label="Second model"
          className="workspace-model-effort"
          value={second?.runtime ?? ""}
          disabled={disabled}
          options={[
            { value: "", label: "None" },
            ...secondModelChoices(runtime),
          ]}
          onChange={(value) =>
            onSecondChange(
              value
                ? {
                    runtime: value as ConversationProvider,
                    model: "",
                    effort: "",
                  }
                : null,
            )
          }
        />
      </div>
      {second && selection && (
        <div className="mt-2 space-y-2 border-l border-line pl-3">
          {isApiProvider(second.runtime) ? (
            <ModelIdField
              key={second.runtime}
              model={second.model}
              disabled={disabled}
              onCommit={(next) => set(next, "")}
            />
          ) : (
            <div className="workspace-model-thinking">
              <span className="text-ui-label text-ink-muted">Model</span>
              <Select
                label="Second model's model"
                className="workspace-model-effort"
                value={second.model}
                disabled={disabled}
                options={modelOptions}
                onChange={(value) => set(value, "")}
              />
            </div>
          )}
          <div className="workspace-model-thinking">
            <span className="text-ui-label text-ink-muted">Thinking</span>
            <Select
              label="Second model's thinking"
              className="workspace-model-effort"
              value={second.effort}
              disabled={
                disabled ||
                (!selection.supported.length && !selection.unknownEffort)
              }
              options={selection.effortOptions}
              onChange={(value) => set(second.model, value)}
            />
          </div>
          {(failed || (models && selection.thinkingHint)) && (
            <p className="text-ui-meta text-ink-muted">
              {failed
                ? "Could not list this connection's models. Automatic still works."
                : selection.thinkingHint}
            </p>
          )}
        </div>
      )}
      <p className="mt-2 text-ui-meta text-ink-muted">
        {second
          ? "Gives a second opinion when you ask, and answers messages you start with @. It reads the conversation and project files and cannot change them."
          : "Another model that can check an answer or take a message you start with @."}
      </p>
    </div>
  );
}
