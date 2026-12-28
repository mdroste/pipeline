// What accepting an edit copied to the project's folder, and undoing it.
import {
  type Application,
  type ProjectRecord,
} from "../../../lib/projectClient";
import ApplicationAction from "./ApplicationAction";
import { muted, type SurfaceApi } from "../shared";
import { fileState } from "./labels";

export default function AcceptanceHistory({
  applications,
  act,
  recovery = false,
}: {
  recovery?: boolean;
  applications: ProjectRecord<Application>[];
  act: SurfaceApi["act"];
}) {
  const label = ({ state, direction }: Application) =>
    ({
      applied:
        direction === "accept_changes"
          ? "Accepted selected changes"
          : "Accepted",
      undone: "Undone",
      rolled_back: "Original files restored",
      applying: "Interrupted while copying files",
      recovery_required: "Needs recovery",
      imported: "From the sender's computer; nothing changed here",
    })[state] ?? state.replaceAll("_", " ");
  if (!applications.length) return null;
  return (
    <section className="space-y-2">
      <h3 className="text-sm font-semibold">
        {recovery ? "Recover interrupted changes" : "Accepted edits"}
      </h3>
      {applications.map((a) => (
        <div key={a.id} className="rounded-md border border-line p-3 text-xs">
          <p>
            {label(a.body)} · {a.body.files.length} file
            {a.body.files.length === 1 ? "" : "s"}
          </p>
          {a.body.error && <p className="my-2 text-danger">{a.body.error}</p>}
          <ul className={`my-2 list-inside list-disc ${muted}`}>
            {a.body.files.map((f) => (
              <li key={f.path}>
                {f.path}: {fileState(f.state)}
              </li>
            ))}
          </ul>
          <ApplicationAction record={a} act={act} />
        </div>
      ))}
    </section>
  );
}
