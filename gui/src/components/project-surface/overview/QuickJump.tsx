// Search the current snapshot only, and only after the first keystroke.
// The global Search shortcut and its full-content index remain independent.
import { useState, useMemo, useRef } from "react";
import { Icon, type IconName } from "../../../ui/icons";
import { exhibitName } from "../../../lib/project-map/derive";
import { documentTypeLabel } from "../../../lib/documentTypes";
import type { OverviewAction } from "../../../lib/project-overview/types";
import { PaperHeader, PaperTools, tileIcons } from "./Sections";
import type { LayoutProps } from "./useOverviewData";

interface Jump {
  name: string;
  detail?: string;
  icon: IconName;
  run: () => void;
}
const LIMIT = 9;
function results(
  props: LayoutProps,
  query: string,
  recent: Jump[],
  due: Jump[],
) {
  const { model, project, act, open } = props;
  const found: Jump[] = [];
  function add(item: Jump) {
    if (
      found.length < LIMIT &&
      (item.name + " " + (item.detail ?? ""))
        .toLocaleLowerCase()
        .includes(query)
    )
      found.push(item);
  }
  function target(
    name: string,
    icon: IconName,
    action: OverviewAction,
    detail?: string,
  ) {
    add({ name, icon, detail, run: () => act(action) });
  }
  const map = model.reading.map;
  [...due, ...recent].forEach(add);
  model.resources.forEach((item) =>
    add({
      name: item.title,
      icon: item.icon,
      detail: item.detail,
      run: () => open(item.panel),
    }),
  );
  add({ name: "Add to project", icon: "plus", run: () => open("add") });
  add({ name: "Project context", icon: "notes", run: () => open("brief") });
  add({
    name: "New conversation",
    icon: "assistant",
    run: project.onStartConversation,
  });
  if (!model.thin)
    add({
      name: "Builds & reviews",
      icon: "history",
      run: () => open("draft"),
    });
  if (model.activity.length)
    add({
      name: "Since your last visit",
      icon: "activity",
      run: () => open("since"),
    });
  for (const [tab, label, icon] of [
    ["documents", "Documents", "book"],
    ["tasks", "Action items", "tasks"],
    ["checks", "Checks", "check"],
    ["files", "Files", "folder"],
    ["journal", "Journal", "history"],
    ["project-settings", "Project settings", "settings"],
  ] as const) {
    if (!project.workspace?.root && (tab === "checks" || tab === "files"))
      continue;
    if (
      tab === "checks" &&
      model.resources.some((item) => item.panel === "checks")
    )
      continue;
    target(label, icon, { kind: "tab", tab, label });
  }
  for (const doc of model.documents) {
    if (found.length === LIMIT) break;
    target(
      doc.paper.title,
      "book",
      { kind: "document", label: "Read", revisionId: doc.revision!.id },
      documentTypeLabel(doc.paper),
    );
  }
  if (map?.paper) {
    const path = map.paper.root;
    target(path, "manuscript", {
      kind: "file",
      label: "Open source",
      location: { path },
    });
  }
  for (const section of map?.sections ?? []) {
    if (found.length === LIMIT) break;
    target(
      section.title,
      "manuscript",
      {
        kind: "file",
        label: "Open section",
        location: {
          path: section.path,
          line: map?.paper?.format === "word" ? undefined : section.line,
        },
      },
      section.path,
    );
  }
  for (const exhibit of map?.exhibits ?? []) {
    if (found.length === LIMIT) break;
    target(
      exhibitName(exhibit),
      "table",
      { kind: "tab", label: "Inspect", tab: "exhibits", targetId: exhibit.id },
      exhibit.caption ?? exhibit.path,
    );
  }
  for (const session of model.own) {
    if (found.length === LIMIT) break;
    if (!model.tiles.some((t) => t.sessionId === session.id))
      add({
        name: session.title,
        detail: "Conversation",
        icon: "assistant",
        run: () => project.onResume(session.id),
      });
  }
  for (const file of project.data.inventory?.body.files ?? []) {
    if (found.length === LIMIT) break;
    if (file.path === map?.paper?.root) continue;
    target(file.path, "file", {
      kind: "file",
      label: "Open file",
      location: { path: file.path },
    });
  }
  return found;
}

