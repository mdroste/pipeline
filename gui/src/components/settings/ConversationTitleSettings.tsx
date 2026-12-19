import { useEffect, useRef, useState } from "react";
import { conversationClient } from "../../lib/workbench/conversationClient";
import { runtimeClient } from "../../lib/workbench/runtimeClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { TitlePreferences } from "../../lib/workbench/sessionTypes";
import type { WorkspaceModelCatalog } from "../../lib/workbench/runtimeTypes";
import { SaveFeedback, useSettingsOperation } from "./SaveState";
import Skeleton from "../../ui/Skeleton";
import { Field, SectionHeader, SettingSelect, Toggle } from "./controls";
const EFFORT_ORDER = ["none", "minimal", "low", "medium", "high", "xhigh"];
export default function ConversationTitleSettings() {
  const [titles, setTitles] = useState<TitlePreferences | null>(null);
  const [catalog, setCatalog] = useState<WorkspaceModelCatalog | null>(null);
  const [titlesError, setTitlesError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const sequence = useRef(0);
  const queue = useRef(Promise.resolve());
  useSettingsOperation({
    dirty: Boolean(titlesError && titles),
    pending: saving,
    error: titlesError,
  });
  useEffect(() => {
    let live = true;
    conversationClient
      .titlePreferences()
      .then((v) => {
        if (live) setTitles(v);
      })
      .catch((e) => {
        if (live) setTitlesError(workbenchErrorMessage(e));
      });
    runtimeClient
      .accountState(false)
      .then((account) =>
        account.status === "chatgpt" ? runtimeClient.modelCatalog() : null,
      )
      .then((value) => {
        if (live) setCatalog(value);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  const saveTitles = (next: TitlePreferences) => {
    setTitles(next);
    setTitlesError(null);
    setSaving(true);
    setSaved(false);
    const request = ++sequence.current;
    queue.current = queue.current
      .catch(() => {})
      .then(async () => {
        try {
          const result = await conversationClient.saveTitlePreferences(next);
          if (request === sequence.current) {
            setTitles(result);
            setSaved(true);
          }
        } catch (e) {
          if (request === sequence.current)
            setTitlesError(
              `Couldn’t save conversation titles: ${workbenchErrorMessage(e)}`,
            );
        } finally {
          if (request === sequence.current) setSaving(false);
        }
      });
  };
  const models = catalog?.models ?? [];
  return (
    <div id="conversation-titles" tabIndex={-1} className="settings-anchor">
      <SectionHeader
        title="Conversation titles"
        description="Titles are generated after the first reply using one extra model call. These settings apply to ChatGPT; Claude Code uses the cheapest Claude model."
      />
      {titles ? (
        <>
          <Toggle
            label="Name new conversations automatically"
            description="Rename or regenerate a title from the conversation list at any time."
            checked={titles.enabled}
            onChange={(enabled) => saveTitles({ ...titles, enabled })}
          />
          <div className="mt-3 grid gap-3 sm:grid-cols-2">
            <Field label="Model">
              <SettingSelect
                label="Title model"
                value={titles.model ?? ""}
                disabled={!titles.enabled}
                onChange={(model) =>
                  saveTitles({ ...titles, model: model || null, effort: null })
                }
                options={[
                  { value: "", label: "Cheapest available" },
                  ...models.map((model) => ({
                    value: model.model,
                    label: model.displayName,
                  })),
                  ...(titles.model &&
                  !models.some((model) => model.model === titles.model)
                    ? [
                        {
                          value: titles.model,
                          label: `${titles.model} (saved, not available)`,
                        },
                      ]
                    : []),
                ]}
              />
            </Field>
            <Field label="Thinking level">
              <SettingSelect
                label="Title thinking level"
                value={titles.effort ?? ""}
                disabled={!titles.enabled}
                onChange={(effort) =>
                  saveTitles({ ...titles, effort: effort || null })
                }
                options={[
                  { value: "", label: "Lowest available" },
                  ...titleEffortOptions(catalog, titles).map((effort) => ({
                    value: effort,
                    label: effort,
                  })),
                ]}
              />
            </Field>
          </div>
          {models.length === 0 && (
            <p className="settings-row-description mt-2">
              Sign in to ChatGPT to choose a model.
            </p>
          )}
        </>
      ) : (
        !titlesError && <Skeleton label="Loading title settings…" lines={2} />
      )}
      <SaveFeedback
        pending={saving}
        saved={saved}
        error={titlesError}
        retry={titles ? () => saveTitles(titles) : undefined}
      />
    </div>
  );
}

/** Efforts the chosen model advertises, or every advertised effort when the
 *  choice is automatic; the saved value stays selectable while signed out. */
function titleEffortOptions(
  catalog: WorkspaceModelCatalog | null,
  titles: TitlePreferences,
): string[] {
  const models = catalog?.models ?? [];
  const pool = titles.model
    ? models.filter((model) => model.model === titles.model)
    : models;
  const advertised = new Set(
    pool.flatMap((model) =>
      model.supportedReasoningEfforts.map((option) => option.reasoningEffort),
    ),
  );
  if (titles.effort) advertised.add(titles.effort);
  return [...advertised].sort(
    (left, right) => EFFORT_ORDER.indexOf(left) - EFFORT_ORDER.indexOf(right),
  );
}
