// A restored edit in a different project folder must be checked there
// before Undo or recovery can be offered. Verification changes no files.
import type { Application, ProjectRecord } from "../../../lib/projectClient";
import { Button } from "../../../ui";
import type { SurfaceApi } from "../shared";

export default function ApplicationAction({
  record,
  act,
  ownSave,
}: {
  record: ProjectRecord<Application>;
  act: SurfaceApi["act"];
  ownSave?: boolean;
}) {
  const { id, revision, body } = record;
  const undo = body.state === "applied";
  if (!undo && !["applying", "recovery_required"].includes(body.state))
    return null;
  if (body.revalidateIn) {
    const { path, identity } = body.revalidateIn;
    if (!path || !identity)
      return <p>Connect this project to a folder before restoring files.</p>;
    return (
      <details className="min-w-0">
        <summary className="cursor-pointer font-semibold">
          Verify the new folder
        </summary>
        <p className="my-2 break-all">
          This edit was saved in a different folder. Confirm that {path} is the
          right project before enabling {undo ? "Undo" : "recovery"}.
        </p>
        <ul className="mb-2 list-inside list-disc break-all">
          {body.files.map((file) => (
            <li key={file.path}>
              {file.path} ·{" "}
              {!file.before
                ? "Would be removed"
                : !file.after
                  ? "Would be restored"
                  : "Would return to the earlier version"}
            </li>
          ))}
        </ul>
        <p className="mb-2">
          Verification checks the files without changing them.
        </p>
        <Button
          size="sm"
          onClick={() =>
            void act({
              action: "revalidateApplication",
              applicationId: id,
              expectedRevision: revision,
              expectedRoot: path,
              expectedIdentity: identity,
            })
          }
        >
          Confirm and verify folder
        </Button>
      </details>
    );
  }
  return (
    <Button
      size="sm"
      aria-label={
        ownSave && undo ? `Undo the save of ${body.files[0]?.path}` : undefined
      }
      onClick={() =>
        void act({ action: undo ? "undo" : "recover", applicationId: id })
      }
    >
      {undo ? "Undo" : "Restore original files"}
    </Button>
  );
}
