import { useRef, useState } from "react";
import { releaseClient } from "../lib/workbench/releaseClient";
import { confirmDialog } from "./DialogService";
import type { StorageReport, PrunePlan } from "../lib/workbench/releaseTypes";
import { Button, Checkbox, SectionHeading } from "../ui";
import { formatBytes, plural } from "../lib/format";
export default function WorkspaceStorageRetention({
  busy,
  onAction,
}: {
  busy: boolean;
  onAction: (action: () => Promise<void>) => void;
}) {
  const [storage, setStorage] = useState<StorageReport | null>(null);
  const [pruneKeys, setPruneKeys] = useState<string[]>([]);
  const [prunePlan, setPrunePlan] = useState<PrunePlan | null>(null);
  const pruneGeneration = useRef(0);
  const [notice, setNotice] = useState("");
  const toggle = (
    list: string[],
    set: (v: string[]) => void,
    key: string,
    on: boolean,
  ) => set(on ? [...list, key] : list.filter((k) => k !== key));
  return (
    <div className="min-w-0 overflow-x-auto">
      {notice && (
        <p role="status" className="mb-3 text-ui-body">
          {notice}
        </p>
      )}
      <section>
        <SectionHeading level={3} look="label">
          Disk use
        </SectionHeading>
        <Button
          className="mt-2"
          disabled={busy}
          onClick={() =>
            onAction(async () => {
              setStorage(await releaseClient.storageReport());
              setPrunePlan(null);
              pruneGeneration.current += 1;
            })
          }
        >
          Show disk use
        </Button>
        {storage && (
          <div className="mt-3 space-y-3 text-ui-meta">
            <p className="text-ink-muted">{storage.note}</p>
            <table className="ui-table">
              <thead>
                <tr>
                  <th scope="col">Category</th>
                  <th scope="col" className="num">
                    Size
                  </th>
                  <th scope="col" className="num">
                    Items
                  </th>
                  <th scope="col">Remove</th>
                </tr>
              </thead>
              <tbody>
                {storage.categories.map((c) => (
                  <tr key={c.key}>
                    <td>
                      {c.label}
                      <p className="text-ui-meta text-ink-muted">{c.note}</p>
                    </td>
                    <td className="num">
                      {c.partial ? "at least " : ""}
                      {formatBytes(c.bytes)}
                    </td>
                    <td className="num">
                      {c.partial ? "at least " : ""}
                      {c.entries.toLocaleString()}
                    </td>
                    <td>
                      {c.disposable ? (
                        <Checkbox
                          label={`Remove ${c.label}`}
                          hideLabel
                          checked={pruneKeys.includes(c.key)}
                          onChange={(checked) => {
                            pruneGeneration.current += 1;
                            setPrunePlan(null);
                            toggle(pruneKeys, setPruneKeys, c.key, checked);
                          }}
                        />
                      ) : (
                        <span className="text-ink-muted">Kept</span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                disabled={busy || !pruneKeys.length}
                onClick={() =>
                  onAction(async () => {
                    const generation = ++pruneGeneration.current;
                    setPrunePlan(null);
                    const plan = await releaseClient.pruneStorage(
                      pruneKeys,
                      false,
                    );
                    if (generation === pruneGeneration.current)
                      setPrunePlan(plan);
                  })
                }
              >
                Preview deletion
              </Button>
              <Button
                size="sm"
                disabled={busy || !prunePlan || prunePlan.applied}
                onClick={() =>
                  onAction(async () => {
                    const plan = await releaseClient.pruneStorage(
                      pruneKeys,
                      true,
                      prunePlan?.previewToken,
                    );
                    setPrunePlan(plan);
                    setStorage(await releaseClient.storageReport());
                    setNotice(
                      `Moved ${plural(plan.entries.length, "item")} (${formatBytes(plan.bytes)}) to Trash. Restore or empty Trash below.`,
                    );
                  })
                }
              >
                Move to Trash
              </Button>
              <Button
                size="sm"
                disabled={busy || !storage.trash.length}
                onClick={() =>
                  onAction(async () => {
                    if (
                      !(await confirmDialog(
                        `${plural(storage.trash.length, "item")} in Trash will be deleted. This can’t be undone.`,
                        {
                          title: "Permanently delete everything in Trash?",
                          confirmLabel: "Delete permanently",
                          destructive: true,
                        },
                      ))
                    )
                      return;
                    await releaseClient.emptyTrash();
                    setStorage(await releaseClient.storageReport());
                  })
                }
              >
                Empty Trash
              </Button>
            </div>
            {prunePlan && !prunePlan.applied && (
              <p>
                Choose Move to Trash to move{" "}
                {plural(prunePlan.entries.length, "item")} (
                {formatBytes(prunePlan.bytes)}).
              </p>
            )}
            {storage.trash.map((t) => (
              <div
                key={t.id}
                className="flex items-center gap-2 border-t border-line pt-2"
              >
                <span className="min-w-0 flex-1 truncate">
                  {storage.categories.find((c) => c.key === t.category)
                    ?.label ?? t.category}{" "}
                  · {formatBytes(t.sizeBytes)} · {t.originalPath}
                </span>
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() =>
                    onAction(async () => {
                      await releaseClient.restoreTrash(t.id);
                      setStorage(await releaseClient.storageReport());
                    })
                  }
                >
                  Restore
                </Button>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
