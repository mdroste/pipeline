import { conversationProvider } from "../lib/workspaceProviders";
import { presetDescription, STARTS_FRESH } from "./harness-editor/harnessCopy";
import useContainerWidth from "../hooks/useContainerWidth";
// Lazy two-pane harness editor for one Workspace conversation. The left
// navigator lists presets and the conversation-level Access and Preview
// entries; the right panel edits the selection. The page owns all remote
// state and the single preset draft, mirroring PipelinePage.

import { useCallback, useEffect, useMemo, useState } from "react";
import SidebarPanel, { SidebarHeader } from "./SidebarPanel";
import AgentProfileDialog from "./harness-editor/AgentProfileDialog";
import usePersistentPanelWidth from "../hooks/usePersistentPanelWidth";
import { confirmDialog } from "./DialogService";
import { confirmDiscard } from "./confirmDiscard";
import { conversationClient } from "../lib/workbench/conversationClient";
import { harnessClient } from "../lib/workbench/harnessClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import type {
  ConversationSnapshot,
  SessionSnapshot,
} from "../lib/workbench/sessionTypes";
import type {
  EffectiveHarness,
  HarnessCatalog,
  HarnessPreset,
  WorkspaceConfig,
} from "../lib/workbench/harnessTypes";
import HarnessPresetPanel, {
  type PresetDraft,
} from "./harness-editor/HarnessPresetPanel";
import HarnessAccessTable from "./harness-editor/HarnessAccessTable";
import HarnessPreviewPanel from "./harness-editor/HarnessPreviewPanel";
import {
  type AccessKey,
  type AccessScope,
  compactAccessSummary,
  compactModuleSummary,
  describePreset,
  modulesForCopy,
} from "./harness-editor/harnessHelpers";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import IconButton from "../ui/IconButton";
import Notice from "../ui/Notice";
import Select from "../ui/Select";
import Spinner from "../ui/Spinner";
import Tag from "../ui/Tag";
import TextField from "../ui/TextField";
import { Icon } from "../ui/icons";

type Selection =
  { kind: "preset"; id: string } | { kind: "access" } | { kind: "preview" };

function operation(prefix: string) {
  return `${prefix}-${crypto.randomUUID()}`;
}

function draftFrom(preset: HarnessPreset): PresetDraft {
  return {
    name: preset.name,
    description: preset.description,
    instructions: preset.instructions,
    baseInstructions: preset.baseInstructions ?? null,
    modules: [...preset.modules],
  };
}

function sameDraft(a: PresetDraft, b: PresetDraft) {
  return (
    a.name === b.name &&
    a.description === b.description &&
    a.instructions === b.instructions &&
    a.baseInstructions === b.baseInstructions &&
    a.modules.length === b.modules.length &&
    a.modules.every((id, index) => id === b.modules[index])
  );
}

/** The two entries under "This conversation". */
const SECTIONS = {
  access: "Access",
  preview: "What the assistant receives",
} as const;

const sectionHeader =
  "ui-section-label sticky top-0 z-ui-sticky bg-sunken px-4 py-1.5";
const rowClass = (selected: boolean) =>
  `w-full border-b border-line px-4 py-2.5 text-left transition-colors ${selected ? "ui-selected" : "hover:bg-sunken"}`;

