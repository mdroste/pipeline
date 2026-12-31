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
import { confirmDiscard } from "../confirmDiscard";
import { couldnt, workbenchErrorMessage } from "../../lib/workbenchError";
import { router } from "../../lib/router";
import { clearRequestedDesign, requestedDesign } from "./designRequest";
import type { PromptDialogRequest } from "./PromptDialog";
import { copyName, profileNameProblem } from "../../lib/profileNames";

import { reservedStepIds, uniqueStepId } from "./editorState";
import { stepSelection } from "../../lib/workflowOverview";
import { plural } from "../../lib/format";
import { PROVIDER_LABELS, type Provider } from "../../lib/providers";
import { normalizeConfig } from "./normalizeConfig";

import type { WorkflowEditor } from "./useWorkflowEditor";

/** The providers an imported file names, for its confirmation. */
const providerList = (providers: string[] | undefined) =>
  providers
    ?.map((provider) => PROVIDER_LABELS[provider as Provider] ?? provider)
    .join(", ") || "the defaults in Settings";

export function useProfileOperations(
  editor: WorkflowEditor,
  _settings: Settings | null,
  /** Called after any change to the workflow New review uses (the active
   *  profile). A save passes the saved configuration, so the run setup can
   *  keep an input that still fits. Opening another workflow in the designer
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
  // The workflow New review uses. The designer can show another one; only
  // "Use for a new review" makes the open workflow this one.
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
  /** Built-in workflows are read-only: saving one makes a copy instead. */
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
          "Pipeline kept your last edits to this workflow. They haven’t been saved.",
          {
            title: "Restore your unsaved draft?",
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
        // Open the workflow asked for (the Gallery's "Open in designer"), or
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

  /** Open a workflow in the designer without making it New review's. */
  const switchProfileForMutation = async (id: string, request: number) => {
    // This closure holds the immutable draft the researcher agreed to leave.
    // The request token alone doesn't notice a newer edit or undo.
    const stillCurrent = () => {
      if (!profileMutationIsCurrent(request)) return false;
      if (
        activeProfileRef.current === activeProfile &&
        configRef.current === config
      )
        return true;
      notify(
        "The workflow changed while loading. Your edits are still open.",
        "info",
      );
      return false;
    };
    const newConfig = await workflowProfileClient.profileConfig({ id });
    if (!stillCurrent()) return false;
    const normalized = normalizeConfig(newConfig);
    const draft = await offerStoredDraft(id, normalized);
    if (!stillCurrent()) return false;
    // Every caller confirmed leaving the previous workflow and its edits, so
    // its recovery copy must not come back on the next visit.
    if (activeProfile !== id) forgetWorkflowDraft(activeProfile);
    replaceDraft(draft ?? normalized, normalized, id, true);
    if (draft) setDirty(true);
    return true;
  };

  /** Read which workflow New review uses after the backend may have changed
   *  it (a deletion or a settings import), and tell New review. */
  const refreshReviewProfile = async () => {
    const active = await workflowProfileClient.active();
    if (active !== reviewProfileRef.current) {
      setReviewProfile(active);
      onProfileChange?.();
    }
  };

  /** Make the open workflow the one New review uses, then open New review. */
  const handleUseForReview = async () => {
    const id = activeProfileRef.current;
    setUsingForReview(true);
    try {
      const config = await workflowProfileClient.switch({ id });
      setReviewProfile(id);
      onProfileChange?.(config);
      await router.navigate({ page: "main" });
    } catch (e) {
      notify(couldnt("use this workflow for a new review", e), "error");
    } finally {
      setUsingForReview(false);
    }
  };

  // --- Profile management ---

  const handleSwitchProfile = async (id: string) => {
    if (id === activeProfileRef.current) return;
    if (dirty && !(await confirmDiscard("this workflow"))) return;
    const request = beginProfileMutation();
    if (request === null) return;
    try {
      await switchProfileForMutation(id, request);
    } catch (e) {
      if (profileMutationIsCurrent(request)) {
        notify(couldnt("open the workflow", e), "error");
      }
    } finally {
      finishProfileMutation(request);
    }
  };

  const handleNewProfile = () => {
    setPromptDialog({
      title: "New workflow",
      description:
        "Starts with one analysis step and a step that combines the results.",
      defaultValue: "",
      confirmLabel: "Create",
      validate: (name) => profileNameProblem(name, profiles),
      onSubmit: async (name) => {
        if (dirty && !(await confirmDiscard("the open workflow"))) {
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
            notify(couldnt("create the workflow", e), "error");
          }
        } finally {
          finishProfileMutation(request);
        }
      },
    });
  };

  /** Copy the open workflow under a new name and open the copy. Unsaved edits
   *  go into the copy, so for a built-in this is also how changes are saved;
   *  the original keeps its saved version either way. */
  const handleDuplicateProfile = () => {
    const source = profiles.find((p) => p.id === activeProfileRef.current);
    const sourceName = source?.name ?? "this workflow";
    const builtin = Boolean(source?.builtin);
    const carriesEdits = dirty;
    setPromptDialog({
      title:
        builtin && carriesEdits
          ? "Save as a new workflow"
          : "Duplicate workflow",
      description: builtin
        ? carriesEdits
          ? `Your changes go into the copy. ${sourceName} stays as shipped.`
          : `${sourceName} stays as shipped.`
        : carriesEdits
          ? `The copy includes your unsaved changes. ${sourceName} keeps its last saved version.`
          : undefined,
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
          await switchProfileForMutation(summary.id, request);
        } catch (e) {
          if (profileMutationIsCurrent(request)) {
            notify(couldnt("save the copy", e), "error");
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
        "Built-in workflows keep their names. Duplicate one to make a version you can rename.",
        "info",
      );
      return;
    }
    setPromptDialog({
      title: "Rename workflow",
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
            notify(couldnt("rename the workflow", e), "error");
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
      notify("Built-in workflows cannot be deleted.", "info");
      return;
    }
    const current = profiles.find((candidate) => candidate.id === profile);
    if (
      !(await confirmDialog(
        `“${current?.name ?? profile}” and its settings are deleted. This can’t be undone.`,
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
      // Deleting New review's workflow hands it back to Paper Review.
      await refreshReviewProfile();
      await switchProfileForMutation(DEFAULT_PROFILE_ID, request);
    } catch (e) {
      if (profileMutationIsCurrent(request)) {
        notify(couldnt("delete the workflow", e), "error");
      }
    } finally {
      finishProfileMutation(request);
    }
  };

  /** "changed" means the save succeeded but the workflow was edited, or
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
      // Only a save of New review's workflow changes what it will run.
      if (profileToSave === reviewProfileRef.current)
        onProfileChange?.(configToSave);
      return isCurrentVersion ? "saved" : "changed";
    } catch (e) {
      notify(couldnt("save the workflow", e), "error");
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
        `This built-in workflow can’t be changed, so ${what} is exported as shipped, without your unsaved changes. Save them as a new workflow first to export them.`,
        {
          title: "Export without your changes?",
          confirmLabel: "Export as shipped",
        },
      );
    }
    if (
      !(await confirmDialog(
        `Your unsaved changes to this workflow are saved before ${what} is exported.`,
        { title: "Save before exporting?", confirmLabel: "Save and export" },
      ))
    ) {
      return false;
    }
    const result = await persistCurrentConfig();
    // A failed save has already said why; only explain the other cancel.
    if (result === "changed") {
      notify(
        "Nothing was exported because the workflow changed while it was being saved.",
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
      notify(couldnt("export", e), "error");
    }
  };

  const handleExportProfile = async () => {
    const suggestedName = `pipeline-profile-${activeProfile}.json`;
    try {
      if (!(await saveBeforeExport("the workflow"))) return;
      await workflowProfileClient.exportProfile({
        id: activeProfile,
        suggestedName,
      });
    } catch (e) {
      notify(couldnt("export", e), "error");
    }
  };

  const handleExportBundle = async () => {
    try {
      if (!(await saveBeforeExport("the settings bundle"))) return;
      await workflowProfileClient.exportBundle({
        suggestedName: "pipeline-settings-backup.json",
      });
    } catch (e) {
      notify(couldnt("export", e), "error");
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
      const envelope = await workflowProfileClient.importItem({
        path,
        mergeEnabled: config.merge.enabled,
        cacheEnabled: !!config.context_cache?.enabled,
      });
      const attempts = envelope.providerAttempts ?? "unavailable";
      switch (envelope.type) {
        case "step": {
          const imported = envelope.data as StepConfig;
          const step: StepConfig = {
            ...imported,
            after: imported.after ?? [],
            context: imported.context ?? { include: [] },
          };
          const fanOut = step.for_each
            ? ` · repeats up to ${step.for_each.max} times`
            : "";
          if (
            !(await confirmDialog(
              `Tools: ${step.tools?.join(", ") || "none"}\n` +
                `Models: ${providerList(step.agents)}${fanOut}\n` +
                `Most model calls, with retries: ${attempts}`,
              {
                title: `Import step “${step.label}”?`,
                confirmLabel: "Import step",
              },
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
          if (
            !(await confirmDialog(
              "New review keeps its current workflow until you choose this one. Check the imported prompts before you use it.\n\n" +
                `${enabled.length} enabled steps\n` +
                `Tools: ${tools.join(", ") || "none"}\n` +
                `Models: ${providerList(agents)}\n` +
                `Most model calls, with retries: ${attempts}`,
              {
                title: `Import workflow “${envelope.name}”?`,
                confirmLabel: "Import workflow",
              },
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
              `The file holds ${plural(envelope.profiles.length, "workflow")} and your settings. Existing workflows with the same ID are overwritten. API keys and the workflow New review uses may change.`,
              {
                title: "Import workflows and settings?",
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
      notify(couldnt("import", e), "error");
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
