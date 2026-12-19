import { useEffect, useId, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import type { Workspace } from "../lib/workbench/sessionTypes";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import DiscoverOutputs from "./project-surface/DiscoverOutputs";
import Button from "../ui/Button";
import Spinner from "../ui/Spinner";
import Notice from "../ui/Notice";
import Select from "../ui/Select";

export default function AttachProjectPicker({
  onMove,
  onCreated,
  onBusy,
  moveError,
}: {
  onMove: (projectId: string) => Promise<boolean>;
  onCreated: (project: Workspace) => void;
  onBusy: (busy: boolean) => void;
  moveError?: string | null;
}) {
  const [projects, setProjects] = useState<Workspace[]>([]);
  const [review, setReview] = useState<string | null>(null);
  const [target, setTarget] = useState("");
  const [name, setName] = useState("");
  const [folder, setFolder] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const projectLabelId = useId();
  const active = useRef(true);
  const busyRef = useRef(false);
  const busyCallback = useRef(onBusy);
  busyCallback.current = onBusy;
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
      if (busyRef.current) busyCallback.current(false);
    };
  }, []);
  useEffect(() => {
    let live = true;
    setLoading(true);
    setError(null);
    void workspaceClient
      .listWorkspaces(false)
      .then(({ workspaces }) => {
        if (live) setProjects(workspaces);
      })
      .catch((cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [attempt]);
  const proceed = async (create: boolean) => {
    if (busyRef.current || (create ? !name.trim() || !folder : !target)) return;
    busyRef.current = true;
    setBusy(true);
    onBusy(true);
    setError(null);
    try {
      const id = target;
      if (create) {
        const { record } = await workspaceClient.createWorkspace({
          name: name.trim(),
          root: folder!,
          operationId: `attach-project-${crypto.randomUUID()}`,
        });
        setProjects((old) => [record, ...old]);
        setTarget(record.id);
        setName("");
        onCreated(record);
        setReview(record.id);
        return;
      }
      if (!(await onMove(id)))
        setError(
          "Couldn't move this conversation. Choose the project and try again.",
        );
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      busyRef.current = false;
      if (active.current) {
        setBusy(false);
        onBusy(false);
      }
    }
  };
  if (review)
    return (
      <DiscoverOutputs
        workspaceId={review}
        connected
        onDone={async () => {
          setReview(null);
          await proceed(false);
        }}
      />
    );
  return (
    <div className="space-y-3 text-ui-meta">
      <p>
        Choose a project for these files and this conversation. Your draft moves
        with it.
      </p>
      <p className="text-ink-muted">
        The conversation will use the project’s settings and saved context.
      </p>
      {loading ? (
        <Spinner inline label="Loading projects…" />
      ) : (
        <>
          <div>
            <span id={projectLabelId} className="block">
              Project
            </span>
            <Select
              labelledBy={projectLabelId}
              className="mt-1 w-full"
              disabled={busy}
              value={target}
              placeholder="Choose a project"
              onChange={setTarget}
              options={projects.map((project) => ({
                value: project.id,
                label: project.name,
              }))}
            />
          </div>
          <Button
            disabled={busy || !target}
            onClick={() => void proceed(false)}
          >
            {busy ? "Moving conversation…" : "Move conversation and continue"}
          </Button>
          <div className="border-t border-line pt-3">
            <label className="block">
              New project name
              <input
                className="ui-input mt-1 block w-full"
                value={name}
                maxLength={200}
                disabled={busy}
                onChange={(event) => setName(event.target.value)}
              />
            </label>
            <div className="mt-2">
              <Button
                disabled={busy}
                onClick={() => {
                  void open({ directory: true, multiple: false })
                    .then((selected) => {
                      if (typeof selected === "string") setFolder(selected);
                    })
                    .catch((cause) => setError(workbenchErrorMessage(cause)));
                }}
              >
                Choose folder…
              </Button>
              <p className="mt-1 break-words text-ink-muted">
                {folder ?? "A folder is required for the new project."}
              </p>
            </div>
            <Button
              className="mt-2"
              disabled={busy || !name.trim() || !folder}
              onClick={() => void proceed(true)}
            >
              Create project and continue
            </Button>
          </div>
        </>
      )}
      {(error || moveError) && (
        <Notice
          role="alert"
          tone="error"
          action={
            <Button
              size="sm"
              disabled={busy}
              onClick={() => setAttempt((n) => n + 1)}
            >
              Retry
            </Button>
          }
        >
          {moveError || error}
        </Notice>
      )}
    </div>
  );
}
