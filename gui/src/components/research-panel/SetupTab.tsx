import {
  harnessDiagnostic,
  systemPromptNote,
} from "../harness-editor/harnessCopy";
import {
  conversationProvider,
  isApiProvider,
} from "../../lib/workspaceProviders";
import WorkspaceAssistantPresetForm from "../WorkspaceAssistantPresetForm";
import {
  accessLevel,
  accessOptions,
  savedAccessMode,
  savedApprovalMode,
} from "../workspace/conversationAccess";
import YourWritingStatus from "./YourWritingStatus";
import { useId } from "react";
import { Button, Notice, Select } from "../../ui";
import {
  compactAccessSummary,
  compactModuleSummary,
  describePreset,
} from "../harness-editor/harnessHelpers";
import { harnessClient } from "../../lib/workbench/harnessClient";
import { operation } from "./useResearchPanelController";
import type { useResearchPanelController } from "./useResearchPanelController";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";

type Panel = ReturnType<typeof useResearchPanelController>;

/**
 * The conversation's access in the words of the Access control under the
 * message box, which is where it changes. It reads the same saved settings:
 * the access mode and, for connections that ask, how requests are approved.
 */
export function accessWords(
  overrides: Record<string, unknown>,
  mode: "inspect" | "edit",
): string {
  const runtime = conversationProvider(overrides.runtime);
  const approvals = !isApiProvider(runtime);
  const level = accessLevel(
    savedAccessMode(overrides) ?? mode,
    savedApprovalMode(overrides.approvalMode, runtime),
    approvals,
  );
  // The assistant's name appears only in a description, never in a label.
  return accessOptions("", approvals).find((option) => option.level === level)!
    .label;
}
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
  const profileLabel = useId();
  return (
    <div className="space-y-4">
      <div className="space-y-1">
        <span id={profileLabel} className="text-xs font-medium">
          Assistant profile · This conversation
        </span>
        <Select
          labelledBy={profileLabel}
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
      </div>
      <p data-testid="harness-summary" className="text-xs text-ink-muted">
        {describePreset(effective.preset, catalog.modules)}
      </p>
      <p data-testid="system-prompt-note" className="text-xs text-ink-muted">
        {systemPromptNote(
          effective.preset,
          conversationProvider(snapshot.session.overrides.runtime),
        )}
      </p>
      <YourWritingStatus effective={effective} />
      <p className="text-ui-label">
        Access: {accessWords(snapshot.session.overrides ?? {}, effective.mode)}.
        Change it with Access below the message box.
      </p>
      <p className="text-ui-meta text-ink-muted">
        {compactAccessSummary(effective)} · {compactModuleSummary(effective)}
      </p>
      {successor && (
        <Notice tone="info">
          Your next message starts a new assistant session using the saved
          project context. Earlier messages remain visible.
        </Notice>
      )}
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
          <p className="mt-1 text-ui-meta text-ink-muted">
            Create profiles, view system prompts, and choose allowed tools.
          </p>
        </div>
      )}
    </div>
  );
}
