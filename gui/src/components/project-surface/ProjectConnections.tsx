import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-shell";
import {
  studioClient,
  type ProjectConnection,
  type ConnectionSettings,
} from "../../lib/studioClient";
import type { ProjectRecord } from "../../lib/projectClient";
import { displayPath } from "../../lib/displayPath";
import { muted, type SurfaceApi } from "./shared";
import type { RepositoryStatus } from "../../lib/repositoryClient";
import { Button, Field, Fold, Select, TextField } from "../../ui";
import { confirmDialog } from "../DialogService";

/** Each way to connect a folder, as the researcher chooses it. */
const PROVIDERS: { value: ConnectionSettings["provider"]; label: string }[] = [
  { value: "git", label: "Git" },
  { value: "overleaf", label: "Overleaf Git" },
  { value: "github", label: "GitHub" },
  { value: "dropbox", label: "Dropbox local folder" },
];
const providerLabel = (provider: string) =>
  PROVIDERS.find((option) => option.value === provider)?.label ?? provider;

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
  const disconnect = async () => {
    if (
      await confirmDialog(
        "Your files, saved versions and research history stay in this project.",
        {
          title: "Disconnect this folder?",
          confirmLabel: "Disconnect folder",
        },
      )
    )
      await save(false);
  };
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
              ? providerLabel("dropbox")
              : `${providerLabel(connection.body.provider)} · ${connection.body.remoteName}`}
          </p>
          <p className={muted}>{connection.body.basis}</p>
          {connection.body.webUrl && (
            <Button
              onClick={() =>
                void open(connection.body.webUrl!).catch(reportError)
              }
            >
              Open connected project
            </Button>
          )}
          <Button disabled={busy} onClick={() => void disconnect()}>
            Disconnect…
          </Button>
        </>
      ) : (
        <>
          <Field label="Connect this folder through">
            {(field) => (
              <Select
                id={field.id}
                labelledBy={field.labelId}
                className="w-full"
                value={provider}
                onChange={setProvider}
                options={PROVIDERS}
              />
            )}
          </Field>
          {provider !== "git" && (
            <TextField
              type="url"
              label="Project link (optional)"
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
          )}
          <p className={muted}>
            {provider === "dropbox"
              ? "Choose a local Dropbox folder and make its files available offline. Check sync status in Dropbox."
              : `Use an existing clone and select its remote in Version control. ${repository?.remote ? `Selected: ${repository.remote.name}.` : "No remote selected."}`}
          </p>
          <Button
            disabled={busy || !loaded || !workspace?.root}
            onClick={() => void save(true)}
          >
            Connect existing folder
          </Button>
        </>
      )}
      {provider !== "dropbox" && (
        <Button onClick={() => setTab("version-control")}>
          Open version control
        </Button>
      )}
      {provider === "overleaf" && (
        <div className={muted}>
          <p>
            Requires an Overleaf plan with Git access. Git sync may lose tracked
            changes or comments. Use one sync method for this folder.
          </p>
          <Fold variant="quiet" title="Overleaf Git setup" className="mt-2">
            <p>
              Use your Git credential manager with username “git” and an
              Overleaf token. Overleaf does not support branches, tags, or Git
              LFS.
            </p>
          </Fold>
        </div>
      )}
    </section>
  );
}
