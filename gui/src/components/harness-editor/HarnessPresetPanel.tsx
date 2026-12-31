import type { ConversationProvider } from "../../lib/workspaceProviders";
import { presetDescription, systemPromptNote } from "./harnessCopy";
// Detail panel for one harness preset: editable header with a generated
// summary, ownership tags, use/clone/restore/save actions, and System prompt
// and Tools and context tabs (ui/Tabs; only the current tab is mounted, and
// the draft lives in the page). Built-ins render read-only; clones own their
// copy.

import { useState, type ReactNode } from "react";
import Button from "../../ui/Button";
import Tabs from "../../ui/Tabs";
import Tag from "../../ui/Tag";
import TextField from "../../ui/TextField";
import Tooltip from "../../ui/Tooltip";
import type {
  EffectiveHarness,
  HarnessCatalog,
  HarnessPreset,
} from "../../lib/workbench/harnessTypes";
import HarnessInstructionsEditor from "./HarnessInstructionsEditor";
import HarnessModulesEditor from "./HarnessModulesEditor";
import {
  byteLength,
  describeModules,
  instructionBlocks,
  lintHarnessInstructions,
} from "./harnessHelpers";

export interface PresetDraft {
  name: string;
  description: string;
  instructions: string;
  baseInstructions: string | null;
  modules: string[];
}

interface Props {
  runtime?: ConversationProvider;
  preset: HarnessPreset;
  sourcePreset: HarnessPreset | null;
  catalog: HarnessCatalog;
  effective: EffectiveHarness;
  inUse: boolean;
  draft: PresetDraft;
  dirty: boolean;
  busy: boolean;
  onDraft: (patch: Partial<PresetDraft>) => void;
  onUse: () => void;
  onClone: () => void;
  onRestore: () => void;
  onSave: () => void;
  onDiscard: () => void;
  onSwitchToEdit: () => void;
}

type TabId = "instructions" | "modules";
const TABS = [
  { value: "instructions", label: "System prompt" },
  { value: "modules", label: "Tools and context" },
] as const satisfies ReadonlyArray<{ value: TabId; label: string }>;

/** Says why a button waits. A disabled button gets no pointer or keyboard
 * focus, so its wrapper carries the reason while there is one. */
function AfterSaving({
  dirty,
  children,
}: {
  dirty: boolean;
  children: ReactNode;
}) {
  if (!dirty) return children;
  return (
    <Tooltip label="Save or discard your changes first.">
      <span tabIndex={0} className="inline-flex rounded-ui-sm">
        {children}
      </span>
    </Tooltip>
  );
}

function HarnessPresetPanel({
  runtime = "codex",
  preset,
  sourcePreset,
  catalog,
  effective,
  inUse,
  draft,
  dirty,
  busy,
  onDraft,
  onUse,
  onClone,
  onRestore,
  onSave,
  onDiscard,
  onSwitchToEdit,
}: Props) {
  const [tab, setTab] = useState<TabId>("instructions");
  const readOnly = preset.builtIn;
  const summary = describeModules(
    draft.modules,
    catalog.modules,
    draft.baseInstructions ?? draft.instructions,
  );
  const invalid =
    !draft.name.trim() ||
    byteLength(draft.name.trim()) > 300 ||
    byteLength(draft.description.trim()) > 2000 ||
    lintHarnessInstructions(draft.instructions).some(
      (hit) => hit.level === "error",
    ) ||
    (draft.baseInstructions !== null &&
      (!draft.baseInstructions.trim() ||
        lintHarnessInstructions(draft.baseInstructions).some(
          (hit) => hit.level === "error",
        )));

  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="space-y-3 border-b border-line p-4">
        <div className="flex flex-wrap items-center gap-2">
          {readOnly ? (
            <h2 className="text-ui-title font-semibold text-ink">
              {preset.name}
            </h2>
          ) : (
            <TextField
              label="Profile name"
              hideLabel
              value={draft.name}
              disabled={busy}
              onChange={(event) => onDraft({ name: event.target.value })}
              className="w-full max-w-sm"
              inputClassName="text-ui-title font-semibold"
            />
          )}
          <Tag>{readOnly ? "Built-in" : "Custom"}</Tag>
          {!readOnly && (
            <Tag>{preset.workspaceId ? "This project" : "All projects"}</Tag>
          )}
          {!readOnly && sourcePreset && <Tag>based on {sourcePreset.name}</Tag>}
          {inUse && <Tag>In use by this conversation</Tag>}
          {dirty && <Tag tone="attention">Unsaved</Tag>}
        </div>
        <p data-testid="preset-summary" className="text-ui-meta text-ink-muted">
          {summary}
        </p>
        {readOnly ? (
          <p className="text-ui-meta text-ink-muted">
            {presetDescription(preset)}
          </p>
        ) : (
          <TextField
            label="Profile description"
            hideLabel
            value={draft.description}
            disabled={busy}
            placeholder="One line shown in the profile list"
            onChange={(event) => onDraft({ description: event.target.value })}
          />
        )}
        <p
          data-testid="system-prompt-note"
          className="text-ui-meta text-ink-muted"
        >
          {systemPromptNote(draft, runtime)}
        </p>
        <div className="flex flex-wrap items-center gap-2">
          {!inUse && (
            <AfterSaving dirty={dirty}>
              <Button
                variant="primary"
                size="sm"
                disabled={busy || dirty}
                onClick={onUse}
              >
                Use in this conversation
              </Button>
            </AfterSaving>
          )}
          <AfterSaving dirty={dirty}>
            <Button
              size="sm"
              disabled={busy || dirty}
              tooltip={
                readOnly
                  ? "Duplicate a built-in profile to customize it."
                  : undefined
              }
              onClick={onClone}
            >
              Duplicate profile
            </Button>
          </AfterSaving>
          {!readOnly && sourcePreset && (
            <Button
              size="sm"
              disabled={busy}
              tooltip={`Replaces this profile’s instructions, sources, and tools with ${sourcePreset.name}’s current ones. The name is kept.`}
              onClick={onRestore}
            >
              Restore from {sourcePreset.name}
            </Button>
          )}
          {dirty && (
            <>
              <Button
                variant="primary"
                size="sm"
                disabled={busy || invalid}
                tooltip="Changes later answers in every conversation that uses this profile."
                onClick={onSave}
              >
                Save profile
              </Button>
              <Button size="sm" disabled={busy} onClick={onDiscard}>
                Discard
              </Button>
            </>
          )}
        </div>
      </header>

      <Tabs
        label="Profile sections"
        value={tab}
        onChange={setTab}
        tabs={TABS}
        className="px-2.5"
        panelClassName="min-h-0 flex-1 overflow-auto p-4"
      >
        {tab === "instructions" ? (
          <HarnessInstructionsEditor
            runtime={runtime}
            value={draft.instructions}
            baseInstructions={draft.baseInstructions}
            onBaseChange={(baseInstructions) => onDraft({ baseInstructions })}
            onChange={(instructions) => onDraft({ instructions })}
            readOnly={readOnly}
            busy={busy}
            promptLayers={catalog.promptLayers}
            blocks={instructionBlocks(catalog.presets)}
            effective={effective}
            inUse={inUse}
          />
        ) : (
          <HarnessModulesEditor
            catalog={catalog.modules}
            selected={draft.modules}
            readOnly={readOnly}
            availability={effective.moduleAvailability}
            busy={busy}
            onChange={(modules) => onDraft({ modules })}
            onSwitchToEdit={onSwitchToEdit}
            conversationMode={effective.mode}
          />
        )}
      </Tabs>
    </div>
  );
}

export default HarnessPresetPanel;
