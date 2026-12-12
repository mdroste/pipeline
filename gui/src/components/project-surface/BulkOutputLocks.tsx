import { useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import useModalDialog from "../../hooks/useModalDialog";
import type useAgentFileLocks from "../../hooks/useAgentFileLocks";
import { documentTypes } from "../../lib/documentTypes";
import { outputPathKey } from "../../lib/outputLockFiles";
import type { OutputCandidate } from "../../lib/projectRoots";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { button, input, primaryButton } from "../../ui/classes";

export type BulkLockRow = Pick<
  OutputCandidate,
  "title" | "type" | "path" | "pdf"
> & {
  documentId?: string;
  archived?: boolean;
};
interface DocumentFilters {
  query: string;
  type: string;
  archived: boolean;
}

export default function BulkOutputLocks({
  rows,
  documentFilters,
  resolving = false,
  notice,
  root,
  locks,
  onLocked,
  onClose,
}: {
  rows: BulkLockRow[];
  documentFilters?: DocumentFilters;
  resolving?: boolean;
  notice?: React.ReactNode;
  root: string;
  locks: ReturnType<typeof useAgentFileLocks>;
  onLocked: (count: number) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState(documentFilters?.query ?? "");
  const [type, setType] = useState(documentFilters?.type ?? "");
  const [archivedOnly, setArchivedOnly] = useState(
    documentFilters?.archived ?? false,
  );
  const [limit, setLimit] = useState(100);
  const [selection, setSelection] = useState<Set<string>>(new Set());
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const pending = useRef(false);
  const heading = useId();
  const ref = useModalDialog<HTMLDivElement>(
    () => {
      if (!pending.current) onClose();
    },
    true,
    true,
  );

  const outputs = useMemo(
    () =>
      rows.map((row) => {
        const paths = row.pdf ? [row.path, row.pdf] : [row.path];
        const files = paths.map((path) => {
          const { direct, folder } = locks.protection(path);
          return { path, rule: folder ?? direct };
        });
        return {
          row,
          id: row.documentId ?? row.path,
          files,
          eligible: files.some((file) => !file.rule),
          search: [row.title, ...paths].join("\n").toLowerCase(),
        };
      }),
    [rows, locks.protection],
  );
  const search = query.trim().toLowerCase();
  const matches = outputs.filter(
    (o) =>
      (!type || o.row.type === type) &&
      (!archivedOnly || o.row.archived) &&
      o.search.includes(search),
  );
  const available = matches.filter((o) => o.eligible);
  const chosen = outputs.filter((o) => o.eligible && selection.has(o.id));
  const matchingChosen = available.filter((o) => selection.has(o.id)).length;
  const all = available.length > 0 && matchingChosen === available.length;
  const blocked = saving || resolving || !locks.paths;
  const paths = new Map<string, string>();
  const newLocks = new Set<string>();
  for (const o of chosen) {
    for (const file of o.files) {
      const key = outputPathKey(file.path);
      paths.set(key, file.path);
      if (!file.rule) newLocks.add(key);
    }
  }
  function toggle(keys: string[], checked: boolean) {
    setSelection((current) => {
      const next = new Set(current);
      for (const key of keys) {
        if (checked) next.add(key);
        else next.delete(key);
      }
      return next;
    });
    setError("");
  }
  async function apply() {
    if (blocked || pending.current || !chosen.length) return;
    pending.current = true;
    setSaving(true);
    setError("");
    try {
      await locks.setOutputFiles(root, [...paths.values()], true);
      onLocked(chosen.length);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      pending.current = false;
      setSaving(false);
    }
  }

  return createPortal(
    <div
      ref={ref}
      role="dialog"
      aria-modal="true"
      aria-labelledby={heading}
      tabIndex={-1}
      className="fixed inset-0 z-[70] flex items-center justify-center bg-[var(--ui-scrim)] p-4"
    >
      <section className="ui-overlay-frame flex max-h-full w-full max-w-2xl flex-col gap-3 p-5">
        <header>
          <h2 id={heading} className="text-base font-semibold">
            Lock multiple outputs
          </h2>
          <p className="mt-1 text-sm text-ink-muted">
            {documentFilters
              ? "Choose the working files in Documents to protect from assistant edits."
              : "Choose the working files to protect from assistant edits. Your import choices stay as selected."}
          </p>
        </header>
        <div className="flex flex-wrap gap-2">
          <input
            type="search"
            data-autofocus
            aria-label="Search outputs by title or path"
            placeholder="Search titles or paths"
            className={input + " min-w-32 flex-1"}
            value={query}
            disabled={saving}
            onChange={(e) => {
              setQuery(e.target.value);
              setLimit(100);
            }}
          />
          <select
            aria-label="Filter by output type"
            value={type}
            className={input + " !w-auto"}
            disabled={saving}
            onChange={(e) => {
              setType(e.target.value);
              setLimit(100);
            }}
          >
            <option value="">All types</option>
            {documentTypes
              .filter((t) => t.id === type || rows.some((r) => r.type === t.id))
              .map((t) => (
                <option key={t.id} value={t.id}>
                  {t.label}
                </option>
              ))}
          </select>
        </div>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <label className="flex items-center gap-2 text-sm">
            <input
              type="checkbox"
              checked={all}
              ref={(element) => {
                if (element) element.indeterminate = !all && matchingChosen > 0;
              }}
              disabled={blocked || !available.length}
              onChange={(e) =>
                toggle(
                  available.map((o) => o.id),
                  e.target.checked,
                )
              }
            />
            Select all matching outputs ({available.length})
          </label>
          {documentFilters &&
            (archivedOnly || rows.some((r) => r.archived)) && (
              <label className="flex items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={archivedOnly}
                  disabled={saving}
                  onChange={(e) => {
                    setArchivedOnly(e.target.checked);
                    setLimit(100);
                  }}
                />
                Archived only
              </label>
            )}
        </div>
        <div className="min-h-0 overflow-y-auto -mr-4 pr-4 border-y border-[var(--ui-border)]">
          {matches.slice(0, limit).map(({ row, id, files, eligible }) => (
            <label
              key={id}
              className="flex cursor-pointer items-start gap-2 border-b border-[var(--ui-border)] py-2 last:border-0"
            >
              <input
                type="checkbox"
                className="mt-1"
                aria-label={
                  row.documentId
                    ? "Lock " + row.title + " · " + row.path
                    : "Lock " + row.path
                }
                checked={eligible && selection.has(id)}
                disabled={blocked || !eligible}
                onChange={(e) => toggle([id], e.target.checked)}
              />
              <span className="min-w-0 flex-1">
                <span className="block break-words text-sm font-medium">
                  {row.title || row.path}
                  {row.archived && (
                    <span className="ml-2 text-xs font-normal text-ink-muted">
                      Archived
                    </span>
                  )}
                </span>
                {files.map(({ path, rule }, index) => (
                  <span
                    className="block break-all text-xs text-ink-muted"
                    key={path}
                  >
                    {index === 1
                      ? "Compiled PDF · "
                      : documentFilters && !row.pdf && !resolving
                        ? /\.pdf$/i.test(path)
                          ? "PDF only · "
                          : "Source only · "
                        : ""}
                    {path}
                    {rule && (
                      <span title={"Protected by " + rule}> · Locked</span>
                    )}
                  </span>
                ))}
              </span>
            </label>
          ))}
          {!matches.length && (
            <p className="py-3 text-sm text-ink-muted">No matching outputs.</p>
          )}
          {matches.length > limit && (
            <button
              type="button"
              className={button + " my-2"}
              onClick={() => setLimit((n) => n + 100)}
            >
              Show more outputs
            </button>
          )}
        </div>
        {resolving && (
          <p className="text-xs text-ink-muted" role="status">
            Checking for paired sources and PDFs…
          </p>
        )}
        {notice && (
          <fieldset disabled={saving} className="contents">
            {notice}
          </fieldset>
        )}
        {!locks.paths && !locks.error && (
          <p role="status" className="text-xs">
            Reading file locks…
          </p>
        )}
        {(error || locks.error) && (
          <p role="alert" className="ui-notice ui-notice--error">
            {error || locks.error}{" "}
            {locks.error && (
              <button type="button" className={button} onClick={locks.reload}>
                Retry
              </button>
            )}
          </p>
        )}
        <footer className="flex flex-wrap items-center justify-end gap-2">
          <span role="status" className="mr-auto text-xs text-ink-muted">
            {saving ? "Locking files…" : chosen.length + " selected"}
            {chosen.length > matchingChosen &&
              " · " + (chosen.length - matchingChosen) + " hidden by filters"}
          </span>
          <button
            type="button"
            className={button}
            disabled={saving}
            onClick={onClose}
          >
            Cancel
          </button>
          <button
            type="button"
            className={primaryButton}
            disabled={blocked || !newLocks.size}
            onClick={() => void apply()}
          >
            Lock {newLocks.size} {newLocks.size === 1 ? "file" : "files"}
          </button>
        </footer>
      </section>
    </div>,
    document.body,
  );
}
