import { useCallback, useEffect, type ComponentProps } from "react";
import type {
  ConversationSnapshot,
  SessionSnapshot,
} from "../../lib/workbench/sessionTypes";
import type { ChatApprovalMode } from "../../lib/workbench/runtimeTypes";
import { runtimeClient } from "../../lib/workbench/runtimeClient";
import { conversationClient } from "../../lib/workbench/conversationClient";
import { appEvents } from "../../lib/appEvents";
import { useAppPreferences } from "../../lib/appPreferences";
import FolderControl from "./FolderControl";
import { assistantLabel } from "../../lib/secondModel";
import { isApiProvider } from "../../lib/workspaceProviders";
import {
  accessSettings,
  savedAccessMode,
  savedApprovalMode,
} from "./conversationAccess";

export { defaultApprovalMode } from "./conversationAccess";
import WorkspaceComposerControls, {
  loadAccount,
  loadClaudeUsage,
} from "../WorkspaceComposerControls";

type Controls = ComponentProps<typeof WorkspaceComposerControls>;

interface Props extends Pick<
  Controls,
  | "models"
  | "model"
  | "effort"
  | "runtime"
  | "disabled"
  | "second"
  | "onSecondChange"
> {
  snapshot: ConversationSnapshot | null;
  onSnapshot: (snapshot: SessionSnapshot) => void;
  setRuntime: (runtime: NonNullable<Controls["runtime"]>) => void;
  setModel: (model: string) => void;
  setEffort: (effort: string) => void;
  saveSelection: (
    model: string,
    effort: string,
    runtime?: Controls["runtime"],
    approvalMode?: ChatApprovalMode,
    mode?: "inspect" | "edit" | null,
  ) => void;
}

export default function WorkspaceComposerToolbar({
  models,
  model,
  effort,
  snapshot,
  onSnapshot,
  disabled,
  runtime,
  setRuntime,
  setModel,
  setEffort,
  saveSelection,
  second,
  onSecondChange,
}: Props) {
  const { composerControls } = useAppPreferences();
  // The conversation carries the access it inherits. Read it again when those
  // settings are saved, or as Access opens, so its label stays true.
  const sessionId = snapshot?.session.id;
  const refreshAccess = useCallback(() => {
    if (!sessionId) return;
    void conversationClient
      .sessionSnapshot(sessionId)
      .then((next) => next && onSnapshot(next))
      .catch(() => undefined);
  }, [sessionId, onSnapshot]);
  useEffect(
    () => appEvents.on("assistant-settings-changed", refreshAccess),
    [refreshAccess],
  );
  return (
    <>
      <WorkspaceComposerControls
        layout={composerControls}
        models={models}
        model={model}
        effort={effort}
        disabled={disabled}
        runtime={runtime}
        second={second}
        onSecondChange={onSecondChange}
        access={
          snapshot
            ? {
                assistant: assistantLabel(runtime),
                approvals: !isApiProvider(runtime ?? "codex"),
                approvalMode: savedApprovalMode(
                  snapshot.session.overrides.approvalMode,
                  runtime,
                ),
                savedMode: savedAccessMode(snapshot.session.overrides),
                inProject: Boolean(snapshot.workspace),
                inheritedMode: snapshot.inheritedMode ?? null,
                onOpen: refreshAccess,
                onAccessChange: (level) => {
                  if (level === "inherit") {
                    saveSelection(model, effort, runtime, undefined, null);
                    return;
                  }
                  const next = accessSettings(level);
                  saveSelection(
                    model,
                    effort,
                    runtime,
                    isApiProvider(runtime ?? "codex")
                      ? undefined
                      : next.approvalMode,
                    next.mode,
                  );
                },
                onClearApprovals: () =>
                  runtimeClient.clearChatApprovals(snapshot.session.id),
              }
            : undefined
        }
        loadAccount={runtime === "codex" ? loadAccount : undefined}
        loadClaudeUsage={runtime === "claude" ? loadClaudeUsage : undefined}
        onRuntimeChange={(next) => {
          setRuntime(next);
          setModel("");
          setEffort("");
          saveSelection("", "", next);
        }}
        onChange={(nextModel, nextEffort) => {
          setModel(nextModel);
          setEffort(nextEffort);
          saveSelection(nextModel, nextEffort);
        }}
      />
      {snapshot?.workspace && (
        <FolderControl
          key={snapshot.session.id}
          snapshot={snapshot}
          disabled={Boolean(disabled)}
          onSnapshot={onSnapshot}
        />
      )}
    </>
  );
}
