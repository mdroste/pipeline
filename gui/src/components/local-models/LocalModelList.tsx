import { useCallback, useEffect, useRef, useState } from "react";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import {
  localModelLabel,
  localModelsClient,
  modelAbilities,
  modelReads,
  modelSize,
  sameLocalModel,
  type LocalSource,
} from "../../lib/localModels";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import "./local-models.css";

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
      return "To use one, import it into LM Studio";
  }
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
  const [sources, setSources] = useState<LocalSource[] | null>(null);
  const [starting, setStarting] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const latest = useRef(0);
  const report = useRef(onSources);
  report.current = onSources;

  const load = useCallback(async () => {
    const request = ++latest.current;
    try {
      const found = await localModelsClient.list(serverUrl);
      if (latest.current !== request) return;
      setSources(found);
      report.current?.(found);
      setError(null);
    } catch (cause) {
      if (latest.current !== request) return;
      setSources((old) => old ?? []);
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
      {!sources && (
        <p role="status" className="settings-row-description">
          Looking for models…
        </p>
      )}
      {sources?.length === 0 && (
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
                  <th colSpan={4} scope="rowgroup">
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
                            disabled={source.state !== "running" || !model.id}
                            onChange={() => onChange(model.id)}
                          />
                          <span>{model.name}</span>
                        </label>
                      ) : (
                        // No app here can run it.
                        <span className="text-ink-muted">{model.name}</span>
                      )}
                    </td>
                    <td>{modelAbilities(model)}</td>
                    <td>{modelReads(model)}</td>
                    <td>{modelSize(model)}</td>
                  </tr>
                ))}
              </tbody>
            );
          })}
        </table>
      )}
      {sources && value.includes("::") && !listed && (
        <p className="settings-row-description">
          Selected: {localModelLabel(value)}
        </p>
      )}
    </div>
  );
}
