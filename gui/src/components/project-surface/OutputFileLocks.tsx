import { useEffect, useRef, useState } from "react";
import type useAgentFileLocks from "../../hooks/useAgentFileLocks";
import { discoverOutputs } from "../../lib/projectRoots";
import {
  discoveredLockFiles,
  indexDiscoveredPairs,
  outputPathKey,
  type OutputLockFiles,
} from "../../lib/outputLockFiles";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";

export default function OutputFileLocks({
  workspaceId,
  root,
  target,
  locks,
  onClose,
}: {
  workspaceId: string;
  root: string;
  target: OutputLockFiles;
  locks: ReturnType<typeof useAgentFileLocks>;
  onClose: () => void;
}) {
  const [files, setFiles] = useState(target);
  const [looking, setLooking] = useState(Boolean(target.findPair));
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const savingRef = useRef(false);
  useEffect(() => {
    if (!target.findPair) return;
    const controller = new AbortController();
    const key = outputPathKey((target.source ?? target.pdf)!);
    void discoverOutputs(workspaceId, controller.signal)
      .then((scan) => {
        if (controller.signal.aborted) return;
        const row = indexDiscoveredPairs(scan.rows).get(key);
        if (row?.pdf)
          setFiles({ ...discoveredLockFiles(row), title: target.title });
        else if (scan.partial)
          setNotice(
            "Some files couldn't be read. Only the listed file will be affected.",
          );
        else
          setNotice(
            "No matching " +
              (target.pdf ? "source" : "PDF") +
              " found in this folder.",
          );
      })
      .catch((e) => {
        if (!controller.signal.aborted)
          setNotice(
            "Couldn't check for a paired file. " + workbenchErrorMessage(e),
          );
      })
      .finally(() => {
        if (!controller.signal.aborted) setLooking(false);
      });
    return () => controller.abort();
  }, [workspaceId, target]);
  const rows = [
    ...(files.source ? [{ path: files.source, label: "Source" }] : []),
    ...(files.pdf &&
    outputPathKey(files.pdf) !== outputPathKey(files.source ?? "")
      ? [{ path: files.pdf, label: files.source ? "Compiled PDF" : "PDF" }]
      : []),
  ].map((r) => ({ ...r, ...locks.protection(r.path) }));
  const missing = rows.filter((r) => !r.folder && !r.direct);
  const direct = rows.filter((r) => r.direct);
  const change = async (locked: boolean) => {
    if (savingRef.current || !locks.paths || looking) return;
    savingRef.current = true;
    setSaving(true);
    setError("");
    try {
      await locks.setOutputFiles(
        root,
        (locked ? rows : direct).map((r) => r.path),
        locked,
      );
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  };
  return (
    <Dialog
      open
      size="sm"
      title="Assistant file locks"
      description={<span className="break-words">{target.title}</span>}
      onClose={onClose}
      dismissible={!saving}
      bodyClassName="space-y-4"
      footer={
        <>
          <Button onClick={onClose} disabled={saving}>
            Close
          </Button>
          {locks.paths && !looking && direct.length > 0 && (
            <Button disabled={saving} onClick={() => void change(false)}>
              {direct.some((r) => r.folder)
                ? "Remove direct file locks"
                : direct.length === 2
                  ? "Unlock both files"
                  : "Unlock file"}
            </Button>
          )}
          {locks.paths && !looking && missing.length > 0 && (
            <Button
              variant="primary"
              disabled={saving}
              onClick={() => void change(true)}
            >
              {missing.length === 2
                ? "Lock both files"
                : rows.length === 2
                  ? "Lock remaining file"
                  : "Lock file"}
            </Button>
          )}
        </>
      }
    >
      <p className="text-ui-label text-ink-muted">
        Lock the working files to protect them from assistant edits. You can
        still edit them yourself.
      </p>
      <ul className="space-y-3" aria-live="polite">
        {rows.map((r) => (
          <li key={r.path}>
            <div className="flex flex-wrap justify-between gap-1 text-ui-meta">
              <strong>{r.label}</strong>
              <span>
                {!locks.paths
                  ? ""
                  : r.folder
                    ? "Locked by folder · " + r.folder
                    : r.direct
                      ? "Locked for assistants"
                      : "Unlocked"}
              </span>
            </div>
            <div className="break-all text-ui-label">{r.path}</div>
          </li>
        ))}
      </ul>
      {!looking && !locks.paths && !locks.error && (
        <Spinner inline label="Reading file locks…" />
      )}
      {looking && <Spinner inline label="Checking for a paired file…" />}
      {notice && <p className="text-ui-meta text-ink-muted">{notice}</p>}
      {(error || locks.error) && (
        <Notice
          tone="error"
          role="alert"
          action={
            locks.error ? (
              <Button size="sm" onClick={locks.reload}>
                Retry
              </Button>
            ) : undefined
          }
        >
          {error
            ? "Couldn't change the file locks. " + error
            : "Couldn't read the file locks. " + locks.error}
        </Notice>
      )}
    </Dialog>
  );
}
