import "./WorkflowNavigator.css";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { SCHEMAS_STAGE, stageOptions } from "./stageOptions";
import SegmentedControl from "../../ui/SegmentedControl";
import Select from "../../ui/Select";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import Notice from "../../ui/Notice";
import PageHeader from "../../ui/PageHeader";
import { Menu, MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { Icon } from "../../ui/icons";

import { comboLabel } from "../app/shortcuts";
import { lintCrossStepReferences } from "../../lib/workflowLint";
import { stepSelection } from "../../lib/workflowOverview";
import WorkflowWarnings from "./WorkflowWarnings";
import { SchemaBrowser } from "./SchemaBrowser";
import { confirmDiscard } from "../confirmDiscard";
import { forgetWorkflowDraft } from "../../lib/workflowDraftRecovery";
import type { WorkflowEditor } from "./useWorkflowEditor";
import type { ProfileOperations } from "./useProfileOperations";
import type { WorkflowView } from "./useWorkflowView";

/** The one action list for the open workflow: the header's "⋯" menu
 * and a right-click on the workflow's name show these items, in this order. */
function WorkflowMenuItems({
  operations,
  history,
  activeProfile,
  activeProfileName,
  stepSelected,
  onSettings,
  onOpenGallery,
}: {
  operations: ProfileOperations;
  history: WorkflowEditor["history"];
  activeProfile: string;
  activeProfileName: string;
  /** Whether a step is open, so it can be exported on its own. */
  stepSelected: boolean;
  onSettings: () => void;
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
          <MenuItem
            shortcut={comboLabel(["mod", "Z"])}
            disabled={!history.canUndo || profileMutationPending}
            onSelect={history.undo}
          >
            Undo
          </MenuItem>,
          <MenuItem
            shortcut={comboLabel(["mod", "shift", "Z"])}
            disabled={!history.canRedo || profileMutationPending}
            onSelect={history.redo}
          >
            Redo
          </MenuItem>,
        ],
        [
          <MenuItem disabled={profileMutationPending} onSelect={onSettings}>
            Workflow settings
          </MenuItem>,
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
          <MenuItem onSelect={handleImport}>Import…</MenuItem>,
          <MenuItem onSelect={handleExportItem} disabled={!stepSelected}>
            Export selected step…
          </MenuItem>,
          <MenuItem onSelect={handleExportProfile}>
            Export workflow &ldquo;{activeProfileName}&rdquo;…
          </MenuItem>,
          <MenuItem onSelect={handleExportBundle}>
            Export all workflows and settings…
          </MenuItem>,
        ],
        [
          !builtin && (
            <MenuItem
              onSelect={handleDeleteProfile}
              disabled={profileMutationPending}
              danger
            >
              Delete…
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
  const {
    profiles,
    saving,
    saved,
    profileMutationPending,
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
  const workflowMenu = useContextMenu<string>();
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
    if (stage === "pipeline_settings") {
      profileTrigger.current?.focus();
      return;
    }
    (
      node ??
      surface.current?.querySelector<HTMLButtonElement>(
        ".designer-stage-picker",
      )
    )?.focus();
  }, [overview]);
  function openStage(id: string) {
    if (id === SCHEMAS_STAGE) {
      if (!editingStep) setEditing("orientation");
      setNavigatorView("schemas");
      return;
    }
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
  const workflowItems = (
    <WorkflowMenuItems
      operations={operations}
      history={editor.history}
      onSettings={() => openStage("pipeline_settings")}
      activeProfile={activeProfile}
      activeProfileName={activeProfileName}
      stepSelected={Boolean(editingStep)}
      onOpenGallery={onOpenGallery}
    />
  );

  const status = !schemaDraftValid
    ? "Fix the invalid schema draft to save."
    : activeBuiltin
      ? ""
      : dirty
        ? "Unsaved changes"
        : saved
          ? "Saved"
          : "";
  const leave = () =>
    void (async () => {
      if (leaveGuardedByShell) {
        onClose();
        return;
      }
      if (dirty && !(await confirmDiscard("this workflow"))) return;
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
              onContextMenu={workflowMenu.onContextMenu(activeProfile)}
            >
              <Select
                label="Workflow"
                value={activeProfile}
                onChange={handleSwitchProfile}
                disabled={profileMutationPending}
                size="sm"
                className="designer-profile"
                options={profiles.map((p) => ({
                  value: p.id,
                  label: p.invalid ? p.name + " (needs repair)" : p.name,
                  badge: p.builtin ? "Built-in" : undefined,
                }))}
              />
              {showBack && (
                <Button size="sm" variant="link" onClick={leave}>
                  Back to review
                </Button>
              )}
            </div>
          }
          action={
            <div className="designer-save">
              {status && (
                <span
                  role="status"
                  className={
                    // The button already shows that a save went through.
                    status === "Saved"
                      ? "sr-only"
                      : "text-ui-meta text-ink-muted"
                  }
                >
                  {status}
                </span>
              )}
              {!dirty && schemaDraftValid ? (
                <Button
                  size="sm"
                  variant="primary"
                  onClick={() => void handleUseForReview()}
                  disabled={
                    usingForReview || profileMutationPending || !!activeInvalid
                  }
                >
                  {usingForReview
                    ? "Opening New review…"
                    : "Use for a new review"}
                </Button>
              ) : activeBuiltin ? (
                <Button
                  size="sm"
                  variant="primary"
                  onClick={handleDuplicateProfile}
                  disabled={profileMutationPending || !schemaDraftValid}
                >
                  Save as new workflow…
                </Button>
              ) : (
                <Button
                  size="sm"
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
                <Icon name="more" />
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
                {workflowItems}
              </Menu>
            </div>
          }
        />
        {activeInvalid && (
          <Notice tone="warning" role="alert" className="designer-notice">
            This saved workflow can’t run until it is repaired. Fix it here and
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
        <div className="designer-toolbar" inert={profileMutationPending}>
          <div className="designer-stage-nav">
            {!overview && (
              <Button size="sm" variant="link" onClick={backToOverview}>
                Back to overview
              </Button>
            )}
            <Select
              label="Choose a stage"
              placeholder="Choose a stage"
              size="sm"
              className="designer-stage-picker"
              value={
                schemas
                  ? SCHEMAS_STAGE
                  : editing === "pipeline_settings"
                    ? ""
                    : (editing ?? "")
              }
              options={stageOptions(config, editorMode === "advanced")}
              onChange={openStage}
            />
            {schemas && (
              <Button size="sm" onClick={() => setNavigatorView("stage")}>
                Edit stage
              </Button>
            )}
            <Button size="sm" onClick={() => setAddStepOpen(true)}>
              <Icon name="plus" />
              Add step
            </Button>
          </div>
          <SegmentedControl
            label="Editor detail level"
            value={editorMode}
            options={[
              { value: "basic", label: "Basic" },
              { value: "advanced", label: "Advanced" },
            ]}
            onChange={(mode) => {
              setEditorMode(mode);
              if (mode === "basic" && navigatorView === "schemas")
                setNavigatorView("stage");
            }}
          />
        </div>
      </header>
      <ContextMenu menu={workflowMenu} label="Workflow actions">
        {workflowItems}
      </ContextMenu>
      {schemas ? (
        <SchemaBrowser
          config={config}
          selected={editing}
          onSelect={setEditing}
          busy={profileMutationPending}
        >
          {children}
        </SchemaBrowser>
      ) : (
        <div className="designer-canvas" inert={profileMutationPending}>
          {children}
        </div>
      )}
    </div>
  );
}
