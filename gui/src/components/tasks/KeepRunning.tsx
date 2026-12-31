/** What an automation needs of this computer while it runs. Every type shows
 * it before Start automation, on the setup check and in a draft's pane. The
 * setting is the one in the page's menu. */
import Button from "../../ui/Button";

export const KEEP_RUNNING = "Keep running when the window closes";

export default function KeepRunning({
  background,
  onTurnOn,
}: {
  /** null until the setting has been read, or when it can't be. */
  background: boolean | null;
  onTurnOn?: () => void;
}) {
  return (
    <div className="task-readiness">
      <p>Pipeline must stay running and this computer awake.</p>
      <div className="task-readiness-setting">
        <span>
          {KEEP_RUNNING}:{" "}
          {background === null ? "Couldn’t check" : background ? "On" : "Off"}
        </span>
        {background !== true && onTurnOn && (
          <Button size="sm" onClick={onTurnOn}>
            Turn on
          </Button>
        )}
      </div>
    </div>
  );
}
