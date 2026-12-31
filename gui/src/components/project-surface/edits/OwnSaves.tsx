import {
  type Application,
  type ProjectRecord,
} from "../../../lib/projectClient";
import { dateTimeLabel } from "../../../lib/time";
import Fold from "../../../ui/Fold";
import ApplicationAction from "./ApplicationAction";
import { type SurfaceApi } from "../shared";

/** Files saved in Files or Editor, or before Pipeline recorded who saved them. */
export default function OwnSaves({
  saves,
  act,
}: {
  saves: ProjectRecord<Application>[];
  act: SurfaceApi["act"];
}) {
  if (!saves.length) return null;
  return (
    <Fold title="Your saves">
      <ul className="edit-history">
        {saves.map((save) => (
          <li key={save.id}>
            <span className="edit-history-text">
              <span className="block truncate">
                {save.body.files.map((file) => file.path).join(", ")}
              </span>
              <span className="text-ink-muted">
                {save.body.state === "applied"
                  ? save.body.origin === "unknown"
                    ? "Saved by you or an assistant"
                    : "Saved"
                  : save.body.state === "undone"
                    ? "Undone"
                    : "Original file restored"}{" "}
                · {dateTimeLabel(save.updatedAt)}
              </span>
            </span>
            <ApplicationAction record={save} act={act} ownSave />
          </li>
        ))}
      </ul>
    </Fold>
  );
}
