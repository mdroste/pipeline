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
import WorkspaceMenu from "../WorkspaceMenu";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import IconButton from "../../ui/IconButton";
import { MenuItem } from "../../ui/Menu";
import Notice from "../../ui/Notice";
import PaneHeader from "../../ui/PaneHeader";
import Spinner from "../../ui/Spinner";
import { Icon } from "../../ui/icons";
import ConnectorNotice, { datasetConnector } from "./ConnectorNotice";

/** Reads one saved source, dataset or result of a project. */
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
      aria-label="Source"
      className="flex min-h-0 min-w-0 flex-1 flex-col rounded-ui-md border border-line bg-surface"
    >
      <PaneHeader
        title={source?.title ?? "Source"}
        actions={
          <>
            <Button
              size="sm"
              onClick={() => addContextObject(workspaceId, object)}
            >
              Add to conversation
            </Button>
            {onPin && (
              <WorkspaceMenu size="sm" label="More source actions">
                <MenuItem onSelect={onPin}>Pin comparison</MenuItem>
              </WorkspaceMenu>
            )}
            <IconButton size="sm" label="Close source" onClick={onClose}>
              <Icon name="close" />
            </IconButton>
          </>
        }
      />
      {!source && !failed && <Spinner label="Opening source…" />}
      {failed && (
        <Notice
          tone="error"
          className="m-4"
          action={
            <Button size="sm" onClick={() => setAttempt((count) => count + 1)}>
              Retry
            </Button>
          }
        >
          Couldn’t open this source.
        </Notice>
      )}
      <div className="min-h-0 flex-1 overflow-auto p-4" hidden={!source}>
        <p className="mb-4 text-ui-meta text-ink-muted" title={object.revision}>
          Version {object.revision.slice(0, 10)}
        </p>
        {object.kind === "dataset" && record && (
          <DatasetNotice record={record} />
        )}
        {record && typeof record === "object" ? (
          <Facts>
            {Object.entries(record).map(([key, value]) => (
              <Fact key={key} label={recordLabel(key)}>
                {typeof value === "string" ? (
                  <ReportViewer markdown={value} />
                ) : (
                  <pre className="whitespace-pre-wrap text-ui-meta">
                    {JSON.stringify(value, null, 2)}
                  </pre>
                )}
              </Fact>
            ))}
          </Facts>
        ) : (
          <ReportViewer markdown={source?.text ?? ""} />
        )}
        {source?.truncated && (
          <Notice tone="warning" className="mt-4 text-ui-meta">
            Only part of this record is shown.
          </Notice>
        )}
      </div>
    </section>
  );
}
/** A stored field's name in words: "contentHash" is "Content hash". */
function recordLabel(key: string) {
  const words = key.replace(/([A-Z])/g, " $1").toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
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
