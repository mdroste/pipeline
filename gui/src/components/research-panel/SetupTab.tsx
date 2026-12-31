import { harnessDiagnostic, STARTS_FRESH } from "../harness-editor/harnessCopy";
import WorkspaceAssistantPresetForm from "../WorkspaceAssistantPresetForm";
import YourWritingStatus from "./YourWritingStatus";
import { Button, Field, Notice, Select } from "../../ui";
import { describePreset } from "../harness-editor/harnessHelpers";
import { harnessClient } from "../../lib/workbench/harnessClient";
import { operation } from "./useResearchPanelController";
import type { useResearchPanelController } from "./useResearchPanelController";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";

type Panel = ReturnType<typeof useResearchPanelController>;

type Props = Pick<
  Panel,
  "workspaceId" | "busy" | "act" | "patchSession" | "successor"
> & {
  snapshot: ConversationSnapshot;
  effective: NonNullable<Panel["effective"]>;
  catalog: NonNullable<Panel["catalog"]>;
  settingsDisabled: boolean;
  onEditHarness?: () => void;
};

export default function SetupTab({
  workspaceId,
  busy,
  act,
  patchSession,
  successor,
  snapshot,
  effective,
  catalog,
  settingsDisabled,
  onEditHarness,
}: Props) {
  return (
    <div className="space-y-4">
      <Field label="Assistant profile">
        {(field) => (
          <Select
            id={field.id}
            labelledBy={field.labelId}
            className="w-full"
            value={snapshot.session.presetId ?? "plain"}
            disabled={busy || settingsDisabled}
            onChange={(presetId) =>
              void act(async () => {
                await patchSession({ presetId });
              })
            }
            options={catalog.presets.map((preset) => ({
              value: preset.id,
              label: preset.name,
              badge: preset.builtIn ? undefined : "Custom",
            }))}
          />
        )}
      </Field>
      <p data-testid="harness-summary" className="text-ui-meta text-ink-muted">
        {describePreset(effective.preset, catalog.modules)}
      </p>
      <YourWritingStatus effective={effective} />
      {successor && <Notice tone="info">{STARTS_FRESH}</Notice>}
      {effective.diagnostics.map((item) => (
        <Notice key={item} tone="warning">
          {harnessDiagnostic(item)}
        </Notice>
      ))}
      <WorkspaceAssistantPresetForm
        key={`${effective.preset.id}:${effective.preset.revision}`}
        effective={effective}
        catalog={catalog}
        disabled={busy || settingsDisabled}
        onSave={(name, instructions, modules) =>
          void act(async () => {
            const copy = await harnessClient.clonePreset({
              workspaceId,
              sourcePresetId: effective.preset.id,
              name,
              operationId: operation("assistant-copy"),
            });
            await harnessClient.updatePreset({
              presetId: copy.id,
              expectedRevision: copy.revision,
              name,
              description: effective.preset.description,
              instructions,
              modules,
              operationId: operation("assistant-customize"),
            });
            await patchSession({ presetId: copy.id });
          })
        }
      />
      {onEditHarness && (
        <div className="border-t border-line pt-3">
          <Button disabled={busy || settingsDisabled} onClick={onEditHarness}>
            Manage assistant profiles…
          </Button>
        </div>
      )}
    </div>
  );
}
