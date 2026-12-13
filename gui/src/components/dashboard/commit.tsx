import { useState } from "react";
import { router } from "../../lib/router";
import type { HistoryCommit } from "../../lib/project-map/types";
import type { Project } from "./data";
import { date, project, quiet, Row } from "./Rows";

export function Commit({
  commit,
  projects,
}: {
  commit: HistoryCommit;
  projects: Project[];
}) {
  const [open, set] = useState(false);
  return (
    <div className="dash-commit">
      <Row
        title={commit.subject || commit.sha.slice(0, 8)}
        icon="history"
        meta={[
          projects.map((p) => p.name).join(", "),
          commit.author,
          date(commit.date),
        ].join(" · ")}
        onClick={() => set(!open)}
      />
      {open && (
        <div className="dash-detail">
          <code>{commit.sha.slice(0, 12)}</code>
          {projects.map((p) => (
            <button
              key={p.id}
              className={quiet}
              onClick={() => project(p.id, "version-control")}
            >
              Changes · {p.name}
            </button>
          ))}
          {commit.files.slice(0, 12).map((f) => (
            <button
              className="dash-path"
              key={f.path}
              onClick={() =>
                void router.navigate({
                  page: "workspace",
                  surface: "project",
                  projectId: projects[0].id,
                  destination: "files",
                  file: f.path,
                })
              }
            >
              {f.path} {f.added !== null && " +" + f.added + " −" + f.removed}
            </button>
          ))}
          {commit.files.length > 12 && (
            <span>{commit.files.length - 12} more files</span>
          )}
        </div>
      )}
    </div>
  );
}
