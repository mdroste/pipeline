import { useId, useState } from "react";
import type {
  RepositoryView,
  VersionControlAction,
} from "../../lib/versionControlClient";
import { Button, Select, TextField } from "../../ui";
import DiffView from "./DiffView";

export default function RemoteDestinations({
  workspaceId,
  view,
  busy,
  open,
  onOpen,
  onAct,
  onAdd,
}: {
  workspaceId: string;
  view: RepositoryView;
  busy: boolean;
  open: boolean;
  onOpen: (open: boolean) => void;
  onAct: (action: VersionControlAction) => Promise<boolean>;
  onAdd: () => void;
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
  const remoteLabel = useId();
  const [comparison, setComparison] = useState<{
    base: string;
    target: string;
  } | null>(null);
  return (
    <details
      className="p-3 text-xs"
      open={open}
      onToggle={(event) => onOpen(event.currentTarget.open)}
    >
      <summary>Remote destinations</summary>
      <div className="mt-2 flex flex-wrap items-end gap-2">
        <div className="ui-field">
          <span id={remoteLabel} className="ui-field-label">
            Remote
          </span>
          <Select
            labelledBy={remoteLabel}
            size="sm"
            value={name}
            placeholder="Choose a remote"
            onChange={(next) => {
              setName(next);
              const to = remotes.find((remote) => remote.name === next);
              setBranch(to?.provider === "overleaf" ? "" : own);
            }}
            options={remotes.map((remote) => ({
              value: remote.name,
              label: `${remote.name} · ${[remote.host, remote.owner, remote.repo].filter(Boolean).join("/")}`,
            }))}
          />
        </div>
        <TextField
          label="Destination branch"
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
        <Button
          disabled={busy || !name || !branch}
          onClick={() => void onAct({ kind: "selectRemote", name, branch })}
        >
          Select destination
        </Button>
        <Button disabled={busy} onClick={onAdd}>
          Add remote…
        </Button>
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
      <p className="mt-2">
        Pull and publish use this destination. Adding another remote preserves
        existing addresses.
      </p>
      {selected?.provider === "overleaf" && (
        <p className="mt-2">
          Local review branches publish to Overleaf’s existing main or master
          branch. Check the remote first. Git exchange can lose tracked changes
          and comments; use an export copy when those must be preserved.
        </p>
      )}
      {comparison && (
        <div className="mt-3 max-h-96 overflow-auto">
          <p>
            Committed versions: local {comparison.base.slice(0, 10)} → remote{" "}
            {comparison.target.slice(0, 10)}. Working edits are separate.
            {(comparison.base !== view.status.head ||
              comparison.target !== view.status.remoteHead) &&
              " The destination changed; compare again before applying."}
          </p>
          <DiffView
            workspaceId={workspaceId}
            request={{ kind: "compare", ...comparison }}
            stamp={comparison.target}
          />
        </div>
      )}
    </details>
  );
}
