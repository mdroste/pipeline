import { useEffect, useRef, useState } from "react";
import BulkOutputLocks from "./BulkOutputLocks";
import OutputFileLocks from "./OutputFileLocks";
import useAgentFileLocks from "../../hooks/useAgentFileLocks";
import {
  discoveredLockFiles,
  type OutputLockFiles,
} from "../../lib/outputLockFiles";
import {
  addDiscoveredOutput,
  discoverOutputs,
  type Discovery,
  type OutputCandidate,
} from "../../lib/projectRoots";
import { documentTypes, type DocumentType } from "../../lib/documentTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Dialog from "../../ui/Dialog";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";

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
        if (!controller.signal.aborted)
          setError(
            "Couldn't look through the project folder. " +
              workbenchErrorMessage(e),
          );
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
        "Couldn't add some outputs. They are still selected, so you can retry.",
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
    <div key={r.path} className="border-b border-line py-2 last:border-0">
      {r.known ? (
        <p className="text-ui-label">{r.title}</p>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          <Checkbox
            label={"Include " + r.path}
            hideLabel
            checked={selected.has(r.path)}
            disabled={busy}
            onChange={(checked) => {
              setSelected((s) => {
                const next = new Set(s);
                if (checked) next.add(r.path);
                else next.delete(r.path);
                return next;
              });
            }}
          />
          <TextField
            label={"Title for " + r.path}
            hideLabel
            className="min-w-28 flex-1"
            maxLength={500}
            value={r.title}
            disabled={busy || Boolean(r.existingRevision)}
            onChange={(e) => edit(r.path, { title: e.target.value })}
          />
          <Select
            label={"Type for " + r.path}
            size="sm"
            value={r.type}
            disabled={busy || Boolean(r.existingRevision)}
            onChange={(type: DocumentType) => edit(r.path, { type })}
            options={documentTypes.map((t) => ({
              value: t.id,
              label: t.label,
            }))}
          />
        </div>
      )}
      <div className="mt-1 flex items-start justify-between gap-3 pl-5 text-ui-meta text-ink-muted">
        <div className="min-w-0 break-all">
          {r.existingRevision && <div>Link to existing document</div>}
          {r.path}
          {r.pdf && <div>Compiled PDF · {r.pdf}</div>}
        </div>
        <Button
          variant="link"
          size="sm"
          className="shrink-0"
          aria-label={"Assistant file locks for " + r.path}
          disabled={busy}
          onClick={() => setLockTarget(discoveredLockFiles(r))}
        >
          {lockLabel(r)}
        </Button>
      </div>
      {errors[r.path] && (
        <Notice tone="error" className="mt-2">
          Couldn't add this output. {errors[r.path]}
        </Notice>
      )}
    </div>
  );
  const suggested = scan?.rows.filter((r) => !r.known && r.suggested) ?? [];
  const optional = scan?.rows.filter((r) => !r.known && !r.suggested) ?? [];
  const known = scan?.rows.filter((r) => r.known) ?? [];
  const notices = (error || lockNotice) && (
    <div className="space-y-2">
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      {lockNotice && (
        <p role="status" className="text-ui-meta text-ink-muted">
          {lockNotice}
        </p>
      )}
    </div>
  );
  return (
    <>
      <Dialog
        open
        size="lg"
        title="Discover outputs"
        description={
          <>
            {scan && <span className="mb-1 block break-all">{scan.root}</span>}
            Choose the papers and presentations to add to Documents. You can
            change their titles and types here.
          </>
        }
        onClose={() => void finish()}
        dismissible={!busy}
        toolbar={notices || undefined}
        footer={
          <>
            {progress ? (
              <span role="status" className="mr-auto text-ui-meta">
                {progress}
              </span>
            ) : (
              scan &&
              scan.rows.length > 1 && (
                <Button
                  className="mr-auto"
                  disabled={busy}
                  onClick={() => {
                    setLockNotice("");
                    setBulkOpen(true);
                  }}
                >
                  Lock multiple outputs…
                </Button>
              )
            )}
            <Button disabled={busy} onClick={() => void finish()}>
              {connected ? "Continue to project" : "Close"}
            </Button>
            {!scan && error && (
              <Button onClick={() => retry((n) => n + 1)}>Retry</Button>
            )}
            {!!scan?.rows.some((r) => !r.known) && (
              <Button
                variant="primary"
                disabled={
                  busy ||
                  !selected.size ||
                  scan.rows.some((r) => selected.has(r.path) && !r.title.trim())
                }
                onClick={() => void add()}
              >
                {scan.rows.some(
                  (r) => selected.has(r.path) && r.existingRevision,
                )
                  ? "Save"
                  : "Add"}{" "}
                {selected.size} {selected.size === 1 ? "output" : "outputs"}
              </Button>
            )}
          </>
        }
      >
        <div aria-busy={busy}>
          {!scan && !error && (
            <Spinner label="Looking through the project folder…" />
          )}
          {suggested.length > 0 && (
            <div className="flex items-center justify-between text-ui-meta">
              <strong>Suggested outputs ({suggested.length})</strong>
              <Button
                size="sm"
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
              </Button>
            </div>
          )}
          {suggested.map(renderRow)}
          {optional.length > 0 && (
            <details
              className="mt-2"
              open={moreOpen}
              onToggle={(e) => setMoreOpen(e.currentTarget.open)}
            >
              <summary className="cursor-pointer text-ui-label">
                Other possible outputs ({optional.length})
              </summary>
              {moreOpen && optional.slice(0, moreLimit).map(renderRow)}
              {moreOpen && optional.length > moreLimit && (
                <Button onClick={() => setMoreLimit((n) => n + 50)}>
                  Show more files
                </Button>
              )}
            </details>
          )}
          {known.length > 0 && (
            <details
              className="mt-2"
              onToggle={(e) => setKnownOpen(e.currentTarget.open)}
            >
              <summary className="cursor-pointer text-ui-label">
                Already in Documents ({known.length})
              </summary>
              {knownOpen && known.map(renderRow)}
            </details>
          )}
          {scan && !scan.rows.length && (
            <EmptyState title="No papers or slide decks found in this folder." />
          )}
          {scan?.partial && (
            <p className="mt-2 text-ui-meta text-ink-muted">
              Some files couldn't be read or were too large to check. You can
              add a file directly from Documents.
            </p>
          )}
          {connected && (
            <p className="mt-3 text-ui-meta text-ink-muted">
              Skip this step with Continue to project. Choose Discover outputs
              in Documents later.
            </p>
          )}
        </div>
      </Dialog>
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
    </>
  );
}
