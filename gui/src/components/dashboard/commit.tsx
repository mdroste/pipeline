import { useState } from "react";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import { plural } from "../../lib/format";
import { router } from "../../lib/router";
import type { FolderCommit, Project } from "./data";
import { date, project, Row } from "./Rows";

export function Commit({
  commit,
  projects,
}: {
  commit: FolderCommit;
  projects: Project[];
}) {
  const [open, set] = useState(false);
  return (
    <div className="dash-commit">
      <Row
        title={commit.subject || commit.sha.slice(0, 8)}
        meta={[projects.map((p) => p.name).join(", "), commit.author]
          .filter(Boolean)
          .join(" · ")}
        time={commit.date}
        expanded={open}
        lead={
          <Icon
            size="sm"
            name={open ? "chevron-down" : "chevron-right"}
            className="shrink-0 text-ink-muted"
          />
        }
        onClick={() => set(!open)}
      />
      {open && (
        <div className="dash-detail">
          <span>
            {date(commit.date)} · <code>{commit.sha.slice(0, 12)}</code>
          </span>
          {projects.map((p) => (
            <Button
              key={p.id}
              size="sm"
              variant="quiet"
              onClick={() => project(p.id, "version-control", commit.folderId)}
            >
              Changes · {p.name}
            </Button>
          ))}
          {commit.files.slice(0, 12).map((f) => (
            <button
              type="button"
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
            <span>{plural(commit.files.length - 12, "more file")}</span>
          )}
        </div>
      )}
    </div>
  );
}
