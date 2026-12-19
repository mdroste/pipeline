import { useMemo, useRef, useState } from "react";
import type useAgentFileLocks from "../../hooks/useAgentFileLocks";
import { documentTypes } from "../../lib/documentTypes";
import { outputPathKey } from "../../lib/outputLockFiles";
import type { OutputCandidate } from "../../lib/projectRoots";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";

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

  const toolbar = (
    <div className="space-y-2">
      <div className="flex flex-wrap gap-2">
        <TextField
          type="search"
          data-autofocus
          label="Search outputs by title or path"
          hideLabel
          placeholder="Search titles or paths"
          className="min-w-32 flex-1"
          value={query}
          disabled={saving}
          onChange={(e) => {
            setQuery(e.target.value);
            setLimit(100);
          }}
        />
        <Select
          label="Filter by output type"
          value={type}
          disabled={saving}
          onChange={(value) => {
            setType(value);
            setLimit(100);
          }}
          options={[
            { value: "", label: "All types" },
            ...documentTypes
              .filter((t) => t.id === type || rows.some((r) => r.type === t.id))
              .map((t) => ({ value: t.id as string, label: t.label })),
          ]}
        />
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Checkbox
          label={"Select all matching outputs (" + available.length + ")"}
          checked={all}
          indeterminate={!all && matchingChosen > 0}
          disabled={blocked || !available.length}
          onChange={(checked) =>
            toggle(
              available.map((o) => o.id),
              checked,
            )
          }
        />
        {documentFilters && (archivedOnly || rows.some((r) => r.archived)) && (
          <Checkbox
            label="Archived only"
            checked={archivedOnly}
            disabled={saving}
            onChange={(checked) => {
              setArchivedOnly(checked);
              setLimit(100);
            }}
          />
        )}
      </div>
      {resolving && (
        <Spinner inline label="Checking for paired sources and PDFs…" />
      )}
      {notice && (
        <fieldset disabled={saving} className="contents">
          {notice}
        </fieldset>
      )}
      {!locks.paths && !locks.error && (
        <Spinner inline label="Reading file locks…" />
      )}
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
            ? "Couldn't lock the files. " + error
            : "Couldn't read the file locks. " + locks.error}
        </Notice>
      )}
    </div>
  );

  return (
    <Dialog
      open
      size="lg"
      title="Lock multiple outputs"
      description={
        documentFilters
          ? "Choose the working files in Documents to protect from assistant edits."
          : "Choose the working files to protect from assistant edits. Your import choices stay as selected."
      }
      onClose={onClose}
      dismissible={!saving}
      toolbar={toolbar}
      bodyClassName="py-0"
      footer={
        <>
          <span role="status" className="mr-auto text-ui-meta text-ink-muted">
            {saving ? "Locking files…" : chosen.length + " selected"}
            {chosen.length > matchingChosen &&
              " · " + (chosen.length - matchingChosen) + " hidden by filters"}
          </span>
          <Button disabled={saving} onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="primary"
            disabled={blocked || !newLocks.size}
            onClick={() => void apply()}
          >
            Lock {newLocks.size} {newLocks.size === 1 ? "file" : "files"}
          </Button>
        </>
      }
    >
      {matches.slice(0, limit).map(({ row, id, files, eligible }) => (
        <Checkbox
          key={id}
          className="border-b border-line py-2 last:border-0"
          aria-label={
            row.documentId
              ? "Lock " + row.title + " · " + row.path
              : "Lock " + row.path
          }
          checked={eligible && selection.has(id)}
          disabled={blocked || !eligible}
          onChange={(checked) => toggle([id], checked)}
          label={
            <span className="break-words font-medium">
              {row.title || row.path}
              {row.archived && (
                <span className="ml-2 text-ui-meta font-normal text-ink-muted">
                  Archived
                </span>
              )}
            </span>
          }
          description={files.map(({ path, rule }, index) => (
            <span className="block break-all" key={path}>
              {index === 1
                ? "Compiled PDF · "
                : documentFilters && !row.pdf && !resolving
                  ? /\.pdf$/i.test(path)
                    ? "PDF only · "
                    : "Source only · "
                  : ""}
              {path}
              {rule && <span title={"Protected by " + rule}> · Locked</span>}
            </span>
          ))}
        />
      ))}
      {!matches.length && (
        <p className="py-3 text-ui-label text-ink-muted">No matches.</p>
      )}
      {matches.length > limit && (
        <Button className="my-2" onClick={() => setLimit((n) => n + 100)}>
          Show more outputs
        </Button>
      )}
    </Dialog>
  );
}
