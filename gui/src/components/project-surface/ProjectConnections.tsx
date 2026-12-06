import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-shell";
import {
  studioClient,
  type ProjectConnection,
  type ConnectionSettings,
} from "../../lib/studioClient";
import type { ProjectRecord } from "../../lib/projectClient";
import { displayPath } from "../../lib/displayPath";
import { button, input, muted, type SurfaceApi } from "./shared";
import type { RepositoryStatus } from "../../lib/repositoryClient";

export default function ProjectConnections({
  workspaceId,
  workspace,
  reportError,
  run,
  setTab,
  repository,
  reopened = 0,
  onRepositoryStale,
}: SurfaceApi & {
  repository: RepositoryStatus | null;
  /** Changes each time the retained settings view is shown again. */
  reopened?: number;
  /** Asks for fresh Git status after the backend rejected a connection. */
  onRepositoryStale?: () => void;
}) {
  const [connection, setConnection] =
    useState<ProjectRecord<ProjectConnection> | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [provider, setProvider] =
    useState<ConnectionSettings["provider"]>("git");
  const [webUrl, setWebUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [recordsReload, setRecordsReload] = useState(0);
  // Another settings view may have connected or disconnected meanwhile, so
  // the record reloads on every return. The form keeps what the user typed
  // unless the saved record changed.
  const loadedFor = useRef<{
    workspaceId: string;
    revision: number;
  } | null>(null);
  useEffect(() => {
    let live = true;
    if (loadedFor.current?.workspaceId !== workspaceId) setLoaded(false);
    void studioClient
      .records(workspaceId, "connection")
      .then((records) => {
        if (!live) return;
        const saved = records[0] ?? null;
        const revision = saved?.revision ?? 0;
        const previous = loadedFor.current;
        loadedFor.current = { workspaceId, revision };
        setConnection(saved);
        if (
          previous?.workspaceId === workspaceId &&
          previous.revision === revision
        )
          return;
        setProvider(saved?.body.provider ?? "git");
        setWebUrl(saved?.body.webUrl ?? "");
        setLoaded(true);
      })
      .catch(reportError);
    return () => {
      live = false;
    };
  }, [workspaceId, reopened, recordsReload]);
  const save = (active: boolean) =>
    run(async () => {
      setBusy(true);
      try {
        const saved = await studioClient.mutate(workspaceId, {
          action: "saveConnection",
          expectedRevision: connection?.revision ?? 0,
          settings: active
            ? {
                provider,
                remoteName:
                  provider === "dropbox"
                    ? null
                    : (repository?.remote?.name ?? null),
                webUrl: webUrl.trim() || null,
                active,
              }
            : {
                provider: connection!.body.provider,
                remoteName: connection!.body.remoteName,
                webUrl: connection!.body.webUrl,
                active: false,
              },
        });
        loadedFor.current = { workspaceId, revision: saved.revision };
        setConnection(saved);
      } catch (cause) {
        // Show the remote and connection as they are now, then report the
        // rejection. The user decides whether to try again.
        onRepositoryStale?.();
        setRecordsReload((n) => n + 1);
        throw cause;
      } finally {
        setBusy(false);
      }
    });
  const active = connection?.body.active;
  return (
    <section className="space-y-3" aria-label="Project connections">
      <h3 className="font-semibold">Connections</h3>
      <p className={muted}>
        {displayPath(workspace?.root) ??
          "Attach your existing research folder first."}
      </p>
      {active ? (
        <>
          <p>
            {connection.body.provider === "dropbox"
              ? "Dropbox local folder"
              : `${connection.body.provider} · ${connection.body.remoteName}`}
          </p>
          <p className={muted}>{connection.body.basis}</p>
          <p className={muted}>
            Supported actions: {connection.body.capabilities.join(", ")}. Access
            to files does not add them to assistant context.
          </p>
          {connection.body.webUrl && (
            <button
              className={button}
              onClick={() =>
                void open(connection.body.webUrl!).catch(reportError)
              }
            >
              Open connected project
            </button>
          )}
          <button
            className={button}
            disabled={busy}
            onClick={() => void save(false)}
          >
            Disconnect
          </button>
          <p className={muted}>
            Disconnecting preserves your files, saved versions, and research
            history.
          </p>
        </>
      ) : (
        <>
          <label className="block text-ui-label">
            Connect this folder through
            <select
              className={input}
              value={provider}
              onChange={(event) =>
                setProvider(
                  event.target.value as ConnectionSettings["provider"],
                )
              }
            >
              <option value="git">Git</option>
              <option value="overleaf">Overleaf Git</option>
              <option value="github">GitHub</option>
              <option value="dropbox">Dropbox local folder</option>
            </select>
          </label>
          {provider !== "git" && (
            <label className="block text-ui-label">
              Project link (optional)
              <input
                type="url"
                className={input}
                value={webUrl}
                onChange={(event) => setWebUrl(event.target.value)}
                placeholder={
                  provider === "dropbox"
                    ? "https://www.dropbox.com/…"
                    : provider === "overleaf"
                      ? "https://www.overleaf.com/project/…"
                      : "https://github.com/owner/repository"
                }
              />
            </label>
          )}
          <p className={muted}>
            {provider === "dropbox"
              ? "Choose a local Dropbox folder and make its files available offline. Check sync status in Dropbox."
              : `Use an existing clone and select its remote in Version control. ${repository?.remote ? `Selected: ${repository.remote.name}.` : "No remote selected."}`}
          </p>
          <button
            className={button}
            disabled={busy || !loaded || !workspace?.root}
            onClick={() => void save(true)}
          >
            Connect existing folder
          </button>
        </>
      )}
      {provider !== "dropbox" && (
        <button className={button} onClick={() => setTab("version-control")}>
          Open version control
        </button>
      )}
      {provider === "overleaf" && (
        <div className={muted}>
          <p>
            Requires an Overleaf plan with Git access. Git sync may lose tracked
            changes or comments. Use one sync method for this folder.
          </p>
          <details className="mt-2">
            <summary>Overleaf Git setup</summary>
            <p className="mt-1">
              Use your Git credential manager with username “git” and an
              Overleaf token. Overleaf does not support branches, tags, or Git
              LFS.
            </p>
          </details>
        </div>
      )}
    </section>
  );
}
