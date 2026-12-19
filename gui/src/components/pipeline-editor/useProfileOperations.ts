import { workflowProfileClient } from "../../lib/workflowProfileClient";
import { useState, useEffect, useRef } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type {
  PipelineConfig,
  StepConfig,
  ProfileSummary,
  ExportEnvelope,
} from "../../lib/workflowTypes";
import type { Settings } from "../../lib/settingsTypes";
import { DEFAULT_PROFILE_ID } from "../../lib/autoReview";
import {
  forgetWorkflowDraft,
  workflowDraftKey,
} from "../../lib/workflowDraftRecovery";

import { confirmDialog, notify } from "../DialogService";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { router } from "../../lib/router";
import { clearRequestedDesign, requestedDesign } from "./designRequest";
import type { PromptDialogRequest } from "./PromptDialog";
import { copyName, profileNameProblem } from "../../lib/profileNames";

import { reservedStepIds, uniqueStepId } from "./editorState";
import { stepSelection } from "../../lib/workflowOverview";
import { normalizeConfig } from "./utils";

import type { WorkflowEditor } from "./useWorkflowEditor";
export function useProfileOperations(
  editor: WorkflowEditor,
  settings: Settings | null,
  /** Called after any change to the design New review uses (the active
   *  profile). A save passes the saved configuration, so the run setup can
   *  keep an input that still fits. Opening another design in the designer
   *  leaves New review alone. */
  onProfileChange?: (config?: PipelineConfig) => void,
) {
  const {
    config,
    activeProfile,
    dirty,
    editingStep,
    setConfig,
    setActiveProfile,
    setEditing,
    setDirty,
    replaceDraft,
  } = editor;
  const { configRef, activeProfileRef, savedConfigRef } = editor.identity;
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  useEffect(() => {
    if (!saved) return;
    const timer = setTimeout(() => setSaved(false), 2000);
    return () => clearTimeout(timer);
  }, [saved]);
  const [profiles, setProfiles] = useState<ProfileSummary[]>([]);
  // The design New review uses. The designer can show another one; only
  // "Use for a new review" makes the open design this one.
  const [reviewProfile, setReviewProfile] = useState<string | null>(null);
  const reviewProfileRef = useRef<string | null>(null);
  reviewProfileRef.current = reviewProfile;
  const [usingForReview, setUsingForReview] = useState(false);
  const [profileMutationPending, setProfileMutationPending] = useState(false);
  const profileMutationRequestRef = useRef(0);
  const profileMutationActiveRef = useRef(false);
  const [promptDialog, setPromptDialog] = useState<PromptDialogRequest | null>(
    null,
  );
  /** Built-in designs are read-only: saving one makes a copy instead. */
  const activeIsBuiltin = () =>
    Boolean(
      profiles.find((profile) => profile.id === activeProfileRef.current)
        ?.builtin,
    );
  useEffect(
    () => () => {
      profileMutationRequestRef.current += 1;
      profileMutationActiveRef.current = false;
    },
    [],
  );

  // The stored draft of a workflow, if it differs from the saved one and the
  // researcher wants it back.
  const offerStoredDraft = async (
    profile: string,
    saved: PipelineConfig,
  ): Promise<PipelineConfig | null> => {
    const draftKey = workflowDraftKey(profile);
    let storedDraft: string | null = null;
    try {
      storedDraft = window.localStorage.getItem(draftKey);
    } catch {
      editor.disableRecoveryCache();
    }
    if (!storedDraft) return null;
    try {
      const candidate = normalizeConfig(
        JSON.parse(storedDraft) as PipelineConfig,
      );
      if (
        JSON.stringify(candidate) !== JSON.stringify(saved) &&
        (await confirmDialog(
          "Pipeline found an unsaved draft for this review design. Restore it?",
          {
            title: "Recover design draft",
            confirmLabel: "Restore draft",
          },
        ))
      ) {
        return candidate;
      }
    } catch {
      try {
        window.localStorage.removeItem(draftKey);
      } catch {
        editor.disableRecoveryCache();
      }
    }
    return null;
  };

  useEffect(() => {
    let live = true;
    setLoading(true);
    setLoadError(null);
    const requested = requestedDesign();
    Promise.all([
      workflowProfileClient.profiles(),
      workflowProfileClient.active(),
    ])
      .then(async ([p, a]) => {
        // Open the design asked for (the Gallery's "Open in designer"), or
        // else the one New review uses.
        const open =
          requested && p.some((profile) => profile.id === requested)
            ? requested
            : a;
        const c =
          open === a
            ? await workflowProfileClient.config()
            : await workflowProfileClient.profileConfig({ id: open });
        if (!live) return;
        const normalized = normalizeConfig(c);
        const draft = await offerStoredDraft(open, normalized);
        if (draft) setDirty(true);
        if (!live) return;
        if (requested) clearRequestedDesign(requested);
        replaceDraft(draft ?? normalized, normalized, open, false);
        setProfiles(p);
        setReviewProfile(a);
        setActiveProfile(open);
        setLoading(false);
      })
      .catch((e) => {
        console.error(e);
        if (live) {
          setConfig(null);
          setLoadError(workbenchErrorMessage(e));
          setLoading(false);
        }
      });
    return () => {
      live = false;
    };
  }, [loadAttempt]);

  const profileMutationIsCurrent = (request: number) =>
    request === profileMutationRequestRef.current;

  const beginProfileMutation = (): number | null => {
    if (profileMutationActiveRef.current) return null;
    profileMutationActiveRef.current = true;
    const request = ++profileMutationRequestRef.current;
    setProfileMutationPending(true);
    return request;
  };

  const finishProfileMutation = (request: number) => {
    if (!profileMutationIsCurrent(request)) return;
    profileMutationActiveRef.current = false;
    setProfileMutationPending(false);
  };

  const refreshProfiles = async (request?: number) => {
    try {
      const p = await workflowProfileClient.profiles();
      if (request !== undefined && !profileMutationIsCurrent(request)) return;
      setProfiles(p);
    } catch (e) {
      if (request === undefined || profileMutationIsCurrent(request)) {
        console.error(e);
      }
    }
  };

  /** Open a design in the designer without making it New review's. */
  const switchProfileForMutation = async (id: string, request: number) => {
    const previous = activeProfileRef.current;
    const newConfig = await workflowProfileClient.profileConfig({ id });
    if (!profileMutationIsCurrent(request)) return false;
    const normalized = normalizeConfig(newConfig);
    const draft = await offerStoredDraft(id, normalized);
    if (!profileMutationIsCurrent(request)) return false;
    // Every caller confirmed leaving the previous workflow and its edits, so
    // its recovery copy must not come back on the next visit.
    if (previous !== id) forgetWorkflowDraft(previous);
    replaceDraft(draft ?? normalized, normalized, id, true);
    if (draft) setDirty(true);
    return true;
  };

  /** Read which design New review uses after the backend may have changed
   *  it (a deletion or a settings import), and tell New review. */
  const refreshReviewProfile = async () => {
    const active = await workflowProfileClient.active();
    if (active !== reviewProfileRef.current) {
      setReviewProfile(active);
      onProfileChange?.();
    }
  };

  /** Make the open design the one New review uses, then open New review. */
  const handleUseForReview = async () => {
    const id = activeProfileRef.current;
    setUsingForReview(true);
    try {
      const config = await workflowProfileClient.switch({ id });
      setReviewProfile(id);
      onProfileChange?.(config);
      await router.navigate({ page: "main" });
    } catch (e) {
      notify(
        `Couldn't use this design for a new review. ${workbenchErrorMessage(e)}`,
      );
    } finally {
      setUsingForReview(false);
    }
  };

  // --- Profile management ---

  const handleSwitchProfile = async (id: string) => {
    if (id === activeProfileRef.current) return;
    if (
      dirty &&
      !(await confirmDialog(
        "You have unsaved changes. Open the other review design and discard them?",
        {
          title: "Discard unsaved changes?",
          confirmLabel: "Discard changes",
          destructive: true,
        },
      ))
    )
      return;
    const request = beginProfileMutation();
    if (request === null) return;
    try {
      await switchProfileForMutation(id, request);
    } catch (e) {
      if (profileMutationIsCurrent(request)) {
        notify(`Couldn't open the review design. ${workbenchErrorMessage(e)}`);
      }
    } finally {
      finishProfileMutation(request);
    }
  };

  const handleNewProfile = () => {
    setPromptDialog({
      title: "New review design",
      description:
        "Starts with one analysis step and a step that combines the results.",
      defaultValue: "",
      confirmLabel: "Create",
      validate: (name) => profileNameProblem(name, profiles),
      onSubmit: async (name) => {
        if (
          dirty &&
          !(await confirmDialog(
            "Create this review design and discard the current unsaved changes?",
            {
              title: "Discard unsaved changes?",
              confirmLabel: "Discard and create",
              destructive: true,
            },
          ))
        ) {
          return;
        }
        const request = beginProfileMutation();
        if (request === null) return;
        try {
          const summary = await workflowProfileClient.create({
            name,
          });
          if (!profileMutationIsCurrent(request)) return;
          await refreshProfiles(request);
          await switchProfileForMutation(summary.id, request);
        } catch (e) {
          if (profileMutationIsCurrent(request)) {
            notify(
              `Couldn't create the review design. ${workbenchErrorMessage(e)}`,
            );
          }
        } finally {
          finishProfileMutation(request);
        }
      },
    });
  };

  /** Copy the open design under a new name and open the copy. Unsaved edits
   *  go into the copy, so for a built-in this is also how changes are saved;
   *  the original keeps its saved version either way. */
  const handleDuplicateProfile = () => {
    const source = profiles.find((p) => p.id === activeProfileRef.current);
    const sourceName = source?.name ?? "this design";
    const builtin = Boolean(source?.builtin);
    const carriesEdits = dirty;
    setPromptDialog({
      title:
        builtin && carriesEdits
          ? "Save as a new design"
          : "Duplicate review design",
      description: builtin
        ? carriesEdits
          ? `${sourceName} is built in, so it stays as shipped. Your changes are saved in a new design you can edit, rename, or delete.`
          : `Make your own version of ${sourceName}. The copy starts the same and is yours to change; ${sourceName} stays as shipped.`
        : carriesEdits
          ? `The copy includes your unsaved changes. ${sourceName} keeps its last saved version.`
          : `The copy opens here, ready to edit.`,
      defaultValue: copyName(source, profiles),
      confirmLabel: carriesEdits ? "Save copy" : "Duplicate",
      validate: (name) => profileNameProblem(name, profiles),
      onSubmit: async (name) => {
        const request = beginProfileMutation();
        if (request === null) return;
        const sourceId = activeProfileRef.current;
        const draft = carriesEdits ? configRef.current : null;
        try {
          const summary = await workflowProfileClient.duplicate({
            sourceId,
            newName: name,
          });
          if (!profileMutationIsCurrent(request)) return;
          if (draft) {
            try {
              await workflowProfileClient.save({
                config: draft,
                profileId: summary.id,
              });
            } catch (e) {
              // A copy without the edits it was made for is not what was asked.
              await workflowProfileClient
                .remove({ id: summary.id })
                .catch(() => undefined);
              throw e;
            }
            if (!profileMutationIsCurrent(request)) return;
          }
          await refreshProfiles(request);
          if (!(await switchProfileForMutation(summary.id, request))) return;
          notify(
            builtin
              ? `Saved as “${name}”. ${sourceName} is unchanged.`
              : `Duplicated as “${name}”.`,
            "success",
          );
        } catch (e) {
          if (profileMutationIsCurrent(request)) {
            notify(`Couldn’t save the copy. ${workbenchErrorMessage(e)}`);
          }
        } finally {
          finishProfileMutation(request);
        }
      },
    });
  };

  const handleRenameProfile = () => {
    const current = profiles.find((p) => p.id === activeProfile);
    const profile = activeProfile;
    if (current?.builtin) {
      notify(
        "Built-in review designs keep their names. Duplicate one to make a version you can rename.",
        "info",
      );
      return;
    }
    setPromptDialog({
      title: "Rename review design",
      defaultValue: current?.name ?? "",
      confirmLabel: "Rename",
      validate: (name) => profileNameProblem(name, profiles, profile),
      onSubmit: async (name) => {
        const request = beginProfileMutation();
        if (request === null) return;
        try {
          await workflowProfileClient.rename({
            id: profile,
            newName: name,
          });
          if (
            !profileMutationIsCurrent(request) ||
            activeProfileRef.current !== profile
          )
            return;
          await refreshProfiles(request);
        } catch (e) {
          if (profileMutationIsCurrent(request)) {
            notify(
              `Couldn't rename the review design. ${workbenchErrorMessage(e)}`,
            );
          }
        } finally {
          finishProfileMutation(request);
        }
      },
    });
  };

  const handleDeleteProfile = async () => {
    const profile = activeProfileRef.current;
    if (profiles.find((candidate) => candidate.id === profile)?.builtin) {
      notify("Built-in review designs cannot be deleted.", "info");
      return;
    }
    const current = profiles.find((candidate) => candidate.id === profile);
    if (
      !(await confirmDialog(
        `“${current?.name ?? profile}” and its settings are deleted. This can't be undone.`,
        {
          title: `Permanently delete “${current?.name ?? profile}”?`,
          confirmLabel: "Delete permanently",
          destructive: true,
        },
      ))
    )
      return;
    const request = beginProfileMutation();
    if (request === null) return;
    try {
      await workflowProfileClient.remove({ id: profile });
      if (!profileMutationIsCurrent(request)) return;
      await refreshProfiles(request);
      // Deleting New review's design hands it back to Paper Review.
      await refreshReviewProfile();
      await switchProfileForMutation(DEFAULT_PROFILE_ID, request);
    } catch (e) {
      if (profileMutationIsCurrent(request)) {
        notify(
          `Couldn't delete the review design. ${workbenchErrorMessage(e)}`,
        );
      }
    } finally {
      finishProfileMutation(request);
    }
  };

  /** "changed" means the save succeeded but the design was edited, or
   *  another profile opened, while it was in flight. */
  const persistCurrentConfig = async (): Promise<
    "saved" | "changed" | "failed"
  > => {
    if (!config) return "failed";
    const configToSave = config;
    const profileToSave = activeProfile;
    const savedSnapshot = JSON.stringify(configToSave);
    setSaving(true);
    setSaved(false);
    try {
      await workflowProfileClient.save({
        config: configToSave,
        profileId: profileToSave,
      });
      const sameProfile = activeProfileRef.current === profileToSave;
      const isCurrentVersion =
        sameProfile && JSON.stringify(configRef.current) === savedSnapshot;
      setSaved(isCurrentVersion);
      if (sameProfile) {
        // The profile now holds configToSave even if editing continued, so
        // undo must measure dirtiness against it, not the older baseline.
        savedConfigRef.current = configToSave;
        setDirty(!isCurrentVersion);
      }
      await refreshProfiles();
      // Only a save of New review's design changes what it will run.
      if (profileToSave === reviewProfileRef.current)
        onProfileChange?.(configToSave);
      return isCurrentVersion ? "saved" : "changed";
    } catch (e) {
      notify(`Couldn't save the review design. ${workbenchErrorMessage(e)}`);
      return "failed";
    } finally {
      setSaving(false);
    }
  };

  const handleSave = async () => {
    if (activeIsBuiltin()) {
      handleDuplicateProfile();
      return;
    }
    await persistCurrentConfig();
  };

  const saveBeforeExport = async (what: string): Promise<boolean> => {
    if (!dirty) return true;
    if (activeIsBuiltin()) {
      return confirmDialog(
        `This built-in design can't be changed, so ${what} is exported as shipped, without your unsaved changes. Save them as a new design first to export them. Export anyway?`,
        {
          title: "Export without your changes?",
          confirmLabel: "Export as shipped",
        },
      );
    }
    if (
      !(await confirmDialog(
        `Exporting ${what} requires saving this design's unsaved edits first. Save and continue?`,
        { title: "Save before exporting?", confirmLabel: "Save and export" },
      ))
    ) {
      return false;
    }
    const result = await persistCurrentConfig();
    // A failed save has already said why; only explain the other cancel.
    if (result === "changed") {
      notify(
        "Export cancelled because the design changed while it was being saved.",
        "info",
      );
    }
    return result === "saved";
  };

  // --- Export/Import ---

  // The backend opens the native save dialog and writes only to the chosen
  // path; the webview passes a suggested name but never a filesystem path.
  const handleExportItem = async () => {
    if (!editingStep) return;
    const envelope: ExportEnvelope = { type: "step", data: editingStep };
    const suggestedName = `pipeline-step-${editingStep.id}.json`;
    try {
      await workflowProfileClient.exportItem({
        json: JSON.stringify(envelope, null, 2),
        suggestedName,
      });
    } catch (e) {
      notify(`Couldn't export. ${workbenchErrorMessage(e)}`);
    }
  };

  const handleExportProfile = async () => {
    const suggestedName = `pipeline-profile-${activeProfile}.json`;
    try {
      if (!(await saveBeforeExport("the review design"))) return;
      await workflowProfileClient.exportProfile({
        id: activeProfile,
        suggestedName,
      });
    } catch (e) {
      notify(`Couldn't export. ${workbenchErrorMessage(e)}`);
    }
  };

  const handleExportBundle = async () => {
    try {
      if (!(await saveBeforeExport("the settings bundle"))) return;
      await workflowProfileClient.exportBundle({
        suggestedName: "pipeline-settings-backup.json",
      });
    } catch (e) {
      notify(`Couldn't export. ${workbenchErrorMessage(e)}`);
    }
  };

  const handleImport = async () => {
    if (!config) return;
    try {
      const path = await openDialog({
        multiple: false,
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (!path) return;
      const envelope = await workflowProfileClient.importItem({ path });
      switch (envelope.type) {
        case "step": {
          const imported = envelope.data as StepConfig;
          const step: StepConfig = {
            ...imported,
            after: imported.after ?? [],
            context: imported.context ?? { include: [] },
          };
          const agents = step.agents?.length || 1;
          const fanOut = step.for_each
            ? `; fan-out up to ${step.for_each.max} items`
            : "";
          const logicalCalls = (step.for_each?.max ?? 1) * agents;
          const attempts = logicalCalls * ((settings?.max_retries ?? 0) + 1);
          if (
            !(await confirmDialog(
              `Import step “${step.label}”?\n\n` +
                `Tools: ${step.tools?.join(", ") || "none"}\n` +
                `Agents: ${step.agents?.join(", ") || "review default"}${fanOut}\n` +
                `Maximum provider attempts from this step: ${attempts}`,
              { title: "Import step?", confirmLabel: "Import step" },
            ))
          )
            return;
          const id = uniqueStepId(
            step.id,
            config.steps,
            await reservedStepIds(config),
          );
          setConfig({
            ...config,
            steps: [...config.steps, { ...step, id }],
          });
          setEditing(stepSelection(id));
          setDirty(true);
          break;
        }
        case "profile": {
          const enabled = envelope.steps.filter((step) => step.enabled);
          const tools = [
            ...new Set(enabled.flatMap((step) => step.tools ?? [])),
          ];
          const agents = [
            ...new Set(enabled.flatMap((step) => step.agents ?? [])),
          ];
          const logicalCalls = enabled.reduce((total, step) => {
            const agentCount = Math.max(1, step.agents?.length ?? 0);
            return total + agentCount * (step.for_each?.max ?? 1);
          }, 0);
          const mergeCalls = envelope.merge?.enabled
            ? enabled.reduce((total, step) => {
                const agentCount = Math.max(1, step.agents?.length ?? 0);
                return total + (agentCount > 1 ? (step.for_each?.max ?? 1) : 0);
              }, 0)
            : 0;
          const maxAttempts =
            logicalCalls * ((settings?.max_retries ?? 0) + 1) + mergeCalls;
          if (
            !(await confirmDialog(
              `Import review design “${envelope.name}”? It opens here; New review keeps its current design until you choose this one.\n\n` +
                `${enabled.length} enabled steps; up to ${maxAttempts} provider attempts per report (including retries and merges).\n` +
                `Tools: ${tools.join(", ") || "none"}\n` +
                `Agents: ${agents.join(", ") || "review default"}\n\n` +
                "Check the imported prompts in the designer before you start the review.",
              { title: "Import review design?", confirmLabel: "Import" },
            ))
          )
            return;
          const summary = await workflowProfileClient.importProfile({
            path,
          });
          await refreshProfiles();
          await handleSwitchProfile(summary.id);
          break;
        }
        case "bundle": {
          if (
            !(await confirmDialog(
              `Import ${envelope.profiles.length} review designs plus provider/settings configuration?\n\n` +
                "Existing review designs with the same ID will be overwritten. API-key fields and the design New review uses may change. Check it before running a review.",
              {
                title: "Import designs and settings?",
                confirmLabel: "Import and overwrite",
                destructive: true,
              },
            ))
          )
            return;
          const request = beginProfileMutation();
          if (request === null) return;
          try {
            await workflowProfileClient.importBundle({ path });
            const [c, p, a] = await Promise.all([
              workflowProfileClient.config(),
              workflowProfileClient.profiles(),
              workflowProfileClient.active(),
            ]);
            if (!profileMutationIsCurrent(request)) return;
            const normalized = normalizeConfig(c);
            const draft = await offerStoredDraft(a, normalized);
            if (!profileMutationIsCurrent(request)) return;
            replaceDraft(draft ?? normalized, normalized, a, true);
            if (draft) setDirty(true);
            setProfiles(p);
            setReviewProfile(a);
            onProfileChange?.();
          } finally {
            finishProfileMutation(request);
          }
          break;
        }
      }
    } catch (e) {
      notify(`Couldn't import. ${workbenchErrorMessage(e)}`);
    }
  };

  return {
    loading,
    loadError,
    retryLoad: () => setLoadAttempt((attempt) => attempt + 1),
    saving,
    saved,
    profiles,
    reviewProfile,
    usingForReview,
    handleUseForReview,
    profileMutationPending,
    promptDialog,
    setPromptDialog,
    handleSwitchProfile,
    handleNewProfile,
    handleDuplicateProfile,
    handleRenameProfile,
    handleDeleteProfile,
    handleSave,
    activeIsBuiltin,
    handleExportItem,
    handleExportProfile,
    handleExportBundle,
    handleImport,
  };
}
export type ProfileOperations = ReturnType<typeof useProfileOperations>;