export default function QuickJump(props: LayoutProps) {
  const [text, setText] = useState("");
  const [cursor, setCursor] = useState(0);
  const { model, open } = props;
  const query = text.trim().toLocaleLowerCase();
  const list = useRef<HTMLDivElement>(null);
  // Keyboard selection never repeats a search through the inventory.
  const visible = useMemo(() => {
    const { model, act, resume, project } = props;
    const due: Jump[] = (query ? model.due : model.due.slice(0, 3)).map(
      (row) => ({
        name: row.text,
        detail: row.detail,
        icon: row.category === "blocker" ? "warning" : "tasks",
        run: () => act(row.action),
      }),
    );
    const recent: Jump[] = model.tiles.map((tile) => ({
      name: tile.title,
      detail: tile.where,
      icon: tileIcons[tile.id],
      run: () => resume(tile),
    }));
    if (!recent.length)
      recent.push({
        name: "Start conversation",
        icon: "assistant",
        run: project.onStartConversation,
      });
    return query ? results(props, query, recent, due) : [...due, ...recent];
  }, [query, props]);
  const index = Math.max(0, Math.min(cursor, visible.length - 1));
  const update = (value: string) => {
    setText(value);
    setCursor(0);
  };
  return (
    <div className="ov-jump">
      <PaperHeader {...props} />
      <label className="ov-find">
        <Icon name="search" />
        <input
          type="search"
          aria-label="Quick jump"
          placeholder="Jump to a file, section or action…"
          value={text}
          onChange={(e) => update(e.target.value)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.metaKey || e.ctrlKey || e.altKey)
              return;
            if (e.key === "Escape" && text) {
              e.preventDefault();
              e.stopPropagation();
              update("");
              return;
            }
            if (!visible.length) return;
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              const next =
                (index + (e.key === "ArrowDown" ? 1 : -1) + visible.length) %
                visible.length;
              setCursor(next);
              list.current
                ?.querySelectorAll<HTMLButtonElement>(".ov-row")
                [next]?.scrollIntoView?.({ block: "nearest" });
            } else if (e.key === "Enter") {
              e.preventDefault();
              visible[index].run();
            }
          }}
        />
        <kbd>↑ ↓</kbd>
      </label>
      <div ref={list} className="ov-jump-list" aria-live="polite">
        {!visible.length && (
          <p className="ov-empty">No matches in this project.</p>
        )}
        {visible.map((item, i) => (
          <div key={i}>
            {!query && i === 0 && !!model.due.length && (
              <div className="ov-heading">
                <h2>
                  Attention <span>{model.due.length}</span>
                </h2>
                <button type="button" onClick={() => open("needs")}>
                  All items →
                </button>
              </div>
            )}
            {!query && i === Math.min(model.due.length, 3) && (
              <div className="ov-heading">
                <h2>Pick up</h2>
                {!!(model.own.length || model.work.length) && (
                  <button type="button" onClick={() => open("conversation")}>
                    Recent work →
                  </button>
                )}
              </div>
            )}
            <button
              type="button"
              className="ov-row"
              title={[item.name, item.detail].filter(Boolean).join(" · ")}
              aria-current={i === index || undefined}
              onClick={item.run}
            >
              <Icon name={item.icon} />
              <span>{item.name}</span>
              {item.detail && <small>{item.detail}</small>}
              {i === index && <kbd aria-hidden="true">↵</kbd>}
            </button>
          </div>
        ))}
      </div>
      <PaperTools {...props} inline />
      {!!model.activity.length && (
        <button type="button" className="ov-row" onClick={() => open("since")}>
          <Icon name="history" />
          Since your last visit <small>{model.activity.length}</small>
        </button>
      )}
    </div>
  );
}
