// File inclusion belongs to one captured revision. Inspection belongs to the
// whole edit, so a partial acceptance can leave the same diff in view.
import { useEffect, useId, useMemo, useState } from "react";
import { displayPath } from "../../../lib/displayPath";
import { plural } from "../../../lib/format";
import {
  changedPaths,
  type Checkpoint,
  type ProjectRecord,
} from "../../../lib/projectClient";
import { Button, Checkbox, EmptyState, Notice } from "../../../ui";
import { ContextMenu, useContextMenu } from "../../../ui/ContextMenu";
import type { SurfaceApi } from "../shared";
import ChangePreview from "./ChangePreview";
import EditFileMenuItems from "./EditFileMenuItems";

function unavailable(
  api: SurfaceApi,
  record: ProjectRecord<Checkpoint>,
  recovering: boolean,
) {
  if (recovering)
    return "Recover the interrupted copy before accepting more changes.";
  if (!api.data.fileAcceptance)
    return "This platform can’t copy edits back into your folder.";
  const { workspace } = api;
  if (!workspace?.root || workspace.missingRootAt)
    return "Reconnect the project folder to accept changes.";
  if (
    workspace.id !== api.workspaceId ||
    record.workspaceId !== api.workspaceId ||
    (workspace.rootIdentity &&
      workspace.rootIdentity !== record.body.rootIdentity)
  )
    return "Reconnect this edit’s original folder to accept changes.";
  return null;
}

export default function EditFiles({
  api,
  record,
  recovering,
  onRefused,
  onApply,
}: {
  api: SurfaceApi;
  record: ProjectRecord<Checkpoint>;
  recovering: boolean;
  onRefused: (cause: unknown) => void;
  onApply: (paths: string[]) => void;
}) {
  const destinationId = useId();
  const paths = useMemo(() => changedPaths(record.body), [record]);
  const [preview, setPreview] = useState(paths[0]);
  const current = paths.includes(preview) ? preview : paths[0];
  // When acceptance removes the open file, keep the next inspected path
  // for the completion message once the list empties.
  useEffect(() => {
    if (current && current !== preview) setPreview(current);
  }, [current, preview]);
  const [choice, setChoice] = useState<{ revision: number; paths: string[] }>({
    revision: record.revision,
    paths: [],
  });
  const accepted = choice.revision === record.revision ? choice.paths : [];
  const select = (paths: string[]) =>
    setChoice({ revision: record.revision, paths });
  const toggle = (path: string, checked: boolean) =>
    select(checked ? [...accepted, path] : accepted.filter((p) => p !== path));
  const fileMenu = useContextMenu<string>();
  const review = record.body.state === "review";
  const blocked = review ? unavailable(api, record, recovering) : null;
  const canAccept = review && !blocked;
  if (!current)
    return (
      <div>
        {preview && <p role="status">No changes remain in {preview}.</p>}
        <EmptyState compact title="No files changed." />
      </div>
    );
  return (
    <>
      {blocked && <Notice tone="warning">{blocked}</Notice>}
      <div className="edit-accept">
        <div className="edit-count">
          {canAccept && (
            <Checkbox
              label="Select all files to accept"
              hideLabel
              checked={accepted.length === paths.length}
              indeterminate={
                accepted.length > 0 && accepted.length < paths.length
              }
              onChange={(checked) => select(checked ? paths : [])}
            />
          )}
          <span>{plural(paths.length, "changed file")}</span>
        </div>
        {canAccept && (
          <>
            <span id={destinationId} className="edit-destination">
              To <bdi>{displayPath(api.workspace?.root)}</bdi>
            </span>
            {accepted.length > 0 && (
              <Button
                size="xs"
                variant="primary"
                aria-describedby={destinationId}
                tooltip="Copy the checked files in full"
                onClick={() => onApply(accepted)}
              >
                Accept {plural(accepted.length, "file")}
              </Button>
            )}
          </>
        )}
      </div>
      <div className="edit-review">
        <div className="edit-list">
          <ul aria-label="Changed files">
            {paths.map((path) => (
              <li
                key={path}
                className="ui-row"
                data-current={path === current}
                data-selected={path === current || undefined}
                onContextMenu={fileMenu.onContextMenu(path)}
              >
                {canAccept && (
                  <Checkbox
                    hideLabel
                    label={`Accept ${path}`}
                    checked={accepted.includes(path)}
                    onChange={(checked) => toggle(path, checked)}
                  />
                )}
                <Button
                  size="sm"
                  variant="quiet"
                  align="start"
                  className="edit-inspect"
                  aria-current={path === current ? "true" : undefined}
                  onClick={() => setPreview(path)}
                  onKeyDown={(event) => fileMenu.onMenuKey(path, event)}
                >
                  {path}
                </Button>
              </li>
            ))}
          </ul>
          <ContextMenu
            menu={fileMenu}
            label={`Actions for ${fileMenu.target ?? "this file"}`}
          >
            {fileMenu.target !== undefined && (
              <EditFileMenuItems
                path={fileMenu.target}
                accepted={accepted.includes(fileMenu.target)}
                onPreview={setPreview}
                onToggle={canAccept ? toggle : undefined}
              />
            )}
          </ContextMenu>
        </div>
        <ChangePreview
          workspaceId={api.workspaceId}
          record={record}
          path={current}
          canAccept={canAccept}
          onError={api.reportError}
          onRefused={onRefused}
          // Refresh just the files whose size or timestamp has changed.
          onAccepted={() => api.act({ action: "checkForChanges" })}
        />
      </div>
    </>
  );
}
