// What accepting an edit copied to the project's folder, and undoing it.
import {
  type Application,
  type ProjectRecord,
} from "../../../lib/projectClient";
import { plural } from "../../../lib/format";
import ApplicationAction from "./ApplicationAction";
import { type SurfaceApi } from "../shared";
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
      imported: "From the sender’s computer",
    })[state] ?? state.replaceAll("_", " ");
  if (!applications.length) return null;
  return (
    <section className="space-y-2">
      <h3 className="text-ui-body font-semibold">
        {recovery ? "Recover interrupted changes" : "Accepted edits"}
      </h3>
      <ul className="edit-history">
        {applications.map((a) => (
          <li key={a.id}>
            <div className="edit-history-text">
              <p>
                {label(a.body)} · {plural(a.body.files.length, "file")}
              </p>
              {a.body.error && <p className="text-danger">{a.body.error}</p>}
              <ul className="text-ink-muted">
                {a.body.files.map((f) => (
                  <li key={f.path}>
                    {f.path}: {fileState(f.state)}
                  </li>
                ))}
              </ul>
            </div>
            <ApplicationAction record={a} act={act} />
          </li>
        ))}
      </ul>
    </section>
  );
}
