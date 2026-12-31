// Starts an assistant edit: its task, its files and where the copy is made.
import HighlightedCode from "../../file-workspace/HighlightedCode";
import { fileLanguage } from "../../../lib/fileLanguages";
import ResearchTablePreview from "../../ResearchTablePreview";
import { useId, useState } from "react";
import {
  projectClient,
  type Checkpoint,
  type SnapshotPreview,
} from "../../../lib/projectClient";
import {
  Button,
  Checkbox,
  EmptyState,
  Notice,
  Select,
  TextField,
} from "../../../ui";
import { Card, isOpenTask, muted, type SurfaceApi } from "../shared";
import { formatBytes } from "../../../lib/format";

export default function StartEdit({
  api,
  onCreated,
}: {
  api: SurfaceApi;
  onCreated: (id: string) => void;
}) {
  const { data, workspace, workspaceId, run, taskId, setTaskId, setTab } = api;
  const [fileQuery, setFileQuery] = useState("");
  const [paths, setPaths] = useState<string[]>([]);
  const [backend, setBackend] = useState("copy");
  const copyLabel = useId();
  const [filePreview, setFilePreview] = useState<{
    path: string;
    value: SnapshotPreview;
  } | null>(null);
  const files =
    data.inventory?.body.files.filter(
      (f) => f.hash && f.path.toLowerCase().includes(fileQuery.toLowerCase()),
    ) ?? [];
  const shownFiles = files.slice(0, 200);
  const openTasks = data.tasks.filter((t) => isOpenTask(t.body.status));
  const ready =
    data.fileAcceptance &&
    Boolean(workspace?.root) &&
    Boolean(taskId) &&
    paths.length > 0;
  return (
    <Card title="Start an edit">
      <p className={muted}>
        Choose files for the assistant to edit. It works in the edit’s copy, and
        your folder changes only when you accept the edits.
      </p>
      {!workspace?.root && (
        <Notice
          tone="warning"
          action={
            <Button
              size="sm"
              variant="link"
              onClick={() => setTab("project-settings")}
            >
              Go to Project settings
            </Button>
          }
        >
          Attach a folder in Project settings first.
        </Notice>
      )}
      {workspace?.root && !data.fileAcceptance && (
        <Notice tone="warning">
          On this platform edits stay in the edit’s copy and cannot be copied
          back into your folder.
        </Notice>
      )}
      {workspace?.root && (
        <>
          <div className="text-ui-label">
            <span className="block">Action item this edit is for</span>
            <Select
              label="Action item for this edit"
              className="mt-1 w-full"
              placeholder={
                openTasks.length
                  ? "Choose an action item"
                  : "No open action items. Add one under Action items."
              }
              value={taskId}
              onChange={(value) => setTaskId(value)}
              options={openTasks.map((t) => ({
                value: t.id,
                label: t.body.objective,
              }))}
            />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <TextField
              hideLabel
              label="Filter files"
              placeholder="Filter files"
              className="w-full max-w-sm"
              value={fileQuery}
              onChange={(e) => setFileQuery(e.target.value)}
            />
            <Button
              size="sm"
              onClick={() => setPaths(shownFiles.map((f) => f.path))}
            >
              Select shown files
            </Button>
            {files.length > shownFiles.length && (
              <Button
                size="sm"
                onClick={() => setPaths(files.map((f) => f.path))}
              >
                Select all {files.length} matches
              </Button>
            )}
            <span className={muted} role="status">
              {paths.length} selected
            </span>
            <Button size="sm" variant="quiet" onClick={() => setPaths([])}>
              Clear
            </Button>
          </div>
          <div className="max-h-56 overflow-auto rounded-ui-sm border border-line">
            {!files.length && (
              <div className="p-3">
                <EmptyState
                  compact
                  title={
                    data.inventory
                      ? "No matches."
                      : "Refresh the file list in Project settings to see the folder’s files."
                  }
                />
              </div>
            )}
            {shownFiles.map((f) => (
              <div
                key={f.path}
                className="flex items-center gap-2 px-3 py-1.5 text-ui-label"
              >
                <Checkbox
                  className="min-w-0 flex-1"
                  label={<span className="break-all font-mono">{f.path}</span>}
                  checked={paths.includes(f.path)}
                  onChange={(checked) =>
                    setPaths((old) =>
                      checked
                        ? [...old, f.path]
                        : old.filter((p) => p !== f.path),
                    )
                  }
                />
                <span className={muted}>{formatBytes(f.size)}</span>
                <Button
                  size="sm"
                  variant="link"
                  aria-label={`Preview ${f.path}`}
                  onClick={(e) => {
                    e.preventDefault();
                    void run(async () =>
                      setFilePreview({
                        path: f.path,
                        value: await projectClient.workingFile(
                          workspaceId,
                          f.path,
                        ),
                      }),
                    );
                  }}
                >
                  Preview
                </Button>
              </div>
            ))}
            {files.length > 200 && (
              <p className={`p-3 ${muted}`}>
                Showing {shownFiles.length} of {files.length} matches. Filter to
                see other files.
              </p>
            )}
          </div>
          {filePreview && (
            <div className="max-h-96 space-y-3 overflow-auto rounded-ui-sm border border-line p-4">
              <div className="flex justify-between gap-3 text-ui-meta">
                <p className="font-mono">{filePreview.path}</p>
                <Button
                  size="sm"
                  variant="link"
                  onClick={() => setFilePreview(null)}
                >
                  Close
                </Button>
              </div>
              {filePreview.value.imageUrl ? (
                <img
                  alt={filePreview.path}
                  src={filePreview.value.imageUrl}
                  className="max-h-80"
                />
              ) : filePreview.value.text !== null ? (
                /\.(csv|tsv)$/i.test(filePreview.path) ? (
                  <ResearchTablePreview
                    text={filePreview.value.text}
                    path={filePreview.path}
                  />
                ) : (
                  <HighlightedCode
                    text={filePreview.value.text}
                    language={fileLanguage(filePreview.path)}
                  />
                )
              ) : (
                <p className="text-ui-meta">
                  Binary or large file · {formatBytes(filePreview.value.size)}.
                  Import PDFs as papers to read them page by page.
                </p>
              )}
            </div>
          )}
          <div className="flex flex-wrap items-center gap-3">
            <div className="flex items-center gap-2 text-ui-label">
              <span id={copyLabel}>Edit’s copy</span>
              <Select
                size="sm"
                labelledBy={copyLabel}
                value={backend}
                onChange={setBackend}
                options={[
                  { value: "copy", label: "Plain copy of the files" },
                  { value: "git", label: "Git branch in a separate worktree" },
                ]}
              />
            </div>
            <Button
              variant="primary"
              disabled={!ready}
              onClick={() =>
                void run(async () => {
                  const edit = await projectClient.mutate<Checkpoint>(
                    workspaceId,
                    {
                      action: "checkpoint",
                      taskId,
                      paths,
                      backend,
                    },
                  );
                  setPaths([]);
                  onCreated(edit.id);
                })
              }
            >
              Start
            </Button>
          </div>
          {backend === "git" && (
            <p className={muted}>
              Edit selected files in a separate Git worktree on a new codex/
              branch. You choose what to commit or push.
            </p>
          )}
        </>
      )}
    </Card>
  );
}
