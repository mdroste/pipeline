import { type LocalDownload } from "../../lib/localModels";
import Button from "../../ui/Button";
import { formatBytes } from "../../lib/format";

/** Models on their way, and ones that stopped. Finished ones are in the list. */
export default function Downloads({
  downloads,
  onPause,
  onResume,
  onRemove,
}: {
  downloads: LocalDownload[];
  onPause: (item: LocalDownload) => void;
  onResume: (item: LocalDownload) => void;
  onRemove: (item: LocalDownload) => void;
}) {
  const open = downloads.filter((item) => item.state !== "done");
  if (!open.length) return null;
  return (
    <ul className="local-downloads" aria-label="Downloads">
      {open.map((item) => {
        const name = `${item.model} ${item.label}`;
        const share = item.bytes
          ? Math.min(100, Math.floor((100 * item.received) / item.bytes))
          : 0;
        const active = item.state === "downloading" || item.state === "waiting";
        return (
          <li key={item.job}>
            <div className="local-downloads-copy">
              <span>{name}</span>
              <span className="settings-row-description">
                {item.cancelling
                  ? "Cancelling…"
                  : item.state === "failed"
                    ? item.problem
                    : item.state === "waiting"
                      ? "Waiting"
                      : `${formatBytes(item.received)} of ${formatBytes(item.bytes)}${item.state === "paused" ? " · Paused" : ""}`}
              </span>
              <div
                role="progressbar"
                aria-label={name}
                aria-valuenow={share}
                aria-valuemin={0}
                aria-valuemax={100}
              >
                <div style={{ width: `${share}%` }} />
              </div>
            </div>
            <Button
              disabled={item.cancelling}
              size="sm"
              onClick={() => (active ? onPause(item) : onResume(item))}
            >
              {active
                ? "Pause"
                : item.state === "failed"
                  ? "Try again"
                  : "Resume"}
            </Button>
            <Button
              disabled={item.cancelling}
              size="sm"
              variant="quiet"
              onClick={() => onRemove(item)}
            >
              Cancel
            </Button>
          </li>
        );
      })}
    </ul>
  );
}
