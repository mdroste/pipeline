import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import {
  checkSummary,
  localModelLabel,
  localModelsClient,
  modelAbilities,
  modelReads,
  modelSize,
  sameLocalModel,
  type LocalDownload,
  type LocalModel,
  type LocalOverview,
  type LocalSource,
} from "../../lib/localModels";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import { Menu, MenuItem } from "../../ui/Menu";
import Notice from "../../ui/Notice";
import { confirmDialog } from "../DialogService";
import Downloads from "./Downloads";
import "./local-models.css";
import { formatBytes } from "../../lib/format";

const GetModelDialog = lazy(() => import("./GetModelDialog"));

/** What a source needs before its models can be chosen. */
function need(source: LocalSource): string {
  switch (source.state) {
    case "running":
      return source.models.length ? "" : "No models yet";
    case "stopped":
      return "Not running";
    case "needsKey":
      return "Needs a key. Enter its address and key below.";
    case "notInstalled":
      return "Not installed";
    case "folder":
      return "To use one, set up Pipeline’s engine or import it into LM Studio";
  }
}

function installedVersions(downloads: LocalDownload[]) {
  return JSON.stringify(
    downloads
      .filter((d) => d.state === "done")
      .map((d) => [d.model, d.label, d.revision, d.job]),
  );
}

/** The download a model in Pipeline's list came from, if Pipeline made it. */
function ownDownload(model: LocalModel, downloads: LocalDownload[]) {
  return downloads.find(
    (item) =>
      item.state === "done" &&
      model.id.startsWith(`pipeline::${item.model}/`) &&
      model.id.toUpperCase().includes(item.label.toUpperCase()),
  );
}

/** What stands in the way of running a model here, or how its check went. */
function remark(model: LocalModel): string {
  if (model.room === "tooLarge") return "Too large for this computer";
  if (model.checked && !model.checked.usesTools)
    return checkSummary(model.checked);
  if (model.room === "notNow") return "Close some apps to run it";
  return "";
}

/** Actions for one model, behind a menu so the table stays quiet. */
function ModelActions({
  model,
  download,
  onCheck,
  onUpdate,
  onRemove,
}: {
  model: LocalModel;
  download?: LocalDownload;
  onCheck: () => void;
  onUpdate: () => void;
  onRemove: () => void;
}) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  return (
    <>
      <IconButton
        ref={anchor}
        size="sm"
        label={`Actions for ${model.name}`}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Icon name="more" size="sm" />
      </IconButton>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label={`Actions for ${model.name}`}
      >
        <MenuItem
          description={model.checked ? checkSummary(model.checked) : undefined}
          onSelect={onCheck}
        >
          Check this model
        </MenuItem>
        {download?.update && <MenuItem onSelect={onUpdate}>Update</MenuItem>}
        {download && (
          <MenuItem danger onSelect={onRemove}>
            Remove…
          </MenuItem>
        )}
      </Menu>
    </>
  );
}

/**
 * The models apps on this computer have downloaded. Choosing one saves it as
 * the local model; the apps keep and change their own files.
 */
