import { useEffect, useId, useRef, useState } from "react";
import BulkOutputLocks from "./BulkOutputLocks";
import OutputFileLocks from "./OutputFileLocks";
import useAgentFileLocks from "../../hooks/useAgentFileLocks";
import {
  discoveredLockFiles,
  type OutputLockFiles,
} from "../../lib/outputLockFiles";
import useModalDialog from "../../hooks/useModalDialog";
import {
  addDiscoveredOutput,
  discoverOutputs,
  type Discovery,
  type OutputCandidate,
} from "../../lib/projectRoots";
import { documentTypes, type DocumentType } from "../../lib/documentTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { button, input, primaryButton } from "../../ui/classes";

export default function DiscoverOutputs({
  workspaceId,
  connected = false,
  onDone,
}: {
  workspaceId: string;
  connected?: boolean;
  onDone: (firstPath?: string) => void | Promise<void>;
}) {
  const [scan, setScan] = useState<Discovery | null>(null);
  const [bulkOpen, setBulkOpen] = useState(false);
  const [lockNotice, setLockNotice] = useState("");
  const [lockTarget, setLockTarget] = useState<OutputLockFiles | null>(null);
  const locks = useAgentFileLocks(scan?.rows.length ? workspaceId : undefined);
  const [attempt, retry] = useState(0);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [error, setError] = useState("");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [moreOpen, setMoreOpen] = useState(false);
  const [knownOpen, setKnownOpen] = useState(false);
  const [moreLimit, setMoreLimit] = useState(50);
  const [progress, setProgress] = useState("");
  const heading = useId();
  const finishing = useRef(false);
  const done = useRef(onDone);
  done.current = onDone;
  const finish = async (first?: string) => {
    if (finishing.current) return;
    finishing.current = true;
    setBusy(true);
    try {
      await done.current(first);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      finishing.current = false;
      setBusy(false);
    }
  };
  const ref = useModalDialog<HTMLDivElement>(
    () => {
      if (!busy) void finish();
    },
    true,
    true,
  );
  useEffect(() => {
    const controller = new AbortController();
    setError("");
    setScan(null);
    void discoverOutputs(workspaceId, controller.signal)
      .then(async (result) => {
        if (controller.signal.aborted) return;
        setScan(result);
        setMoreOpen(!result.rows.some((r) => r.suggested && !r.known));
        setSelected(
          new Set(
            result.rows
              .filter((r) => r.suggested && !r.known)
              .map((r) => r.path),
          ),
        );
        if (connected && !result.partial && result.rows.every((r) => r.known))
          await finish();
      })
      .catch((e) => {
        if (!controller.signal.aborted) setError(workbenchErrorMessage(e));
      });
    return () => controller.abort();
  }, [workspaceId, connected, attempt]);
  const edit = (path: string, patch: Partial<OutputCandidate>) =>
    setScan(
      (s) =>
        s && {
          ...s,
          rows: s.rows.map((r) => (r.path === path ? { ...r, ...patch } : r)),
        },
    );
  const add = async () => {
    if (!scan || busy) return;
    setBusy(true);
    setError("");
    const failures: Record<string, string> = {};
    const choices = scan.rows.filter((r) => selected.has(r.path) && !r.known);
    for (const [i, row] of choices.entries()) {
      setProgress("Adding " + (i + 1) + " of " + choices.length);
      try {
        await addDiscoveredOutput(workspaceId, scan.root, row);
        edit(row.path, { known: true });
        setSelected((s) => {
          const next = new Set(s);
          next.delete(row.path);
          return next;
        });
      } catch (e) {
        failures[row.path] = workbenchErrorMessage(e);
      }
    }
    setErrors(failures);
    setProgress("");
    setBusy(false);
    if (Object.keys(failures).length)
      setError(
        "Some outputs still need attention. You can retry the selected files.",
      );
    else await finish(choices[0]?.path);
  };
  function lockLabel(row: OutputCandidate) {
    const paths = row.pdf ? [row.path, row.pdf] : [row.path];
    const protectedCount = paths.filter((path) => {
      const rule = locks.protection(path);
      return rule.direct || rule.folder;
    }).length;
    if (protectedCount === paths.length) return "Locked for assistants";
    return protectedCount ? "1 of 2 files locked" : "File locks…";
  }
  const renderRow = (r: OutputCandidate) => (
    <div
      key={r.path}
      className="border-b border-[var(--ui-border)] py-2 last:border-0"
    >
      {r.known ? (
        <p className="text-sm">{r.title}</p>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <input
            type="checkbox"
            aria-label={"Include " + r.path}
            checked={selected.has(r.path)}
            disabled={busy}
            onChange={(e) => {
              const checked = e.target.checked;
              setSelected((s) => {
                const next = new Set(s);
                if (checked) next.add(r.path);
                else next.delete(r.path);
                return next;
              });
            }}
          />
          <input
            aria-label={"Title for " + r.path}
            className={input + " min-w-28 flex-1"}
            maxLength={500}
            value={r.title}
            disabled={busy || Boolean(r.existingRevision)}
            onChange={(e) => edit(r.path, { title: e.target.value })}
          />
          <select
            aria-label={"Type for " + r.path}
            className={input + " !w-auto"}
            value={r.type}
            disabled={busy || Boolean(r.existingRevision)}
            onChange={(e) =>
              edit(r.path, { type: e.target.value as DocumentType })
            }
          >
            {documentTypes.map((t) => (
              <option key={t.id} value={t.id}>
                {t.label}
              </option>
            ))}
          </select>
        </div>
      )}
      <div className="mt-1 flex items-start justify-between gap-3 pl-5 text-xs text-ink-muted">
        <div className="min-w-0 break-all">
          {r.existingRevision && <div>Link to existing document</div>}
          {r.path}
          {r.pdf && <div>Compiled PDF · {r.pdf}</div>}
        </div>
        <button
          type="button"
          className="shrink-0 underline"
          aria-label={"Assistant file locks for " + r.path}
          disabled={busy}
          onClick={() => setLockTarget(discoveredLockFiles(r))}
        >
          {lockLabel(r)}
        </button>
      </div>
      {errors[r.path] && (
        <p className="ui-notice ui-notice--error">{errors[r.path]}</p>
      )}
    </div>
  );
  const suggested = scan?.rows.filter((r) => !r.known && r.suggested) ?? [];
  const optional = scan?.rows.filter((r) => !r.known && !r.suggested) ?? [];
  const known = scan?.rows.filter((r) => r.known) ?? [];
  return (
    <div
      ref={ref}
      tabIndex={-1}
      role="dialog"
      aria-modal="true"
      aria-busy={busy}
      aria-labelledby={heading}
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--ui-scrim)] p-4"
    >
      <section className="ui-overlay-frame flex max-h-full w-full max-w-2xl flex-col p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 id={heading} className="text-base font-semibold">
            Discover outputs
          </h2>
          {scan && scan.rows.length > 1 && (
            <button
              type="button"
              className={button}
              disabled={busy}
              onClick={() => {
                setLockNotice("");
                setBulkOpen(true);
              }}
            >
              Lock multiple outputs…
            </button>
          )}
        </div>
        <p className="mt-1 text-sm text-ink-muted">
          {scan && <span className="block break-all mb-1">{scan.root}</span>}
          Choose the papers and presentations to add to Documents. You can
          change their titles and types here.
        </p>
        <div className="my-3 min-h-0 overflow-y-auto -mr-4 pr-4">
          {!scan && !error && (
            <p role="status">Looking through the project folder…</p>
          )}
          {suggested.length > 0 && (
            <div className="flex items-center justify-between text-xs">
              <strong>Suggested outputs ({suggested.length})</strong>
              <button
                className={button}
                disabled={busy}
                onClick={() => {
                  const all = suggested.every((r) => selected.has(r.path));
                  setSelected((s) => {
                    const next = new Set(s);
                    for (const r of suggested) {
                      if (all) next.delete(r.path);
                      else next.add(r.path);
                    }
                    return next;
                  });
                }}
              >
                {suggested.every((r) => selected.has(r.path))
                  ? "Clear suggested"
                  : "Select suggested"}
              </button>
            </div>
          )}
          {suggested.map(renderRow)}
          {optional.length > 0 && (
            <details
              className="mt-2"
              open={moreOpen}
              onToggle={(e) => setMoreOpen(e.currentTarget.open)}
            >
              <summary className="cursor-pointer text-sm">
                Other possible outputs ({optional.length})
              </summary>
              {moreOpen && optional.slice(0, moreLimit).map(renderRow)}
              {moreOpen && optional.length > moreLimit && (
                <button
                  className={button}
                  onClick={() => setMoreLimit((n) => n + 50)}
                >
                  Show more files
                </button>
              )}
            </details>
          )}
          {known.length > 0 && (
            <details
              className="mt-2"
              onToggle={(e) => setKnownOpen(e.currentTarget.open)}
            >
              <summary className="cursor-pointer text-sm">
                Already in Documents ({known.length})
              </summary>
              {knownOpen && known.map(renderRow)}
            </details>
          )}
          {scan && !scan.rows.length && (
            <p className="text-sm">
              No papers or slide decks found in this folder.
            </p>
          )}
          {scan?.partial && (
            <p className="mt-2 text-xs text-ink-muted">
              Some files could not be inspected or exceeded the scan limits. You
              can add a file directly from Documents.
            </p>
          )}
        </div>
        {error && (
          <p role="alert" className="ui-notice ui-notice--error">
            {error}
          </p>
        )}
        {lockNotice && (
          <p role="status" className="text-xs text-ink-muted">
            {lockNotice}
          </p>
        )}
        {connected && (
          <p className="text-ui-meta text-ink-muted">
            Skip this step with Continue to project. Choose Discover outputs in
            Documents later.
          </p>
        )}
        <footer className="mt-2 flex flex-wrap items-center justify-end gap-2">
          {progress && (
            <span role="status" className="mr-auto text-xs">
              {progress}
            </span>
          )}
          <button
            className={button}
            disabled={busy}
            onClick={() => void finish()}
          >
            {connected ? "Continue to project" : "Close"}
          </button>
          {!scan && error && (
            <button className={button} onClick={() => retry((n) => n + 1)}>
              Retry scan
            </button>
          )}
          {!!scan?.rows.some((r) => !r.known) && (
            <button
              className={primaryButton}
              disabled={
                busy ||
                !selected.size ||
                scan.rows.some((r) => selected.has(r.path) && !r.title.trim())
              }
              onClick={() => void add()}
            >
              {scan.rows.some((r) => selected.has(r.path) && r.existingRevision)
                ? "Save"
                : "Add"}{" "}
              {selected.size} {selected.size === 1 ? "output" : "outputs"}
            </button>
          )}
        </footer>
      </section>
      {bulkOpen && scan && (
        <BulkOutputLocks
          rows={scan.rows}
          root={scan.root}
          locks={locks}
          onClose={() => setBulkOpen(false)}
          onLocked={(count) => {
            setBulkOpen(false);
            setLockNotice(
              count +
                " " +
                (count === 1 ? "output protected" : "outputs protected") +
                " from assistant edits.",
            );
          }}
        />
      )}
      {lockTarget && scan && (
        <OutputFileLocks
          workspaceId={workspaceId}
          root={scan.root}
          target={lockTarget}
          locks={locks}
          onClose={() => setLockTarget(null)}
        />
      )}
    </div>
  );
}
