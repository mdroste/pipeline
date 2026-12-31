// The Remotes panel: which remote and branch the current branch pushes to and
// pulls from, and how the two compare. It opens from the page's ⋯ menu and from
// Choose remote. It stays mounted while closed, so a choice made here survives.
import { useState, type ReactNode } from "react";
import { remoteAddress } from "../../lib/repositoryClient";
import type {
  RepositoryView,
  VersionControlAction,
} from "../../lib/versionControlClient";
import { Button, Field, Select, Sheet, TextField } from "../../ui";
import DiffView from "./DiffView";

export default function RemoteDestinations({
  workspaceId,
  view,
  busy,
  open,
  onClose,
  onAct,
  onAdd,
  status,
}: {
  workspaceId: string;
  view: RepositoryView;
  busy: boolean;
  open: boolean;
  onClose: () => void;
  onAct: (action: VersionControlAction) => Promise<boolean>;
  onAdd: () => void;
  /** A failed action or one that is running, which the panel would cover. */
  status?: ReactNode;
}) {
  const remotes =
    view.remotes ?? (view.status.remote ? [view.status.remote] : []);
  const [name, setName] = useState(view.status.remote?.name ?? "");
  // A branch with nowhere to go yet usually keeps its own name there.
  const own = view.status.destinationNeeded ? (view.status.branch ?? "") : "";
  const [branch, setBranch] = useState(
    view.status.upstream?.startsWith(`${name}/`)
      ? view.status.upstream.slice(name.length + 1)
      : own,
  );
  const selected = remotes.find((remote) => remote.name === name);
  const [comparison, setComparison] = useState<{
    base: string;
    target: string;
  } | null>(null);
  return (
    <Sheet open={open} onClose={onClose} title="Remotes" width={560}>
      {status}
      <div className="space-y-4 p-4 text-ui-label">
        <Field label="Remote" help="Push and pull use this remote.">
          {(field) => (
            <Select
              id={field.id}
              labelledBy={field.labelId}
              describedBy={field.describedBy}
              className="w-full"
              value={name}
              placeholder="Choose a remote"
              onChange={(next) => {
                setName(next);
                const to = remotes.find((remote) => remote.name === next);
                setBranch(to?.provider === "overleaf" ? "" : own);
              }}
              options={remotes.map((remote) => {
                const address = remoteAddress(remote);
                return {
                  value: remote.name,
                  label:
                    address === remote.name
                      ? remote.name
                      : `${remote.name} · ${address}`,
                };
              })}
            />
          )}
        </Field>
        <TextField
          label="Branch on the remote"
          value={branch}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          onChange={(event) => setBranch(event.target.value)}
          placeholder={
            selected?.provider === "overleaf"
              ? "Existing main or master"
              : (view.status.branch ?? "main")
          }
        />
        {selected?.provider === "overleaf" && (
          <p>
            Local review branches publish to Overleaf’s existing main or master
            branch. Check the remote first. Git exchange can lose tracked
            changes and comments. Use an export copy when those must be
            preserved.
          </p>
        )}
        <div className="ui-actions">
          <Button
            variant="primary"
            disabled={busy || !name || !branch}
            onClick={() =>
              void onAct({ kind: "selectRemote", name, branch }).then(
                (done) => done && onClose(),
              )
            }
          >
            Use this remote
          </Button>
          <Button disabled={busy} onClick={onAdd}>
            Add remote…
          </Button>
        </div>
        <div className="ui-actions border-t border-line pt-4">
          <Button
            disabled={busy || !view.status.remote}
            onClick={() => void onAct({ kind: "fetch" })}
          >
            Check selected remote
          </Button>
          <Button
            disabled={busy || !view.status.head || !view.status.remoteHead}
            onClick={() =>
              setComparison({
                base: view.status.head!,
                target: view.status.remoteHead!,
              })
            }
          >
            Compare with selected remote
          </Button>
        </div>
        {comparison && (
          <>
            <p>
              Committed versions: local {comparison.base.slice(0, 10)} → remote{" "}
              {comparison.target.slice(0, 10)}. Working edits are separate.
              {(comparison.base !== view.status.head ||
                comparison.target !== view.status.remoteHead) &&
                " The remote changed. Compare again before applying."}
            </p>
            <DiffView
              workspaceId={workspaceId}
              request={{ kind: "compare", ...comparison }}
              stamp={comparison.target}
            />
          </>
        )}
      </div>
    </Sheet>
  );
}