export default function LocalModelList({
  serverUrl,
  value,
  onChange,
  onSources,
  onRefresh,
}: {
  serverUrl: string;
  value: string;
  onChange: (id: string) => void;
  onSources?: (sources: LocalSource[]) => void;
  /** Also reloads the lists other pickers show. */
  onRefresh: () => void;
}) {
  const [overview, setOverview] = useState<LocalOverview | null>(null);
  const [getting, setGetting] = useState(false);
  const [checking, setChecking] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [starting, setStarting] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const latest = useRef(0);
  const report = useRef(onSources);
  report.current = onSources;

  const load = useCallback(async () => {
    const request = ++latest.current;
    try {
      const found = await localModelsClient.overview(serverUrl);
      if (latest.current !== request) return;
      setError((previous) =>
        previous?.startsWith("Couldn’t look for models.") ? null : previous,
      );
      setOverview(found);
      report.current?.(found.sources);
    } catch (cause) {
      if (latest.current !== request) return;
      setError(
        `Couldn’t look for models. ${workbenchErrorMessage(cause)}`.trim(),
      );
    }
  }, [serverUrl]);
  useEffect(() => {
    void load();
    return () => {
      latest.current += 1;
    };
  }, [load]);

  const sources = overview?.sources ?? null;
  const engine = overview?.engine;
  const downloads = overview?.downloads ?? [];
  const moving =
    (engine?.received ?? null) !== null ||
    downloads.some(
      (item) =>
        item.cancelling || ["waiting", "downloading"].includes(item.state),
    );
  const refresh = useRef(onRefresh);
  refresh.current = onRefresh;
  const completed = installedVersions(downloads);
  const installed = engine?.installed;
  useEffect(() => {
    if (!moving) return;
    let live = true;
    let polling = false;
    const timer = window.setInterval(async () => {
      if (polling) return;
      polling = true;
      const request = latest.current;
      const [nextEngine, nextDownloads] = await localModelsClient
        .progress()
        .catch(() => [null, null] as const);
      polling = false;
      if (!live || latest.current !== request || !nextEngine || !nextDownloads)
        return;
      if (
        installedVersions(nextDownloads) !== completed ||
        installed !== nextEngine.installed
      ) {
        polling = true;
        await load();
        polling = false;
        if (live || latest.current === request + 1) refresh.current();
        return;
      }
      setOverview(
        (old) =>
          old && { ...old, engine: nextEngine, downloads: nextDownloads },
      );
    }, 1000);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [moving, load, completed, installed]);

  /** Does one thing, then shows the lists as they are after it. */
  const act = async (work: () => Promise<unknown>) => {
    setError(null);
    setNote(null);
    try {
      await work();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    }
    await load();
    onRefresh();
  };
  const setUpEngine = () => {
    const installing = localModelsClient.installEngine();
    // Shows the progress at once; the call itself ends with the download.
    setOverview(
      (old) => old && { ...old, engine: { ...old.engine, received: 0 } },
    );
    void act(() => installing);
  };
  const check = (model: LocalModel) => {
    setChecking(model.id);
    void act(async () => {
      const result = await localModelsClient.check(model.id);
      setNote(`${model.name}: ${checkSummary(result)}.`);
    }).finally(() => setChecking(null));
  };
  const removeDownload = async (item: LocalDownload) => {
    const sure =
      item.received === 0 ||
      (await confirmDialog(
        `Pipeline will remove its own files for this download (${formatBytes(item.received)} received). Shared files and files of uncertain origin will stay on disk.`,
        {
          title: `Remove ${item.model} ${item.label}?`,
          confirmLabel: "Remove",
          destructive: true,
        },
      ));
    if (sure)
      void act(() => localModelsClient.remove(item.job, item.state === "done"));
  };

  const start = async (source: LocalSource) => {
    setStarting(source.id);
    setError(null);
    try {
      await localModelsClient.start(source.id);
      await load();
      onRefresh();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setStarting(null);
    }
  };

  const site = (name: string, url: string) => (
    <a
      href={url}
      onClick={(event) => {
        event.preventDefault();
        setError(null);
        openUrl(url).catch((cause) =>
          setError(`Couldn’t open ${url}. ${workbenchErrorMessage(cause)}`),
        );
      }}
      className="cursor-pointer underline hover:text-ink"
    >
      {name}
    </a>
  );
  const listed = sources?.some((source) =>
    source.models.some((model) => sameLocalModel(model.id, value)),
  );

  return (
    <div className="local-models">
      <div className="settings-provider-header">
        <h3>On this computer</h3>
        {engine?.installed && (
          <Button onClick={() => setGetting(true)}>Get a model…</Button>
        )}
        {downloads.some((item) => item.state === "done") && (
          <Button
            variant="link"
            onClick={() => void act(localModelsClient.updates)}
          >
            Check for updates
          </Button>
        )}
        <Button
          variant="link"
          disabled={!sources || starting !== null}
          onClick={() => {
            void load();
            onRefresh();
          }}
        >
          Refresh
        </Button>
      </div>
      {error && (
        <Notice tone="error" role="alert">
          <p>{error}</p>
        </Notice>
      )}
      {engine?.interrupted && (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button
              size="sm"
              onClick={() => void act(localModelsClient.allowAgain)}
            >
              Allow local models
            </Button>
          }
        >
          <p>
            This computer restarted unexpectedly while Pipeline had{" "}
            {engine.interrupted} loaded. Pipeline won’t load a model again until
            you allow it. Choose a smaller model or Context size first.
          </p>
        </Notice>
      )}
      {engine?.supported && !engine.installed && (
        <div className="settings-row">
          <div className="settings-row-copy">
            <span className="settings-row-label">
              Run models in Pipeline, without another app
            </span>
            {engine.received !== null && (
              <p role="status" className="settings-row-description">
                {formatBytes(engine.received)} of{" "}
                {formatBytes(engine.downloadBytes)}
              </p>
            )}
          </div>
          <Button disabled={engine.received !== null} onClick={setUpEngine}>
            {engine.received !== null
              ? "Setting up…"
              : `Set up (${formatBytes(engine.downloadBytes)})`}
          </Button>
        </div>
      )}
      <Downloads
        downloads={downloads}
        onPause={(item) => void act(() => localModelsClient.pause(item.job))}
        onResume={(item) => void act(() => localModelsClient.resume(item.job))}
        onRemove={(item) => void removeDownload(item)}
      />
      {(checking || note) && (
        <p role="status" className="settings-row-description">
          {checking ? "Checking the model. This takes a minute or so…" : note}
        </p>
      )}
      {!sources && !error && (
        <p role="status" className="settings-row-description">
          Looking for models…
        </p>
      )}
      {sources?.every(
        (source) => !source.models.length && !source.canStart,
      ) && (
        <p className="settings-row-description">
          Models you download with {site("Ollama", "https://ollama.com")} or{" "}
          {site("LM Studio", "https://lmstudio.ai")} appear here.
        </p>
      )}
      {!!sources?.length && (
        <table aria-label="Models on this computer">
          {sources.map((source) => {
            const missing = need(source);
            return (
              <tbody key={source.id} aria-label={source.name}>
                <tr>
                  <th colSpan={5} scope="rowgroup">
                    <span className="local-models-source">
                      <span>{source.name}</span>
                      {missing && <span>{missing}</span>}
                      {source.canStart && (
                        <Button
                          disabled={starting !== null}
                          onClick={() => void start(source)}
                        >
                          {starting === source.id
                            ? "Starting…"
                            : `Start ${source.name}`}
                        </Button>
                      )}
                    </span>
                  </th>
                </tr>
                {source.models.map((model, index) => (
                  <tr key={model.id || `${model.name}-${index}`}>
                    <td>
                      {source.state === "running" ||
                      source.state === "stopped" ? (
                        <label>
                          <input
                            type="radio"
                            name="local-model"
                            className="ui-check-input"
                            checked={sameLocalModel(model.id, value)}
                            disabled={
                              source.state !== "running" ||
                              !model.id ||
                              model.room === "tooLarge"
                            }
                            onChange={() => onChange(model.id)}
                          />
                          <span>
                            {model.name}
                            {remark(model) && (
                              <span className="local-models-remark">
                                {remark(model)}
                              </span>
                            )}
                          </span>
                        </label>
                      ) : (
                        // No app here can run it.
                        <span className="text-ink-muted">{model.name}</span>
                      )}
                    </td>
                    <td>{modelAbilities(model)}</td>
                    <td>{modelReads(model)}</td>
                    <td>{modelSize(model)}</td>
                    <td>
                      {source.id === "pipeline" && (
                        <ModelActions
                          model={model}
                          download={ownDownload(model, downloads)}
                          onCheck={() => check(model)}
                          onUpdate={() => {
                            const item = ownDownload(model, downloads)!;
                            void act(() =>
                              localModelsClient.download(
                                item.model,
                                item.label,
                              ),
                            );
                          }}
                          onRemove={() =>
                            void removeDownload(ownDownload(model, downloads)!)
                          }
                        />
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            );
          })}
        </table>
      )}
      {engine?.loaded && (
        <div className="settings-row">
          <span className="settings-row-copy settings-row-description">
            {engine.loaded} is in memory.
          </span>
          <Button size="sm" onClick={() => void act(localModelsClient.unload)}>
            Unload
          </Button>
        </div>
      )}
      {getting && overview && (
        <Suspense>
          <GetModelDialog
            engine={overview.engine}
            token={overview.token}
            onClose={() => setGetting(false)}
            onDownload={() => {
              setGetting(false);
              void load();
            }}
          />
        </Suspense>
      )}
      {sources && value.includes("::") && !listed && (
        <p className="settings-row-description">
          Selected: {localModelLabel(value)}
        </p>
      )}
    </div>
  );
}