export default function WorkspaceHarnessEditor({
  snapshot,
  onSnapshot,
  onClose,
  disabled = false,
  onBusy,
  beforeChange,
}: {
  snapshot: ConversationSnapshot;
  onSnapshot: (snapshot: SessionSnapshot) => void;
  onClose: () => void;
  disabled?: boolean;
  onBusy?: (busy: boolean) => void;
  beforeChange?: () => Promise<void>;
}) {
  const [root, width] = useContainerWidth<HTMLDivElement>();
  const compact = width !== null && width < 760;
  const runtime = conversationProvider(snapshot.session.overrides.runtime);
  const sessionId = snapshot.session.id;
  const workspaceId = snapshot.session.workspaceId;
  const [panelWidth, setPanelWidth] = usePersistentPanelWidth(
    "workspace.ui.harnessPanelWidth",
    300,
    220,
    480,
  );
  const [catalog, setCatalog] = useState<HarnessCatalog | null>(null);
  const [effective, setEffective] = useState<EffectiveHarness | null>(null);
  const [globalConfig, setGlobalConfig] = useState<WorkspaceConfig | null>(
    null,
  );
  const [workspaceConfig, setWorkspaceConfig] =
    useState<WorkspaceConfig | null>(null);
  const [selection, setSelection] = useState<Selection | null>(null);
  // The draft keeps the profile it started from. A save or restore here ends
  // it in the render that shows the new values, so a stale draft is never on
  // screen for a frame. A change made elsewhere doesn't: the edits stay, and
  // a notice says what saving them does.
  const [draftState, setDraftState] = useState<{
    source: HarnessPreset;
    draft: PresetDraft;
  } | null>(null);
  const [naming, setNaming] = useState<{
    sourceId: string;
    defaultName: string;
    fresh?: boolean;
  } | null>(null);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    const [nextCatalog, nextEffective, nextGlobal, nextWorkspace] =
      await Promise.all([
        harnessClient.harnessCatalog(workspaceId),
        harnessClient.effectiveHarness(sessionId),
        harnessClient.getWorkspaceConfig(null),
        workspaceId
          ? harnessClient.getWorkspaceConfig(workspaceId)
          : Promise.resolve(null),
      ]);
    setCatalog(nextCatalog);
    setEffective(nextEffective);
    setGlobalConfig(nextGlobal);
    setWorkspaceConfig(nextWorkspace);
  }, [sessionId, workspaceId]);

  useEffect(() => {
    void load().catch((cause) => setError(workbenchErrorMessage(cause)));
  }, [load]);

  useEffect(() => {
    if (!selection && effective)
      setSelection({ kind: "preset", id: effective.preset.id });
  }, [effective, selection]);

  const selectedPreset = useMemo(
    () =>
      selection?.kind === "preset"
        ? (catalog?.presets.find((preset) => preset.id === selection.id) ??
          null)
        : null,
    [catalog, selection],
  );

  const edits =
    draftState &&
    draftState.source.id === selectedPreset?.id &&
    !sameDraft(draftState.draft, draftFrom(draftState.source))
      ? draftState
      : null;
  const draft = selectedPreset
    ? (edits?.draft ?? draftFrom(selectedPreset))
    : null;
  const setDraft = (next: PresetDraft) => {
    if (selectedPreset)
      setDraftState({ source: edits?.source ?? selectedPreset, draft: next });
  };

  const dirty = Boolean(
    selectedPreset &&
    draft &&
    !selectedPreset.builtIn &&
    !sameDraft(draft, draftFrom(selectedPreset)),
  );
  const changedElsewhere =
    dirty && edits?.source.revision !== selectedPreset?.revision;

  const guardDirty = async () =>
    !dirty ||
    confirmDiscard(
      selectedPreset ? `“${selectedPreset.name}”` : "this profile",
    );

  const navigate = async (next: Selection) => {
    if (!(await guardDirty())) return;
    setDraftState(null);
    setSelection(next);
  };

  const act = async (fn: () => Promise<void>) => {
    if (busy || disabled) return;
    setBusy(true);
    onBusy?.(true);
    setError(null);
    try {
      await beforeChange?.();
      await fn();
      await load();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setBusy(false);
      onBusy?.(false);
    }
  };

  /** Shows a profile as it was just saved, in place of the draft. */
  const showSaved = (saved: HarnessPreset) => {
    setCatalog(
      (old) =>
        old && {
          ...old,
          presets: old.presets.map((preset) =>
            preset.id === saved.id ? saved : preset,
          ),
        },
    );
    setDraftState(null);
  };

  const patchSession = async (values: {
    presetId?: string;
    overrides?: Record<string, unknown>;
  }) => {
    const latest = await conversationClient.sessionSnapshot(sessionId);
    const updated = await conversationClient.updateSession({
      sessionId: latest.session.id,
      expectedRevision: latest.session.revision,
      operationId: operation("harness-session"),
      presetId: values.presetId,
      overrides: values.overrides,
    });
    onSnapshot({
      ...latest,
      session: updated.record,
      sequence: updated.sequence,
    });
  };

  const setAccess = (
    scope: Exclude<AccessScope, "builtIn">,
    key: AccessKey,
    value: string | number | boolean | undefined,
  ) =>
    void act(async () => {
      if (scope === "conversation") {
        const latest = await conversationClient.sessionSnapshot(sessionId);
        const overrides = { ...latest.session.overrides };
        if (value === undefined) delete overrides[key];
        else overrides[key] = value;
        await patchSession({ overrides });
        return;
      }
      const config = scope === "global" ? globalConfig : workspaceConfig;
      if (!config)
        throw new Error(
          scope === "workspace"
            ? "Move this conversation to a project to use project defaults."
            : "The settings for all projects are still loading.",
        );
      const body = { ...config.body };
      if (value === undefined) delete body[key];
      else body[key] = value;
      await harnessClient.saveWorkspaceConfig({
        workspaceId: scope === "global" ? null : workspaceId,
        expectedRevision: config.revision,
        body,
        operationId: operation(`${scope}-defaults`),
      });
    });

  const savePreset = () =>
    void act(async () => {
      if (!selectedPreset || !draft) return;
      const saved = await harnessClient.updatePreset({
        presetId: selectedPreset.id,
        expectedRevision: selectedPreset.revision,
        name: draft.name.trim(),
        description: draft.description.trim(),
        instructions: draft.instructions,
        basePrompt:
          draft.baseInstructions === null
            ? { mode: "codexDefault" }
            : { mode: "replace", text: draft.baseInstructions },
        modules: draft.modules,
        operationId: operation("edit-preset"),
      });
      showSaved(saved);
    });

  const restorePreset = () =>
    void act(async () => {
      if (!selectedPreset || !catalog) return;
      const source = catalog.presets.find(
        (preset) => preset.id === selectedPreset.sourcePresetId,
      );
      if (!source)
        throw new Error("The source profile is no longer available.");
      const confirmed = await confirmDialog(
        `This replaces the profile’s description, instructions, sources, and tools with the current ones of “${source.name}”. The name is kept and your edits are lost.`,
        {
          title: `Restore “${selectedPreset.name}” from “${source.name}”?`,
          confirmLabel: "Restore profile",
          destructive: true,
        },
      );
      if (!confirmed) return;
      const saved = await harnessClient.updatePreset({
        presetId: selectedPreset.id,
        expectedRevision: selectedPreset.revision,
        name: selectedPreset.name,
        description: source.description,
        instructions: source.instructions,
        basePrompt:
          source.baseInstructions == null
            ? { mode: "codexDefault" }
            : { mode: "replace", text: source.baseInstructions },
        modules: modulesForCopy(catalog, source),
        operationId: operation("restore-preset"),
      });
      showSaved(saved);
    });

  const clonePreset = (name: string, targetWorkspaceId: string | null) =>
    void act(async () => {
      if (!naming) return;
      const source = naming.sourceId;
      const created = await harnessClient.clonePreset({
        workspaceId: targetWorkspaceId,
        sourceWorkspaceId: workspaceId,
        sourcePresetId: source,
        name,
        operationId: operation("clone-preset"),
      });
      // Keep the created profile discoverable even if switching the conversation fails.
      setNaming(null);
      setCatalog((old) =>
        old ? { ...old, presets: [...old.presets, created] } : old,
      );
      setQuery("");
      setDraftState(null);
      setSelection({ kind: "preset", id: created.id });
      await patchSession({ presetId: created.id });
    });

  const requestNaming = async (next: NonNullable<typeof naming>) => {
    if (busy || disabled || !(await guardDirty())) return;
    setDraftState(null);
    setError(null);
    setNaming(next);
  };
  const newProfile = () =>
    void requestNaming({
      sourceId: "plain",
      defaultName: "New assistant profile",
      fresh: true,
    });
  const requestClose = () => {
    if (!busy)
      void guardDirty().then((ok) => {
        if (ok) onClose();
      });
  };

  const successor = Boolean(
    snapshot.activeBinding?.harnessFingerprint &&
    effective &&
    snapshot.activeBinding.harnessFingerprint !== effective.fingerprint,
  );
  const filtered =
    catalog?.presets.filter((preset) =>
      `${preset.name} ${presetDescription(preset)}`
        .toLowerCase()
        .includes(query.trim().toLowerCase()),
    ) ?? [];
  const builtIns = filtered.filter((preset) => preset.builtIn);
  const customs = filtered.filter((preset) => !preset.builtIn);

  const presetRow = (preset: HarnessPreset) => {
    const selected = selection?.kind === "preset" && selection.id === preset.id;
    const inUse = effective?.preset.id === preset.id;
    return (
      <button
        key={preset.id}
        type="button"
        aria-current={selected ? "true" : undefined}
        onClick={() => void navigate({ kind: "preset", id: preset.id })}
        className={rowClass(selected)}
      >
        <span className="flex items-center justify-between gap-2">
          <span className="min-w-0">
            <span className="block truncate text-ui-body font-medium text-ink">
              {preset.name}
            </span>
            <span className="block truncate text-ui-meta text-ink-muted">
              {presetDescription(preset) ||
                describePreset(preset, catalog?.modules ?? [])}
            </span>
            {preset.baseInstructions != null && (
              <span className="block text-ui-meta font-medium text-ink-muted">
                Replaces base prompt
              </span>
            )}
          </span>
          {inUse && <Tag>In use</Tag>}
        </span>
      </button>
    );
  };

  const entryRow = (
    kind: "access" | "preview",
    label: string,
    detail: string,
  ) => {
    const selected = selection?.kind === kind;
    return (
      <button
        type="button"
        aria-current={selected ? "true" : undefined}
        onClick={() => void navigate({ kind })}
        className={rowClass(selected)}
      >
        <span className="block text-ui-body font-medium text-ink">{label}</span>
        <span className="block truncate text-ui-meta text-ink-muted">
          {detail}
        </span>
      </button>
    );
  };

  return (
    <div
      ref={root}
      className={`relative flex h-full min-h-0 min-w-0 flex-1 ${compact ? "flex-col" : ""}`}
      data-testid="workspace-harness-editor"
    >
      {compact && (
        <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line bg-sunken p-2 text-ui-meta text-ink">
          <Button
            size="sm"
            disabled={busy || disabled || !catalog}
            onClick={newProfile}
          >
            New profile
          </Button>
          <Select
            size="sm"
            label="Assistant profile editor section"
            className="min-w-0 max-w-full flex-1"
            placeholder="Loading profiles…"
            value={
              selection?.kind === "preset"
                ? selection.id
                : (selection?.kind ?? "")
            }
            options={[
              ...(catalog?.presets ?? []).map((preset) => ({
                value: preset.id,
                label: preset.name,
                group: "Profiles",
              })),
              {
                value: "access",
                label: SECTIONS.access,
                group: "This conversation",
              },
              {
                value: "preview",
                label: SECTIONS.preview,
                group: "This conversation",
              },
            ]}
            onChange={(value) =>
              void navigate(
                value === "access" || value === "preview"
                  ? { kind: value }
                  : { kind: "preset", id: value },
              )
            }
          />
          <IconButton
            label="Close assistant profiles"
            size="sm"
            onClick={requestClose}
          >
            <Icon name="close" />
          </IconButton>
        </div>
      )}
      {!compact && (
        <SidebarPanel
          aria-label="Assistant profile navigation"
          width={panelWidth}
          defaultWidth={300}
          min={220}
          max={480}
          onResize={setPanelWidth}
          resizeLabel="Resize assistant profile panel"
        >
          <SidebarHeader
            title="Assistant profiles"
            actions={
              <IconButton
                label="Close assistant profiles"
                size="sm"
                onClick={requestClose}
              >
                <Icon name="close" />
              </IconButton>
            }
          >
            <p className="mt-2 truncate text-ui-meta text-ink-muted">
              {snapshot.session.title}
            </p>
            <Button
              variant="primary"
              size="sm"
              block
              disabled={busy || disabled || !catalog}
              onClick={newProfile}
              className="mt-2"
            >
              New profile
            </Button>
            <TextField
              label="Search assistant profiles"
              hideLabel
              type="search"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Search profiles…"
              className="mt-3"
            />
          </SidebarHeader>
          <div className="min-h-0 flex-1 overflow-y-auto">
            <div className={sectionHeader}>Profiles</div>
            <div className="px-4 pt-2 text-ui-meta text-ink-muted">
              Built-in
            </div>
            {builtIns.map(presetRow)}
            {customs.length > 0 && (
              <div className="px-4 pt-2 text-ui-meta text-ink-muted">
                Your profiles
              </div>
            )}
            {customs.map(presetRow)}
            {catalog &&
              !catalog.presets.some((preset) => !preset.builtIn) &&
              !query && (
                <div className="px-3 py-1">
                  <EmptyState compact title="No profiles of your own yet." />
                </div>
              )}
            {query && filtered.length === 0 && (
              <div className="px-3 py-2">
                <EmptyState
                  compact
                  title="No matches."
                  action={
                    <Button
                      variant="link"
                      size="sm"
                      onClick={() => setQuery("")}
                    >
                      Clear search
                    </Button>
                  }
                />
              </div>
            )}
            <div className={sectionHeader}>This conversation</div>
            {entryRow(
              "access",
              SECTIONS.access,
              effective ? compactAccessSummary(effective) : "Loading access…",
            )}
            {entryRow(
              "preview",
              SECTIONS.preview,
              effective ? compactModuleSummary(effective) : "Loading preview…",
            )}
          </div>
        </SidebarPanel>
      )}

      <div className="flex min-h-0 min-w-0 flex-1 flex-col bg-surface">
        {successor && (
          <Notice className="m-3 text-ui-meta">{STARTS_FRESH}</Notice>
        )}
        {error && (
          <Notice
            tone="error"
            role="alert"
            className="m-3"
            title={
              !catalog || !effective
                ? "Couldn’t load assistant profiles."
                : "Couldn’t update the assistant profile."
            }
            action={
              !catalog || !effective ? (
                <Button
                  size="sm"
                  onClick={() => {
                    setError(null);
                    void load().catch((cause) =>
                      setError(workbenchErrorMessage(cause)),
                    );
                  }}
                >
                  Retry
                </Button>
              ) : undefined
            }
          >
            {error}
          </Notice>
        )}
        {changedElsewhere && (
          <Notice tone="warning" role="status" className="m-3">
            This profile changed elsewhere while you were editing it. Saving
            your edits replaces that change.
          </Notice>
        )}
        {!catalog || !effective ? (
          error ? null : (
            <Spinner label="Loading assistant profiles…" />
          )
        ) : selection?.kind === "preset" && selectedPreset && draft ? (
          <HarnessPresetPanel
            key={selectedPreset.id}
            runtime={runtime}
            preset={selectedPreset}
            sourcePreset={
              catalog.presets.find(
                (preset) => preset.id === selectedPreset.sourcePresetId,
              ) ?? null
            }
            catalog={catalog}
            effective={effective}
            inUse={effective.preset.id === selectedPreset.id}
            draft={draft}
            dirty={dirty}
            busy={busy || disabled}
            onDraft={(patch) => setDraft({ ...draft, ...patch })}
            onUse={() =>
              void act(() => patchSession({ presetId: selectedPreset.id }))
            }
            onClone={() =>
              void requestNaming({
                sourceId: selectedPreset.id,
                defaultName: `${selectedPreset.name} copy`,
              })
            }
            onRestore={restorePreset}
            onSave={savePreset}
            onDiscard={() => setDraftState(null)}
            onSwitchToEdit={() => setAccess("conversation", "mode", "edit")}
          />
        ) : selection?.kind === "access" ? (
          <div className="min-h-0 flex-1 overflow-auto p-4">
            <h2 className="text-ui-title font-semibold text-ink">
              {SECTIONS.access}
            </h2>
            <div className="mt-3">
              <HarnessAccessTable
                effective={effective}
                globalBody={globalConfig?.body ?? {}}
                workspaceBody={
                  workspaceId ? (workspaceConfig?.body ?? {}) : null
                }
                conversationOverrides={snapshot.session.overrides}
                busy={busy || disabled}
                onSet={setAccess}
              />
            </div>
          </div>
        ) : selection?.kind === "preview" ? (
          <div className="min-h-0 flex-1 overflow-auto p-4">
            <h2 className="text-ui-title font-semibold text-ink">
              {SECTIONS.preview}
            </h2>
            <div className="mt-3">
              <HarnessPreviewPanel
                effective={effective}
                catalog={catalog}
                snapshot={snapshot}
              />
            </div>
          </div>
        ) : (
          <EmptyState title="Select an assistant profile to edit." />
        )}
      </div>

      {naming && (
        <AgentProfileDialog
          title={
            naming.fresh
              ? "Create assistant profile"
              : "Duplicate assistant profile"
          }
          defaultName={naming.defaultName}
          workspaceId={workspaceId}
          workspaceName={snapshot.workspace?.name ?? "This project"}
          busy={busy}
          error={error}
          onSubmit={clonePreset}
          onCancel={() => setNaming(null)}
        />
      )}
    </div>
  );
}
