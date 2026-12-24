import { useEffect, useRef, useState } from "react";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import {
  localModelsClient,
  tokens,
  type EngineInfo,
  type HubListing,
  type HubPage,
  type HubVersion,
} from "../../lib/localModels";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import { formatBytes } from "../../lib/format";

const QUALITY: Record<HubVersion["quality"], string> = {
  low: "Smaller, less accurate",
  good: "Usual choice",
  high: "Closer to the original",
  full: "Original precision",
};

/** What a model needs in memory: its file, its window, and the server. */
const needs = (bytes: number) => bytes * 1.1 + 2e9;

function facts(listing: HubListing): string {
  return [
    listing.parameters && `${+(listing.parameters / 1e9).toFixed(1)}B`,
    listing.tools ? "Tools" : "No tools",
    listing.longest && `Up to ${tokens(listing.longest)} tokens`,
    listing.license,
    listing.gated && "Terms to accept",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Finds a model on Hugging Face and downloads one version of it. */
export default function GetModelDialog({
  engine,
  token,
  onClose,
  onDownload,
}: {
  engine: EngineInfo;
  token: boolean;
  onClose: () => void;
  /** A download was added to the queue. */
  onDownload: () => void;
}) {
  const [words, setWords] = useState("");
  const [everything, setEverything] = useState(false);
  const [results, setResults] = useState<HubListing[] | null>(null);
  const [page, setPage] = useState<HubPage | null>(null);
  const [busy, setBusy] = useState<string | null>("Loading popular models…");
  const [error, setError] = useState<string | null>(null);
  const [hasToken, setHasToken] = useState(token);
  const [draftToken, setDraftToken] = useState("");
  const latest = useRef(0);

  /** Runs one request; a later one replaces it. */
  const run = async (label: string, work: () => Promise<void>) => {
    const request = ++latest.current;
    setBusy(label);
    setError(null);
    try {
      await work();
    } catch (cause) {
      if (latest.current === request) setError(workbenchErrorMessage(cause));
    } finally {
      if (latest.current === request) setBusy(null);
    }
  };
  const search = (text: string, all: boolean) =>
    run("Searching…", async () => {
      const request = latest.current;
      const found = await localModelsClient.search(text, all);
      if (latest.current !== request) return;
      setPage(null);
      setResults(found);
    });
  const show = (model: string) =>
    run("Loading versions…", async () => {
      const request = latest.current;
      const found = await localModelsClient.page(model);
      if (latest.current === request) setPage(found);
    });
  useEffect(() => {
    void search("", false);
    return () => {
      latest.current += 1;
    };
    // The first list needs no words; later ones follow a submit.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const submit = () => {
    const text = words.trim();
    // A link or publisher/model leads straight to its versions.
    if (/^\S+\/\S+$/.test(text)) void show(text);
    else void search(text, everything);
  };
  const download = (version: HubVersion) =>
    run("Starting the download…", async () => {
      await localModelsClient.download(page!.listing.id, version.label);
      onDownload();
    });
  const listing = (model: HubListing) => (
    <li key={model.id}>
      <button type="button" onClick={() => void show(model.id)}>
        <span>{model.id}</span>
        <span className="settings-row-description">{facts(model)}</span>
      </button>
    </li>
  );

  return (
    <Dialog
      open
      size="lg"
      title={page ? page.listing.id : "Get a model"}
      onClose={onClose}
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
      toolbar={
        <div className="local-hub-search">
          <TextField
            label="Search Hugging Face, or paste a link"
            hideLabel
            placeholder="Search Hugging Face, or paste a link"
            type="search"
            data-autofocus
            value={words}
            onChange={(event) => setWords(event.target.value)}
          />
          <Button type="submit">Search</Button>
        </div>
      }
      bodyClassName="space-y-3"
    >
      {error && (
        <Notice tone="error" role="alert">
          <p>{error}</p>
        </Notice>
      )}
      {busy && <Spinner inline label={busy} />}
      {page ? (
        <>
          <div className="local-hub-heading">
            <p className="settings-row-description">{facts(page.listing)}</p>
            <Button
              variant="link"
              onClick={() => {
                setPage(null);
                setError(null);
              }}
            >
              Back to results
            </Button>
            <Button
              variant="link"
              onClick={() =>
                void openUrl(`https://huggingface.co/${page.listing.id}`).catch(
                  (cause) => setError(workbenchErrorMessage(cause)),
                )
              }
            >
              Open on Hugging Face <span aria-hidden="true">↗</span>
            </Button>
          </div>
          {page.listing.gated && !hasToken && (
            <div className="local-hub-token">
              <TextField
                label="Read token"
                type="password"
                autoComplete="off"
                value={draftToken}
                help="Accept this model’s terms on its Hugging Face page, then paste a read token from your account. It is stored encrypted."
                onChange={(event) => setDraftToken(event.target.value)}
              />
              <Button
                disabled={!draftToken.trim()}
                onClick={() =>
                  void run("Saving…", async () => {
                    await localModelsClient.saveToken(draftToken.trim());
                    setHasToken(true);
                    setDraftToken("");
                  })
                }
              >
                Save token
              </Button>
            </div>
          )}
          {page.versions.length > 0 ? (
            <table
              className="local-hub-versions"
              aria-label={`Versions of ${page.listing.id}`}
            >
              <tbody>
                {page.versions.map((version, index) => {
                  const tooLarge = needs(version.bytes) > engine.most;
                  const suggested = index === page.suggested;
                  return (
                    <tr key={version.label}>
                      <td>
                        {version.label}
                        {suggested && " (suggested)"}
                      </td>
                      <td>{QUALITY[version.quality]}</td>
                      <td>{formatBytes(version.bytes)}</td>
                      <td>
                        {tooLarge
                          ? "Too large for this computer"
                          : needs(version.bytes) > engine.room
                            ? "Close some apps to run it"
                            : ""}
                      </td>
                      <td>
                        <Button
                          size="sm"
                          variant={suggested ? "primary" : "default"}
                          aria-label={`Download ${version.label}`}
                          disabled={
                            busy !== null || (page.listing.gated && !hasToken)
                          }
                          onClick={() => void download(version)}
                        >
                          Download
                        </Button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          ) : (
            <>
              <p>
                {page.copies.length
                  ? "Pipeline can’t run this model’s own files. These copies of it can be downloaded:"
                  : "Pipeline can’t run this model’s files, and Hugging Face lists no copy it can run. Run it on a server such as vLLM and enter the address in Settings."}
              </p>
              <ul className="local-hub-results">{page.copies.map(listing)}</ul>
            </>
          )}
        </>
      ) : (
        <>
          {results && !results.length && !busy && <p>No models found.</p>}
          <ul className="local-hub-results" aria-label="Models">
            {results?.map(listing)}
          </ul>
          {results && (
            <Checkbox
              label="Show all results"
              description="Includes retrained and altered copies, and files that can’t chat."
              checked={everything}
              onChange={(checked) => {
                setEverything(checked);
                void search(words.trim(), checked);
              }}
            />
          )}
        </>
      )}
    </Dialog>
  );
}
