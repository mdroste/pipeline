import type { ReactNode } from "react";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import SectionSidebar from "../SectionSidebar";
import { type Section, SECTION_INFO, SECTION_ORDER } from "./navigation";

const SECTIONS = [
  SECTION_ORDER.map((id) => ({ id, title: SECTION_INFO[id].title })),
];

export function SettingsNavigation({
  section,
  query,
  onQueryChange,
  selectSection,
  showBack,
  handleClose,
  status,
}: {
  section: Section;
  query: string;
  onQueryChange: (query: string) => void;
  selectSection: (section: Section) => void;
  showBack: boolean | string;
  handleClose: () => void;
  status: ReactNode;
}) {
  return (
    <SectionSidebar
      title="Settings"
      searchLabel="Search settings"
      searchId="settings-search"
      query={query}
      onQueryChange={onQueryChange}
      navLabel="Settings categories"
      groups={SECTIONS}
      current={section}
      onSelect={selectSection}
      widthKey="pipeline.ui.settingsNavWidth"
      resizeLabel="Resize settings navigation"
      footer={
        <>
          <div className="settings-save-status" aria-live="polite">
            {status}
          </div>
          {showBack && (
            <Button variant="quiet" align="start" block onClick={handleClose}>
              <Icon size="md" name="arrow-left" />
              {typeof showBack === "string" ? showBack : "Back"}
            </Button>
          )}
        </>
      }
    />
  );
}
