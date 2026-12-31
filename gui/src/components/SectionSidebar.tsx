// The left column of Help and Settings: a title, a search field, the sections
// to choose from, and a width the researcher can drag.
import { Fragment, type ReactNode, type Ref } from "react";
import usePersistentPanelWidth from "../hooks/usePersistentPanelWidth";
import { Icon } from "../ui/icons";
import TextField from "../ui/TextField";
import ResizeHandle from "./ResizeHandle";
import "./SectionSidebar.css";

const DEFAULT_WIDTH = 224;
const MIN_WIDTH = 192;
const MAX_WIDTH = 320;

export interface SidebarSection<Id extends string> {
  id: Id;
  title: string;
}

/** Below 640px it moves above the page and its sections wrap in rows. The page
 *  around it is a flex row that turns into a column at the same width. */
export default function SectionSidebar<Id extends string>({
  title,
  searchLabel,
  searchId,
  searchRef,
  searchShortcut,
  query,
  onQueryChange,
  navLabel,
  groups,
  current,
  onSelect,
  widthKey,
  resizeLabel,
  footer,
}: {
  title: string;
  /** Names the search field, and is its placeholder. */
  searchLabel: string;
  searchId?: string;
  searchRef?: Ref<HTMLInputElement>;
  /** A key that moves to the search field; the page listens for it. */
  searchShortcut?: string;
  query: string;
  onQueryChange: (query: string) => void;
  navLabel: string;
  /** The sections in order, with a gap between groups. */
  groups: SidebarSection<Id>[][];
  current?: Id;
  onSelect: (id: Id) => void;
  /** Where the width is remembered. */
  widthKey: string;
  resizeLabel: string;
  /** Under the sections, such as the version or how saving went. */
  footer?: ReactNode;
}) {
  const [width, setWidth] = usePersistentPanelWidth(
    widthKey,
    DEFAULT_WIDTH,
    MIN_WIDTH,
    MAX_WIDTH,
  );
  return (
    <div className="section-sidebar" style={{ width }}>
      <h2 className="section-sidebar-title">{title}</h2>
      <div className="section-sidebar-search">
        <Icon name="search" />
        <TextField
          hideLabel
          label={searchLabel}
          id={searchId}
          ref={searchRef}
          type="search"
          aria-keyshortcuts={searchShortcut}
          placeholder={`${searchLabel}…`}
          inputClassName="pl-8 text-ui-label"
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape") onQueryChange("");
          }}
        />
      </div>
      <nav aria-label={navLabel}>
        {groups.map((group, index) => (
          <Fragment key={group[0]?.id ?? index}>
            {index > 0 && <div className="section-sidebar-gap" />}
            {group.map((section) => (
              <button
                key={section.id}
                type="button"
                className="section-sidebar-item"
                aria-current={current === section.id ? "page" : undefined}
                onClick={() => onSelect(section.id)}
              >
                {section.title}
              </button>
            ))}
          </Fragment>
        ))}
      </nav>
      {footer}
      <ResizeHandle
        currentWidth={width}
        defaultWidth={DEFAULT_WIDTH}
        label={resizeLabel}
        min={MIN_WIDTH}
        max={MAX_WIDTH}
        onResize={setWidth}
      />
    </div>
  );
}
