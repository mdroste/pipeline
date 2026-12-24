// The one place an export reports itself, floating under the header's Export
// button: a spinner with what is happening while it runs, then what was saved
// with Show in folder. No toast repeats it; failures stay toasts.
import { Icon } from "../ui/icons";
import IconButton from "../ui/IconButton";
import Button from "../ui/Button";
import Spinner from "../ui/Spinner";
import { reportExportClient } from "../lib/reportExportClient";
import { notify } from "./DialogService";
import { SHOW_IN_FOLDER } from "../lib/platform";
import { workbenchErrorMessage } from "../lib/workbenchError";

export interface SavedExport {
  /** What was saved, such as "Saved draft review.pdf". */
  heading: string;
  /** The file or folder that Show in folder reveals. */
  path: string;
  /** Further lines, such as how many findings were placed. */
  details?: string[];
  /** Fixed-width lines, such as a checksum. */
  code?: string;
}

const FRAME = "ui-overlay-frame px-3 py-2 text-left text-ui-label";

export function ExportProgress({ message }: { message: string }) {
  return (
    <div className={FRAME}>
      <Spinner inline label={message} />
    </div>
  );
}

export default function ExportResultCard({
  saved,
  onDismiss,
}: {
  saved: SavedExport;
  onDismiss: () => void;
}) {
  return (
    <div className={FRAME}>
      <div className="flex items-start justify-between gap-3">
        <p className="font-medium text-ink">{saved.heading}</p>
        <IconButton label="Dismiss export result" onClick={onDismiss}>
          <Icon name="close" className="h-4 w-4" />
        </IconButton>
      </div>
      <p className="mt-1 break-all text-ink-muted">{saved.path}</p>
      {saved.details?.map((line) => (
        <p key={line} className="mt-1 text-ink-muted">
          {line}
        </p>
      ))}
      {saved.code && (
        <p className="mt-1 break-all font-mono text-ui-meta text-ink-muted">
          {saved.code}
        </p>
      )}
      <Button
        size="sm"
        className="mt-2"
        onClick={() => {
          void reportExportClient
            .reveal({ path: saved.path })
            .catch((error: unknown) =>
              notify(`Couldn't show the file: ${workbenchErrorMessage(error)}`),
            );
        }}
      >
        {SHOW_IN_FOLDER}
      </Button>
    </div>
  );
}
