/** The saved views as one row of tabs above the cards. The row wraps for
 * many or long view names, so the control never changes type. The tabs stay
 * while arranging, so each view can be arranged before saving. */
import type { ReactNode } from "react";
import useTabList from "../../hooks/useTabList";

export default function ViewTabs({
  views,
  active,
  choose,
  tools,
  children,
}: {
  views: { id: string; name: string }[];
  active: string;
  choose: (id: string) => void;
  /** Controls at the end of the tab row, such as the project scope. */
  tools?: ReactNode;
  children: ReactNode;
}) {
  const ids = views.map((v) => v.id);
  const tabs = useTabList(ids, active, choose);
  return (
    <>
      <div className="ui-page-toolbar dash-toolbar">
        <div className="ui-page-tabs" role="tablist" aria-label="Saved views">
          {views.map((v) => (
            <button {...tabs.tabProps(v.id)} key={v.id}>
              {v.name.trim() || "Untitled view"}
            </button>
          ))}
        </div>
        {tools && <div className="dash-tools">{tools}</div>}
      </div>
      <div {...tabs.panelProps(active)} className="dash-body">
        {children}
      </div>
    </>
  );
}
