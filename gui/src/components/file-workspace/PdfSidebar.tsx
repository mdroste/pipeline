// The PDF reader's navigation column: page thumbnails or the document's own
// outline, chosen with one segmented control. PdfReader owns the document and
// passes the thumbnails in, so this module never loads PDF.js itself.
import type { ReactNode } from "react";
import { Button, EmptyState, IconButton, SegmentedControl } from "../../ui";
import { Icon } from "../../ui/icons";

export type OutlineEntry = {
  title: string;
  dest: string | unknown[] | null;
  depth: number;
};
type View = "outline" | "pages";

export default function PdfSidebar({
  view,
  onView,
  outline,
  onOutline,
  thumbnails,
}: {
  view: View;
  onView: (view: View | "none") => void;
  outline: OutlineEntry[];
  onOutline: (dest: string | unknown[]) => void;
  thumbnails: ReactNode;
}) {
  return (
    <aside className="pdf-sidebar" aria-label="Document navigation">
      <div className="pdf-sidebar-header">
        <SegmentedControl<View>
          label="Navigation view"
          value={view}
          onChange={onView}
          options={[
            { value: "pages", label: "Thumbnails" },
            { value: "outline", label: "Outline" },
          ]}
        />
        <IconButton
          size="sm"
          label="Close document sidebar"
          onClick={() => onView("none")}
        >
          <Icon name="close" />
        </IconButton>
      </div>
      {view === "outline" ? (
        <div className="pdf-outline">
          {outline.length === 0 && (
            <EmptyState compact title="This PDF has no outline." />
          )}
          {outline.map((entry, index) => (
            <Button
              key={index}
              size="sm"
              variant="quiet"
              align="start"
              block
              className="[overflow-wrap:anywhere]"
              style={{ paddingLeft: 8 + entry.depth * 10 }}
              onClick={() => {
                if (entry.dest) onOutline(entry.dest);
              }}
            >
              {entry.title}
            </Button>
          ))}
        </div>
      ) : (
        thumbnails
      )}
    </aside>
  );
}
