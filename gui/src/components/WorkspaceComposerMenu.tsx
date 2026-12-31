import { plural } from "../lib/format";
import { preloadable } from "../lib/preloadable";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import IconButton from "../ui/IconButton";
import Popover from "../ui/Popover";
import Skeleton from "../ui/Skeleton";
import { Menu, MenuItem, MenuSeparator } from "../ui/Menu";
import { Icon } from "../ui/icons";
import type {
  ConversationSnapshot,
  Workspace,
  SessionSnapshot,
} from "../lib/workbench/sessionTypes";

const picker = preloadable(() => import("./AttachProjectPicker"));
const AttachProjectPicker = picker.Component;
const WorkspaceAttachmentsPanel = lazy(
  () => import("./WorkspaceAttachmentsPanel"),
);
type View = "menu" | "import" | "documents" | null;
const titles = {
  import: "Files from this computer",
  documents: "A document in this project",
};

/** The message box's "+" menu: what to add to a message, then what else to do
 *  with it than send it now. */
export default function WorkspaceComposerMenu({
  snapshot,
  disabled,
  onSnapshot,
  onBusy,
  onMoveToProject,
  onProjectCreated,
  moveError,
  pendingFiles,
  resumeView,
  onPendingFilesConsumed,
  onQueueDraft,
  onTasks,
}: {
  snapshot: ConversationSnapshot | null;
  disabled: boolean;
  onSnapshot: (next: SessionSnapshot) => void;
  onBusy: (busy: boolean) => void;
  /** Open project navigation, for a conversation that has no project yet. */
  onBrowseProjects?: () => void;
  onMoveToProject: (
    id: string,
    view: "import" | "documents",
  ) => Promise<boolean>;
  onProjectCreated: (project: Workspace) => void;
  moveError?: string | null;
  pendingFiles?: string[];
  resumeView?: "import" | "documents";
  onPendingFilesConsumed?: () => void;
  /** Queues the draft until the researcher chooses Send now. Absent while the
   *  message box is empty or its message can't be queued. */
  onQueueDraft?: () => void;
  onTasks?: () => void;
}) {
  const [view, setView] = useState<View>(null);
  useEffect(() => {
    if (resumeView) setView(resumeView);
  }, [resumeView]);
  useEffect(() => {
    if (view === "menu" && !snapshot?.session.workspaceId)
      void picker.preload();
  }, [view, snapshot?.session.workspaceId]);
  const [busy, setBusy] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const close = () => {
    setView(null);
    onPendingFilesConsumed?.();
    trigger.current?.focus();
  };
  const panel = view === "import" || view === "documents" ? view : null;
  return (
    <>
      <IconButton
        ref={trigger}
        label="Add to message"
        aria-haspopup="menu"
        aria-expanded={view !== null}
        disabled={disabled && !busy}
        size="sm"
        onClick={() => {
          if (!busy) setView(view ? null : "menu");
        }}
      >
        <Icon name="plus" />
      </IconButton>
      <Menu
        open={view === "menu"}
        onClose={close}
        anchorRef={trigger}
        label="Add to message"
        side="top"
        align="start"
        width={260}
      >
        <MenuItem
          keepOpen
          icon={<Icon name="import" />}
          onSelect={() => setView("import")}
        >
          {titles.import}…
        </MenuItem>
        <MenuItem
          keepOpen
          icon={<Icon name="file" />}
          onSelect={() => setView("documents")}
        >
          {titles.documents}…
        </MenuItem>
        <MenuSeparator />
        <MenuItem
          disabled={!onQueueDraft}
          icon={<Icon name="clock" />}
          onSelect={onQueueDraft}
        >
          Queue without sending
        </MenuItem>
        {onTasks && (
          <MenuItem
            disabled={!snapshot}
            icon={<Icon name="tasks" />}
            onSelect={onTasks}
          >
            Run an automation…
          </MenuItem>
        )}
      </Menu>
      <Popover
        open={panel !== null}
        onClose={close}
        anchorRef={trigger}
        label={panel ? titles[panel] : "Add to message"}
        side="top"
        align="start"
        width={340}
        dismissible={!busy}
        className="p-3"
      >
        {panel && (
          <>
            <div className="mb-3 flex items-center gap-1">
              <IconButton
                size="sm"
                label="Back"
                tooltip={null}
                disabled={busy}
                onClick={() => setView("menu")}
              >
                <Icon name="arrow" className="rotate-180" />
              </IconButton>
              <h2 className="min-w-0 flex-1 truncate text-ui-label font-semibold">
                {titles[panel]}
              </h2>
              <IconButton
                size="sm"
                label="Close"
                tooltip={null}
                disabled={busy}
                onClick={close}
              >
                <Icon name="close" />
              </IconButton>
            </div>
            {snapshot?.session.workspaceId ? (
              <Suspense
                fallback={<Skeleton label="Loading documents" lines={3} />}
              >
                <WorkspaceAttachmentsPanel
                  key={panel}
                  mode={panel}
                  pendingFiles={pendingFiles}
                  onPendingFilesConsumed={onPendingFilesConsumed}
                  snapshot={snapshot}
                  onSnapshot={onSnapshot}
                  onBusy={(value) => {
                    setBusy(value);
                    onBusy(value);
                  }}
                  onAddFiles={() => setView("import")}
                  onClose={close}
                />
              </Suspense>
            ) : (
              <div className="space-y-3">
                {pendingFiles?.length ? (
                  <p className="text-ui-meta">
                    {plural(pendingFiles.length, "dropped file")} ready to add.
                  </p>
                ) : null}
                <Suspense
                  fallback={<Skeleton label="Loading projects" lines={3} />}
                >
                  <AttachProjectPicker
                    onMove={(id) => onMoveToProject(id, panel)}
                    onCreated={onProjectCreated}
                    moveError={moveError}
                    onBusy={(value) => {
                      setBusy(value);
                      onBusy(value);
                    }}
                  />
                </Suspense>
              </div>
            )}
          </>
        )}
      </Popover>
    </>
  );
}
