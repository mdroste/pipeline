import { useRef, useState } from "react";
import { releaseClient } from "../lib/workbench/releaseClient";
import { confirmDialog } from "./DialogService";
import type { StorageReport, PrunePlan } from "../lib/workbench/releaseTypes";
import { Button, Checkbox } from "../ui";
const mb = (bytes: number) =>
  `${(bytes / 1_000_000).toFixed(bytes < 1_000_000 ? 2 : 1)} MB`;
const plural = (count: number, noun: string) =>
  `${count} ${noun}${count === 1 ? "" : "s"}`;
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
        <p role="status" className="mb-3 text-sm">
          {notice}
        </p>
      )}
      <section>
        <h3 className="settings-section-title">Disk use</h3>
        <p className="settings-section-description">
          See what uses space, then move what you no longer need to Trash.
        </p>
        <Button
          size="sm"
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
          <div className="mt-2 space-y-2 text-xs">
            <p className="text-ink-muted">{storage.note}</p>
            <table className="w-full text-left">
              <thead>
                <tr>
                  <th>Category</th>
                  <th>Size</th>
                  <th>Items</th>
                  <th>Remove</th>
                </tr>
              </thead>
              <tbody>
                {storage.categories.map((c) => (
                  <tr key={c.key} className="border-t align-top">
                    <td className="py-1 pr-2">
                      {c.label}
                      <p className="text-ink-muted">{c.note}</p>
                    </td>
                    <td className="py-1 pr-2">
                      {c.partial ? "at least " : ""}
                      {mb(c.bytes)}
                    </td>
                    <td className="py-1 pr-2">
                      {c.partial ? "at least " : ""}
                      {c.entries}
                    </td>
                    <td className="py-1">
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
                      `Moved ${plural(plan.entries.length, "item")} (${mb(plan.bytes)}) to Trash. Restore or empty Trash below.`,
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
                {mb(prunePlan.bytes)}).
              </p>
            )}
            {storage.trash.map((t) => (
              <div key={t.id} className="flex items-center gap-2 border-t pt-1">
                <span className="min-w-0 flex-1 truncate">
                  {storage.categories.find((c) => c.key === t.category)
                    ?.label ?? t.category}{" "}
                  · {mb(t.sizeBytes)} · {t.originalPath}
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
