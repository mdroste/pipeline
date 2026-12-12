import { useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import useModalDialog from "../../hooks/useModalDialog";
import type useAgentFileLocks from "../../hooks/useAgentFileLocks";
import { discoverOutputs } from "../../lib/projectRoots";
import {
  discoveredLockFiles,
  indexDiscoveredPairs,
  outputPathKey,
  type OutputLockFiles,
} from "../../lib/outputLockFiles";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { button, primaryButton } from "../../ui/classes";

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
  const heading = useId();
  const ref = useModalDialog<HTMLDivElement>(
    () => {
      if (!savingRef.current) onClose();
    },
    true,
    true,
  );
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
            "Some files could not be inspected. Only the listed file will be affected.",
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
            "Could not check for a paired file. " + workbenchErrorMessage(e),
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
  return createPortal(
    <div
      ref={ref}
      tabIndex={-1}
      role="dialog"
      aria-modal="true"
      aria-labelledby={heading}
      className="fixed inset-0 z-[70] flex items-center justify-center bg-[var(--ui-scrim)] p-4"
    >
      <section className="ui-overlay-frame max-h-full w-full max-w-md space-y-4 overflow-auto p-5">
        <div>
          <h2 id={heading} className="text-base font-semibold">
            Assistant file locks
          </h2>
          <p className="mt-1 break-words text-sm">{target.title}</p>
        </div>
        <p className="text-xs text-ink-muted">
          Lock the working files to protect them from assistant edits. You can
          still edit them yourself.
        </p>
        <ul className="space-y-3" aria-live="polite">
          {rows.map((r) => (
            <li key={r.path}>
              <div className="flex flex-wrap justify-between gap-1 text-xs">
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
              <div className="break-all text-sm">{r.path}</div>
            </li>
          ))}
        </ul>
        {!looking && !locks.paths && !locks.error && (
          <p role="status" className="text-xs">
            Reading file locks…
          </p>
        )}
        {looking && (
          <p role="status" className="text-xs">
            Checking for a paired file…
          </p>
        )}
        {notice && <p className="text-xs text-ink-muted">{notice}</p>}
        {(error || locks.error) && (
          <p role="alert" className="ui-notice ui-notice--error">
            {error || locks.error}{" "}
            {locks.error && (
              <button className={button} onClick={locks.reload}>
                Retry
              </button>
            )}
          </p>
        )}
        <footer className="flex flex-wrap justify-end gap-2">
          <button className={button} onClick={onClose} disabled={saving}>
            Close
          </button>
          {locks.paths && !looking && direct.length > 0 && (
            <button
              className={button}
              disabled={saving}
              onClick={() => void change(false)}
            >
              {direct.some((r) => r.folder)
                ? "Remove direct file locks"
                : direct.length === 2
                  ? "Unlock both files"
                  : "Unlock file"}
            </button>
          )}
          {locks.paths && !looking && missing.length > 0 && (
            <button
              className={primaryButton}
              disabled={saving}
              onClick={() => void change(true)}
            >
              {missing.length === 2
                ? "Lock both files"
                : rows.length === 2
                  ? "Lock remaining file"
                  : "Lock file"}
            </button>
          )}
        </footer>
      </section>
    </div>,
    document.body,
  );
}
