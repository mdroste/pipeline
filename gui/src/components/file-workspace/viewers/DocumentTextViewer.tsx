// The reading text of a Word document. Layout stays in Word.
import { useEffect, useState } from "react";
import type {
  DocumentText,
  FileAdapter,
} from "../../../lib/fileWorkspaceClient";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import ReportIssueLink from "../../ReportIssueLink";
import Notice from "../../../ui/Notice";
import Spinner from "../../../ui/Spinner";

export default function DocumentTextViewer({
  adapter,
  path,
  version,
}: {
  adapter: FileAdapter;
  path: string;
  version: string;
}) {
  const [document, setDocument] = useState<DocumentText | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setDocument(null);
    setError("");
    if (!adapter.documentText) {
      setError("This document can't be read here. Open it externally.");
      return;
    }
    adapter.documentText(path).then(
      (value) => live && setDocument(value),
      (e) =>
        live &&
        setError(`Couldn't read this document. ${workbenchErrorMessage(e)}`),
    );
    return () => {
      live = false;
    };
  }, [adapter, path, version]);
  if (error)
    return (
      <Notice tone="error" role="alert" className="file-pane-notice">
        {error}
        <ReportIssueLink />
      </Notice>
    );
  if (!document) return <Spinner label="Reading document…" />;
  return (
    <div className="file-document">
      <p role="note" className="file-status">
        Text only. Open externally to see the page layout.
        {document.truncated ? " This view stops at 2 MB of text." : ""}
      </p>
      <article>{document.text}</article>
    </div>
  );
}
