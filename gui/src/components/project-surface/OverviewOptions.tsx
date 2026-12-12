import { useState, type ComponentProps, type ReactNode } from "react";
import ProjectSettings, {
  type ProjectSettingsSection,
} from "./ProjectSettings";

const sections: Array<[ProjectSettingsSection | "tools", string]> = [
  ["assistants", "Assistants"],
  ["documents", "Documents"],
  ["folder", "Folder"],
  ["exclusions", "Exclusions"],
  ["repository", "Git"],
  ["records", "Milestones & checks"],
  ["tools", "More tools"],
];

export default function OverviewOptions({
  layout,
  ...props
}: ComponentProps<typeof ProjectSettings> & { layout?: ReactNode }) {
  const [section, setSection] = useState<
    ProjectSettingsSection | "tools" | "overview"
  >(layout ? "overview" : "assistants");
  // A layout switch needs none of the assistant, folder or Git readers.
  const [settingsSection, setSettingsSection] =
    useState<ProjectSettingsSection | null>(layout ? null : "assistants");
  return (
    <div className="overview-options">
      <div className="overview-sections" aria-label="Project options sections">
        {layout && (
          <button
            type="button"
            aria-pressed={section === "overview"}
            onClick={() => setSection("overview")}
          >
            Overview
          </button>
        )}
        {sections.map(([id, label]) => (
          <button
            type="button"
            key={id}
            aria-pressed={section === id}
            onClick={() => {
              if (id !== "tools") setSettingsSection(id);
              setSection(id);
            }}
          >
            {label}
          </button>
        ))}
      </div>
      {section === "overview" && layout}
      <div hidden={section === "tools" || section === "overview"}>
        {settingsSection && (
          <ProjectSettings
            {...props}
            active={
              props.active !== false &&
              section !== "overview" &&
              section !== "tools"
            }
            section={settingsSection}
          />
        )}
      </div>
      <div hidden={section !== "tools"} className="overview-tool-grid">
        <button
          type="button"
          className="ui-button"
          onClick={() => props.setTab("execution")}
        >
          Command settings →
        </button>
        <button
          type="button"
          className="ui-button"
          onClick={() => props.setTab("exchange")}
        >
          Share project →
        </button>
        <button
          type="button"
          className="ui-button"
          onClick={() => props.setTab("version-control")}
        >
          Version control →
        </button>
        <button
          type="button"
          className="ui-button"
          onClick={() => props.setTab("review")}
        >
          Send for review →
        </button>
      </div>
      <div className="overview-options-footer">
        <span>Project settings</span>
        <button
          type="button"
          className="project-home-link"
          onClick={() => props.setTab("project-settings")}
        >
          Full project settings →
        </button>
      </div>
    </div>
  );
}
