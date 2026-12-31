import { useState, type FormEvent } from "react";
import { openExternal } from "../../lib/externalLinks";
import { Button, Checkbox, EmptyState, Fold, TextField } from "../../ui";
import type { RepositoryRemote } from "../../lib/repositoryClient";
import type {
  VersionControlAction,
  VersionControlState,
} from "../../lib/versionControlClient";

/** The page before a repository exists: one step at a time, in order. */
export function RepositorySetup({
  state,
  busy,
  onAct,
  onAttachFolder,
  onCancel,
}: {
  state: Exclude<VersionControlState, { state: "ready" }>;
  busy: boolean;
  onAct: (action: VersionControlAction) => Promise<boolean>;
  onAttachFolder: () => void;
  onCancel?: () => void;
}) {
  const [cloneUrl, setCloneUrl] = useState("");
  if (state.state === "noFolder")
    return (
      <EmptyState
        title="No folder attached yet."
        description="Git records versions of the files in a project’s folder."
        action={
          <Button variant="primary" onClick={onAttachFolder}>
            Attach folder
          </Button>
        }
      />
    );
  if (state.state === "gitMissing")
    return (
      <EmptyState
        title="Git isn’t installed on this computer."
        description="Install Git, then come back to this page."
        action={
          <Button
            variant="primary"
            onClick={() => void openExternal("https://git-scm.com/downloads")}
          >
            Get Git
          </Button>
        }
      />
    );
  return (
    <EmptyState
      title={
        state.problem
          ? "Git can’t read this folder."
          : "This folder isn’t tracked yet."
      }
      description={
        state.problem ?? "Git records versions of the files in this folder."
      }
      action={
        !state.problem && (
          <div className="space-y-3">
            <Button
              variant="primary"
              disabled={busy}
              onClick={() => void onAct({ kind: "initialize" })}
            >
              Start tracking this folder
            </Button>
            <Fold title="Clone from GitHub or Overleaf" className="text-left">
              <TextField
                label="Clone address"
                value={cloneUrl}
                onChange={(event) => setCloneUrl(event.target.value)}
                placeholder="https://github.com/owner/repository.git"
                spellCheck={false}
                autoCapitalize="off"
                autoCorrect="off"
              />
              <p className="text-ui-meta">
                The attached folder must be empty. For Overleaf, sign in with
                the username “git” and a token from your Overleaf settings. Keep
                the token out of this address.
              </p>
              <div className="flex flex-wrap gap-2">
                <Button
                  disabled={busy || !cloneUrl.trim()}
                  onClick={() => void onAct({ kind: "clone", url: cloneUrl })}
                >
                  {busy ? "Cloning…" : "Clone into attached folder"}
                </Button>
                {busy && onCancel && (
                  <Button onClick={onCancel}>Stop clone</Button>
                )}
              </div>
            </Fold>
          </div>
        )
      }
    />
  );
}

const HOSTS = [
  { name: "GitHub", create: "https://github.com/new" },
  { name: "Bitbucket", create: "https://bitbucket.org/repo/create" },
];

/** Connects a repository made on a host's own site. Pipeline holds no account
 * with either host, so creating the repository happens there. */
export function ConnectRemote({
  remote = null,
  another = false,
  busy,
  onAct,
  onDone,
}: {
  /** The remote this replaces. Git keeps the name and any others. */
  remote?: RepositoryRemote | null;
  /** There are other remotes, and one may be called `origin`. */
  another?: boolean;
  busy: boolean;
  onAct: (action: VersionControlAction) => Promise<boolean>;
  onDone: () => void;
}) {
  const [url, setUrl] = useState("");
  const [name, setName] = useState(remote || another ? "research" : "origin");
  const [replace, setReplace] = useState(false);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (
      await onAct(
        replace ? { kind: "setRemote", url } : { kind: "addRemote", name, url },
      )
    )
      onDone();
  };
  return (
    <form className="vc-connect" onSubmit={(event) => void submit(event)}>
      {remote && (
        <Checkbox
          label={`Replace the address of ${remote.name}`}
          checked={replace}
          onChange={setReplace}
        />
      )}
      {!replace && (
        <TextField
          label="Remote name"
          value={name}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          onChange={(event) => setName(event.target.value)}
        />
      )}
      <p>
        Create an empty remote repository, without a README or license, and
        paste its address here.
      </p>
      <div className="vc-connect-hosts">
        {HOSTS.map((host) => (
          <Button
            key={host.name}
            onClick={() => void openExternal(host.create)}
          >
            Create on {host.name}
          </Button>
        ))}
      </div>
      <TextField
        label="Repository address"
        placeholder="https://github.com/owner/repository.git"
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        value={url}
        onChange={(event) => setUrl(event.target.value)}
      />
      <p className="vc-connect-note">
        Pipeline uses your computer&rsquo;s Git sign-in and never sees your
        password or token.
      </p>
      <Button variant="primary" type="submit" disabled={busy || !url.trim()}>
        {replace ? "Replace selected address" : "Add remote"}
      </Button>
    </form>
  );
}
