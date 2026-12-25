import {
  type Application,
  type ProjectRecord,
} from "../../../lib/projectClient";
import { dateTimeLabel } from "../../../lib/time";
import { Button } from "../../../ui";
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
    <details>
      <summary className="cursor-pointer text-sm font-semibold">
        Your saves
      </summary>
      <ul className="mt-2 divide-y divide-line text-xs">
        {saves.map((save) => (
          <li
            key={save.id}
            className="flex items-center justify-between gap-3 py-2"
          >
            <span className="min-w-0">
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
            {save.body.state === "applied" && (
              <Button
                size="sm"
                aria-label={`Undo the save of ${save.body.files[0]?.path}`}
                onClick={() =>
                  void act({ action: "undo", applicationId: save.id })
                }
              >
                Undo
              </Button>
            )}
          </li>
        ))}
      </ul>
    </details>
  );
}
