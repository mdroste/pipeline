import { useEffect, useState } from "react";
import {
  deskClient,
  type DatasetVersion,
  type OpenResearchObject,
  type ResearchObject,
} from "../../lib/deskClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import ReportViewer from "../ReportViewer";
import { addContextObject } from "../WorkspaceContextTray";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import ConnectorNotice, { datasetConnector } from "./ConnectorNotice";
import { muted } from "./shared";
export default function ObjectPane({
  workspaceId,
  object,
  onClose,
  onPin,
  onError,
}: {
  workspaceId: string;
  object: OpenResearchObject;
  onClose: () => void;
  onPin?: () => void;
  onError: (s: string) => void;
}) {
  const [source, setSource] = useState<ResearchObject | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let alive = true;
    setSource(null);
    setFailed(false);
    void deskClient
      .read(workspaceId, object)
      .then((s) => {
        if (alive) setSource(s);
      })
      .catch((e) => {
        if (!alive) return;
        setFailed(true);
        onError(workbenchErrorMessage(e));
      });
    return () => {
      alive = false;
    };
  }, [workspaceId, object, onError, attempt]);
  let record: Record<string, unknown> | null = null;
  try {
    record = source
      ? (JSON.parse(source.text) as Record<string, unknown>)
      : null;
  } catch {
    /* Plain text is a supported object body. */
  }
  return (
    <section
      aria-label="Research item"
      className="flex min-h-0 min-w-0 flex-1 flex-col rounded border bg-surface"
    >
      <header className="flex flex-wrap items-center gap-2 border-b p-3">
        <h2 className="min-w-0 flex-1 truncate font-semibold">
          {source?.title ??
            (failed ? "Couldn't open this item" : "Research item")}
        </h2>
        {failed && (
          <Button size="sm" onClick={() => setAttempt((count) => count + 1)}>
            Retry
          </Button>
        )}
        <Button size="sm" onClick={() => addContextObject(workspaceId, object)}>
          Add to conversation
        </Button>
        {onPin && (
          <Button size="sm" onClick={onPin}>
            Pin comparison
          </Button>
        )}
        <Button size="sm" onClick={onClose}>
          Close
        </Button>
      </header>
      {!source && !failed && <Spinner label="Opening source…" />}
      {failed && (
        <Notice tone="error" className="m-4">
          Couldn't open this item. Retry, or close it and choose it again.
        </Notice>
      )}
      <div className="min-h-0 flex-1 overflow-auto p-4" hidden={!source}>
        <p className={muted}>
          {object.kind} · {source?.provenance} · {source?.access} ·{" "}
          {source?.completeness}
        </p>
        <p className={`${muted} mb-4 break-all`}>Version {object.revision}</p>
        {object.kind === "dataset" && record && (
          <DatasetNotice record={record} />
        )}
        {record && typeof record === "object" ? (
          <dl className="space-y-4">
            {Object.entries(record).map(([key, value]) => (
              <div key={key}>
                <dt className="text-xs font-semibold">
                  {key.replace(/([A-Z])/g, " $1")}
                </dt>
                <dd className="mt-1 whitespace-pre-wrap break-words text-sm">
                  {typeof value === "string" ? (
                    <ReportViewer markdown={value} />
                  ) : (
                    <pre className="whitespace-pre-wrap text-xs">
                      {JSON.stringify(value, null, 2)}
                    </pre>
                  )}
                </dd>
              </div>
            ))}
          </dl>
        ) : (
          <ReportViewer markdown={source?.text ?? ""} />
        )}{" "}
        {source?.truncated && (
          <Notice tone="warning" className="mt-4 text-ui-meta">
            Only part of this record is shown.
          </Notice>
        )}
      </div>
    </section>
  );
}
/** Statistical sources require their notice wherever their data are shown. */
function DatasetNotice({ record }: { record: Record<string, unknown> }) {
  const version = record as unknown as DatasetVersion;
  const connector = datasetConnector(version);
  if (!connector) return null;
  return (
    <div className="mb-4">
      <ConnectorNotice
        connector={connector}
        recorded={version.connector?.notice}
      />
    </div>
  );
}
