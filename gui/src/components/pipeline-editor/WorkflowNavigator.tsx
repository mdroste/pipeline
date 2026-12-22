import "./WorkflowNavigator.css";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { stageOptions } from "./stageOptions";
import Select from "../../ui/Select";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import Notice from "../../ui/Notice";
import PageHeader from "../../ui/PageHeader";
import { Menu, MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { Icon } from "../../ui/icons";

import { lintCrossStepReferences } from "../../lib/pipelineHelpers";
import { stepSelection } from "../../lib/workflowOverview";
import WorkflowWarnings from "./WorkflowWarnings";
import { SchemaBrowser } from "./SchemaBrowser";
import { confirmDialog } from "../DialogService";
import { forgetWorkflowDraft } from "../../lib/workflowDraftRecovery";
import type { WorkflowEditor } from "./useWorkflowEditor";
import type { ProfileOperations } from "./useProfileOperations";
import type { WorkflowView } from "./useWorkflowView";
/** The one action list for the open workflow: the header's "⋯" menu
 * and a right-click on the workflow's name show these items, in this order. */
function DesignMenuItems({
  operations,
  activeProfile,
  activeProfileName,
  stepSelected,
  onOpenGallery,
}: {
  operations: ProfileOperations;
  activeProfile: string;
  activeProfileName: string;
  /** Whether a step is open, so it can be exported on its own. */
  stepSelected: boolean;
  onOpenGallery?: () => void;
}) {
  const {
    profiles,
    profileMutationPending,
    handleNewProfile,
    handleDuplicateProfile,
    handleRenameProfile,
    handleDeleteProfile,
    handleExportItem,
    handleExportProfile,
    handleExportBundle,
    handleImport,
  } = operations;
  const builtin = profiles.find(
    (profile) => profile.id === activeProfile,
  )?.builtin;
  return (
    <MenuGroups
      groups={[
        [
          onOpenGallery && (
            <MenuItem onSelect={onOpenGallery}>Workflow gallery</MenuItem>
          ),
        ],
        [
          <MenuItem
            onSelect={handleNewProfile}
            disabled={profileMutationPending}
          >
            New workflow…
          </MenuItem>,
          <MenuItem
            onSelect={handleDuplicateProfile}
            disabled={profileMutationPending}
          >
            {builtin ? "Duplicate to edit…" : "Duplicate…"}
          </MenuItem>,
          !builtin && (
            <MenuItem
              onSelect={handleRenameProfile}
              disabled={profileMutationPending}
            >
              Rename…
            </MenuItem>
          ),
        ],
        [
          <MenuItem onSelect={handleImport}>Import</MenuItem>,
          <MenuItem onSelect={handleExportItem} disabled={!stepSelected}>
            Export selected step
          </MenuItem>,
          <MenuItem onSelect={handleExportProfile}>
            Export workflow &ldquo;{activeProfileName}&rdquo;
          </MenuItem>,
          <MenuItem onSelect={handleExportBundle}>
            Export all (workflows + settings)
          </MenuItem>,
        ],
        [
          !builtin && (
            <MenuItem
              onSelect={handleDeleteProfile}
              disabled={profileMutationPending}
              danger
            >
              Delete
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}

export function WorkflowNavigator({
  editor,
  operations,
  children,
  view,
  onClose,
  onOpenGallery,
  showBack,
  leaveGuardedByShell,
}: {
  editor: WorkflowEditor;
  operations: ProfileOperations;
  children: ReactNode;
  view: WorkflowView;
  onClose: () => void;
  onOpenGallery?: () => void;
  showBack: boolean;
  leaveGuardedByShell: boolean;
}) {
  const {
    config,
    activeProfile,
    dirty,
    schemaDraftValid,
    editing,
    editingStep,
    setEditing,
  } = editor;
  const { undo, redo, canUndo, canRedo } = editor.history;
  const {
    profiles,
    saving,
    saved,
    profileMutationPending,
    reviewProfile,
    usingForReview,
    handleUseForReview,
    handleSwitchProfile,
    handleSave,
    handleDuplicateProfile,
  } = operations;

  const {
    navigatorView,
    setNavigatorView,
    editorMode,
    setEditorMode,
    setAddStepOpen,
  } = view;
  const [profileMenuOpen, setProfileMenuOpen] = useState(false);
  const profileTrigger = useRef<HTMLButtonElement>(null);
  const designMenu = useContextMenu<string>();
  const surface = useRef<HTMLDivElement>(null);
  const returnStage = useRef<string | null>(null);
  const schemas = navigatorView === "schemas" && editing !== null;
  const overview = editing === null;
  useLayoutEffect(() => {
    if (!overview || !returnStage.current) return;
    const stage = returnStage.current;
    returnStage.current = null;
    const node = Array.from(
      surface.current?.querySelectorAll<HTMLButtonElement>(
        "[data-review-stage]",
      ) ?? [],
    ).find((button) => button.dataset.reviewStage === stage);
    (
      node ??
      surface.current?.querySelector<HTMLButtonElement>(
        stage === "pipeline_settings"
          ? "[data-review-settings]"
          : ".designer-stage-picker",
      )
    )?.focus();
  }, [overview]);
  function openStage(id: string) {
    setNavigatorView("stage");
    setEditing(id);
  }
  function backToOverview() {
    returnStage.current = editing;
    setEditing(null);
    setNavigatorView("stage");
  }
  if (!config) return null;
  const activeProfileName =
    profiles.find((p) => p.id === activeProfile)?.name ?? activeProfile;
  const activeInvalid = profiles.find((p) => p.id === activeProfile)?.invalid;
  const activeBuiltin = Boolean(
    profiles.find((p) => p.id === activeProfile)?.builtin,
  );
  const designItems = (
    <DesignMenuItems
      operations={operations}
      activeProfile={activeProfile}
      activeProfileName={activeProfileName}
      stepSelected={Boolean(editingStep)}
      onOpenGallery={onOpenGallery}
    />
  );

  const inReview = reviewProfile === activeProfile;
  const reviewName = reviewProfile
    ? (profiles.find((p) => p.id === reviewProfile)?.name ?? reviewProfile)
    : null;
  const leave = () =>
    void (async () => {
      if (leaveGuardedByShell) {
        onClose();
        return;
      }
      if (
        dirty &&
        !(await confirmDialog(
          "You have unsaved changes. Leave and discard them?",
          {
            title: "Discard unsaved changes?",
            confirmLabel: "Discard and leave",
            destructive: true,
          },
        ))
      )
        return;
      forgetWorkflowDraft(activeProfile);
      onClose();
    })();

  return (
    <div className="ui-layout-workspace designer-layout" ref={surface}>
      <header className="designer-page-head">
        <PageHeader
          variant="workspace"
          title="Workflow designer"
          context={
            <div
              className="designer-review-name"
              aria-busy={profileMutationPending}
              onContextMenu={designMenu.onContextMenu(activeProfile)}
            >
              <Select
                label="Workflow"
                value={activeProfile}
                onChange={handleSwitchProfile}
                disabled={profileMutationPending}
                className="designer-profile"
                options={profiles.map((p) => ({
                  value: p.id,
                  label: p.invalid ? p.name + " (needs repair)" : p.name,
                  badge: p.builtin ? "Built-in" : undefined,
                }))}
              />
              <p className="text-ui-label text-ink-muted">
                {config.steps.length}{" "}
                {config.steps.length === 1 ? "step" : "steps"} ·{" "}
                {config.steps.filter((step) => step.enabled).length} enabled ·{" "}
                {inReview
                  ? "New review uses this workflow"
                  : reviewName
                    ? `New review uses ${reviewName}`
                    : "Not used by New review"}
              </p>
              {showBack && (
                <Button size="sm" variant="link" onClick={leave}>
                  Back to review
                </Button>
              )}
            </div>
          }
          action={
            <div className="designer-save">
              <span role="status" className="text-ui-meta text-ink-muted">
                {!schemaDraftValid
                  ? "Cannot save: fix the invalid schema draft."
                  : activeBuiltin
                    ? dirty
                      ? "Unsaved changes go into a new workflow."
                      : ""
                    : dirty
                      ? editor.recoveryWarning
                        ? "Unsaved changes."
                        : "Unsaved draft is recoverable."
                      : saved
                        ? "Saved."
                        : "All changes saved."}
              </span>
              {/* New review runs saved workflows, so unsaved edits come first. */}
              <Button
                onClick={() => void handleUseForReview()}
                disabled={
                  dirty ||
                  usingForReview ||
                  profileMutationPending ||
                  !!activeInvalid
                }
              >
                {usingForReview
                  ? "Opening New review…"
                  : "Use for a new review"}
              </Button>
              {activeBuiltin ? (
                <Button
                  variant={dirty ? "primary" : "default"}
                  onClick={handleDuplicateProfile}
                  disabled={
                    profileMutationPending || (dirty && !schemaDraftValid)
                  }
                >
                  <Icon name="copy" className="h-3.5 w-3.5" />
                  {dirty ? "Save as new workflow…" : "Duplicate to edit"}
                </Button>
              ) : (
                <Button
                  variant="primary"
                  onClick={handleSave}
                  disabled={
                    saving ||
                    profileMutationPending ||
                    !dirty ||
                    !schemaDraftValid
                  }
                >
                  {saving ? "Saving…" : "Save"}
                </Button>
              )}
              <IconButton
                ref={profileTrigger}
                label="More workflow actions"
                aria-haspopup="menu"
                aria-expanded={profileMenuOpen}
                onClick={() => setProfileMenuOpen((open) => !open)}
              >
                <Icon name="more" className="h-4 w-4" />
              </IconButton>
              <Menu
                open={profileMenuOpen}
                onClose={() => setProfileMenuOpen(false)}
                anchorRef={profileTrigger}
                label="Workflow actions"
                side="bottom"
                align="end"
                width={256}
              >
                {designItems}
              </Menu>
            </div>
          }
        />
        {activeBuiltin && (
          <div className="designer-builtin-note" role="note">
            <Icon name="lock" className="h-4 w-4 shrink-0" />
            <p>
              <strong>{activeProfileName}</strong> is built in, so it stays as
              shipped. Try changes freely; to keep them, save them as a new
              workflow.
            </p>
          </div>
        )}
        {activeInvalid && (
          <Notice tone="warning" role="alert" className="designer-notice">
            This saved workflow can't run until it is repaired. Fix it here and
            save, or export it to keep a copy. Reason: {activeInvalid}
          </Notice>
        )}

        <WorkflowWarnings
          warnings={lintCrossStepReferences(config)}
          steps={config.steps}
          onSelect={(warning) => {
            setEditing(stepSelection(warning.stepId));
            setNavigatorView("stage");
            view.setWarningTarget((last) => ({
              ...warning,
              request: (last?.request ?? 0) + 1,
            }));
          }}
        />
        <div className="designer-toolbar">
          <div className="designer-stage-nav">
            {!overview && (
              <Button size="sm" variant="link" onClick={backToOverview}>
                Back to overview
              </Button>
            )}
            {schemas ? (
              <Button size="sm" onClick={() => setNavigatorView("stage")}>
                Edit stage
              </Button>
            ) : (
              <Select
                label="Choose a stage"
                placeholder="Choose a stage"
                className="designer-stage-picker"
                value={editing === "pipeline_settings" ? "" : (editing ?? "")}
                options={stageOptions(config)}
                onChange={openStage}
              />
            )}
            <Button size="sm" onClick={() => setAddStepOpen(true)}>
              + Add step
            </Button>
            {overview && (
              <Button
                size="sm"
                data-review-settings
                onClick={() => openStage("pipeline_settings")}
              >
                Review settings
              </Button>
            )}
            {editorMode === "advanced" && !schemas && (
              <Button
                size="sm"
                onClick={() => {
                  if (!editingStep) setEditing("orientation");
                  setNavigatorView("schemas");
                }}
              >
                Schemas
              </Button>
            )}
          </div>
          <div className="designer-secondary">
            <div
              className="ui-segmented"
              role="group"
              aria-label="Editor detail level"
            >
              {(["basic", "advanced"] as const).map((mode) => (
                <button
                  key={mode}
                  aria-pressed={editorMode === mode}
                  onClick={() => {
                    setEditorMode(mode);
                    if (mode === "basic" && navigatorView === "schemas")
                      setNavigatorView("stage");
                  }}
                >
                  {mode === "basic" ? "Basic" : "Advanced"}
                </button>
              ))}
            </div>
            <Button size="sm" variant="link" onClick={undo} disabled={!canUndo}>
              Undo
            </Button>
            <Button size="sm" variant="link" onClick={redo} disabled={!canRedo}>
              Redo
            </Button>
          </div>
        </div>
      </header>
      <ContextMenu menu={designMenu} label="Workflow actions">
        {designItems}
      </ContextMenu>
      {schemas ? (
        <SchemaBrowser config={config} selected={editing} onSelect={setEditing}>
          {children}
        </SchemaBrowser>
      ) : (
        <div className="designer-canvas">{children}</div>
      )}
    </div>
  );
}
