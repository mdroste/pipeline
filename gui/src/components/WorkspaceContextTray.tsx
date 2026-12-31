import { confirmDialog } from "./DialogService";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  deskClient,
  type ContextItem,
  type ContextSelection,
  type OpenResearchObject,
} from "../lib/deskClient";
import { appEvents } from "../lib/appEvents";
import { plural } from "../lib/format";
import { workbenchErrorMessage } from "../lib/workbenchError";
import useContainerWidth from "../hooks/useContainerWidth";
import { asContextItems } from "../lib/workspaceAttachments";
import { dateTimeLabel } from "../lib/time";
import Popover from "../ui/Popover";
import Tooltip from "../ui/Tooltip";
import { Menu, MenuItem, MenuLabel, MenuSeparator } from "../ui/Menu";
import { Icon, type IconName } from "../ui/icons";
import { SOURCE_ROLES, sourceKey } from "./workspace/composerSources";

export const addContextObject = (
  workspaceId: string,
  object: OpenResearchObject,
) => appEvents.emit("context-add", { workspaceId, objects: [object] });
/** Add several sources at once, as soon as the conversation can take them. */
export const addContextObjectsWhenReady = (
  workspaceId: string,
  objects: OpenResearchObject[],
) => appEvents.emit("context-add", { workspaceId, objects, whenReady: true });

const roles = Object.keys(SOURCE_ROLES) as ContextItem["role"][];
const kindIcon = (kind: string): IconName =>
  kind === "dataset" ? "data" : kind === "result" ? "result" : "file";
/** Chips shown in the row before measuring; the rest sit behind "+N more". */
const DEFAULT_VISIBLE = 3;
/** Each visible chip keeps room for a readable name beside the overflow button. */
const visibleFor = (width: number | null) =>
  width === null
    ? DEFAULT_VISIBLE
    : Math.max(1, Math.min(4, Math.floor((width - 70) / 126)));

function SourceChip({
  name,
  capture,
  item,
  disabled,
  onOpen,
  onRole,
  onRemove,
}: {
  name: string;
  capture?: string;
  item: ContextItem;
  disabled: boolean;
  onOpen: () => void;
  onRole: (role: ContextItem["role"]) => void;
  onRemove: () => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  // A right-click opens the same menu at the cursor.
  const [point, setPoint] = useState<{ x: number; y: number } | null>(null);
  const role = SOURCE_ROLES[item.role] ?? item.role;
  return (
    <span className="workspace-source-chip">
      <Tooltip label={[name, role, capture].filter(Boolean).join(" · ")}>
        <button
          ref={trigger}
          type="button"
          aria-haspopup="menu"
          aria-expanded={open}
          aria-label={`${name}, used as ${role}. Change how it is used${capture ? `. ${capture}` : ""}`}
          disabled={disabled}
          onClick={() => {
            setPoint(null);
            setOpen((value) => !value);
          }}
          onContextMenu={(event) => {
            if (event.defaultPrevented) return;
            event.preventDefault();
            setPoint({ x: event.clientX, y: event.clientY });
            setOpen(true);
          }}
          className="workspace-source-chip-main"
        >
          <Icon
            size="sm"
            name={kindIcon(item.object.kind)}
            className="shrink-0 text-ink-muted"
          />
          <span>{name}</span>
          {item.role !== "source" && (
            <small className="workspace-source-role">{role}</small>
          )}
        </button>
      </Tooltip>
      <button
        type="button"
        aria-label={`Remove source ${name}`}
        disabled={disabled}
        onClick={onRemove}
        className="workspace-source-chip-remove"
      >
        <Icon size="sm" name="close" />
      </button>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        anchorPoint={point}
        label={`Role for ${name}`}
        side={point ? "bottom" : "top"}
        align="start"
        offset={point ? 2 : undefined}
        closeOnAnchorPress={point !== null}
      >
        <MenuItem onSelect={onOpen}>Open</MenuItem>
        <MenuItem
          onSelect={() =>
            void confirmDialog(
              `${name} · ${role}${capture ? `\n${capture}` : ""}\nVersion ${item.object.revision}${item.object.start != null ? "\nAn excerpt of this source" : ""}`,
              {
                title: "Source details",
                acknowledgeOnly: true,
                confirmLabel: "Close",
              },
            )
          }
        >
          Details…
        </MenuItem>
        {item.object.start != null && <MenuLabel>Excerpt</MenuLabel>}
        {capture && <MenuLabel>{capture}</MenuLabel>}
        <MenuLabel>Use as</MenuLabel>
        {roles.map((value) => (
          <MenuItem
            key={value}
            checked={item.role === value}
            onSelect={() => {
              if (item.role !== value) onRole(value);
            }}
          >
            {SOURCE_ROLES[value]}
          </MenuItem>
        ))}
        <MenuSeparator />
        <MenuItem onSelect={onRemove}>Remove source</MenuItem>
      </Menu>
    </span>
  );
}

export default function WorkspaceContextTray({
  workspaceId,
  sessionId,
  disabled,
  onError,
  onRoles,
}: {
  workspaceId: string;
  sessionId: string;
  disabled: boolean;
  onError: (message: string) => void;
  /** Told the saved role of each source once they are known. */
  onRoles?: (sessionId: string, roles: ContextItem["role"][]) => void;
}) {
  const [selection, setSelection] = useState<ContextSelection>({
    revision: 0,
    items: [],
  });
  const [busy, setBusy] = useState(false);
  const [captures, setCaptures] = useState<Record<string, string>>({});
  const [loadedSession, setLoadedSession] = useState<string | null>(null);
  const [names, setNames] = useState<Record<string, string>>({});
  // Each source's title is read once: reading one loads its full text.
  const titles = useRef(new Map<string, string>());
  const [pending, setPending] = useState<OpenResearchObject[]>([]);
  const [moreOpen, setMoreOpen] = useState(false);
  const more = useRef<HTMLButtonElement>(null);
  const [row, rowWidth] = useContainerWidth<HTMLDivElement>();
  const [compact, setCompact] = useState(false);
  useEffect(() => {
    const pane = row.current?.closest(".workspace-assistant");
    if (!pane || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      setCompact(height < 460 || (width < 460 && height < 700));
    });
    observer.observe(pane);
    return () => observer.disconnect();
  }, [row]);
  const scope = useRef(0);
  const saving = useRef(false);
  useEffect(() => {
    const epoch = ++scope.current;
    saving.current = false;
    setLoadedSession(null);
    setSelection({ revision: 0, items: [] });
    titles.current = new Map();
    setNames({});
    setCaptures({});
    setPending([]);
    setMoreOpen(false);
    setBusy(false);
    void deskClient
      .context(sessionId)
      .then((value) => {
        if (scope.current === epoch) {
          setSelection(value);
          setLoadedSession(sessionId);
        }
      })
      .catch((e) => {
        if (scope.current === epoch) onError(workbenchErrorMessage(e));
      });
    return () => {
      ++scope.current;
    };
  }, [sessionId, workspaceId, onError]);
  useEffect(() => {
    let alive = true;
    const unread = selection.items.filter(
      (item) => !titles.current.has(sourceKey(item.object)),
    );
    if (!unread.length) return;
    void Promise.allSettled(
      unread.map((item) => deskClient.read(workspaceId, item.object)),
    ).then((results) => {
      if (!alive) return;
      // The chip says so itself; a source that stays unreadable would otherwise
      // raise an error every time the conversation opens.
      const readCaptures: Record<string, string> = {};
      results.forEach((result, index) => {
        const { object } = unread[index];
        if (result.status === "fulfilled" && result.value.capturedAt) {
          const date = new Date(result.value.capturedAt);
          if (!Number.isNaN(date.getTime()))
            readCaptures[sourceKey(object)] = `Captured ${dateTimeLabel(date)}`;
        }
        titles.current.set(
          sourceKey(object),
          result.status === "fulfilled"
            ? result.value.title
            : `${object.kind} (couldn’t be read)`,
        );
      });
      setNames(Object.fromEntries(titles.current));
      setCaptures((old) => ({ ...old, ...readCaptures }));
    });
    return () => {
      alive = false;
    };
  }, [selection, workspaceId]);
  const save = useCallback(
    async (items: ContextItem[]) => {
      if (disabled || saving.current || loadedSession !== sessionId) return;
      const epoch = scope.current;
      saving.current = true;
      setBusy(true);
      try {
        const updated = await deskClient.saveContext(
          sessionId,
          selection,
          items,
        );
        if (scope.current === epoch) setSelection(updated);
      } catch (e) {
        if (scope.current !== epoch) return;
        onError(workbenchErrorMessage(e));
        try {
          const current = await deskClient.context(sessionId);
          if (scope.current === epoch) setSelection(current);
        } catch (reloadError) {
          if (scope.current === epoch) {
            setLoadedSession(null);
            onError(workbenchErrorMessage(reloadError));
          }
        }
      } finally {
        if (scope.current === epoch) {
          saving.current = false;
          setBusy(false);
        }
      }
    },
    [disabled, loadedSession, sessionId, selection, onError],
  );
  const ready = !disabled && !busy && loadedSession === sessionId;
  const add = useCallback(
    (objects: OpenResearchObject[]) => {
      const fresh = objects.filter(
        (object, index) =>
          objects.findIndex(
            (other) => sourceKey(other) === sourceKey(object),
          ) === index &&
          !selection.items.some(
            (item) => sourceKey(item.object) === sourceKey(object),
          ),
      );
      if (!fresh.length) return;
      void save([
        ...selection.items,
        ...asContextItems(fresh, selection.items.length),
      ]);
    },
    [save, selection],
  );
  useEffect(() => {
    return appEvents.on("context-add", (detail) => {
      if (detail.workspaceId !== workspaceId) return;
      if (disabled || loadedSession !== sessionId || saving.current) {
        if (detail.whenReady)
          setPending((current) => [...current, ...detail.objects]);
        else
          onError(
            "Wait for the conversation and its sources to finish updating.",
          );
        return;
      }
      add(detail.objects);
    });
  }, [workspaceId, sessionId, loadedSession, disabled, onError, add]);
  // Sources held back during an import are added once changes are possible.
  useEffect(() => {
    if (!ready || !pending.length || saving.current) return;
    setPending([]);
    add(pending);
  }, [ready, pending, add]);

  const reportRoles = useRef(onRoles);
  reportRoles.current = onRoles;
  useEffect(() => {
    if (loadedSession !== sessionId) return;
    reportRoles.current?.(
      sessionId,
      selection.items.map((item) => item.role),
    );
  }, [loadedSession, sessionId, selection]);

  // Show every source when all fit; otherwise leave room for "+N more".
  const fits = compact ? 0 : visibleFor(rowWidth);
  const visible =
    selection.items.length <= fits ? selection.items.length : fits;
  const hidden = selection.items.length - visible;
  useEffect(() => {
    if (hidden <= 0) setMoreOpen(false);
  }, [hidden]);

  // An empty or still-loading source list takes no space.
  const empty = loadedSession !== sessionId || !selection.items.length;
  const locked = disabled || busy;
  const chip = (item: ContextItem, index: number) => (
    <SourceChip
      key={sourceKey(item.object)}
      name={names[sourceKey(item.object)] ?? item.object.kind}
      capture={captures[sourceKey(item.object)]}
      item={item}
      disabled={locked}
      onOpen={() =>
        appEvents.emit("open-object", { workspaceId, object: item.object })
      }
      onRole={(role) =>
        void save(
          selection.items.map((value, n) =>
            n === index ? { ...value, role } : value,
          ),
        )
      }
      onRemove={() => void save(selection.items.filter((_, n) => n !== index))}
    />
  );
  return (
    <div
      ref={row}
      hidden={empty}
      role="group"
      aria-label="Sources"
      className="workspace-source-row"
      data-compact={compact || undefined}
    >
      {selection.items.slice(0, visible).map(chip)}
      {hidden > 0 && (
        <>
          <button
            ref={more}
            type="button"
            aria-haspopup="dialog"
            aria-expanded={moreOpen}
            onClick={() => setMoreOpen((value) => !value)}
            className="workspace-source-more"
          >
            {compact ? plural(hidden, "source") : `+${hidden} more`}
          </button>
          <Popover
            open={moreOpen}
            onClose={() => setMoreOpen(false)}
            anchorRef={more}
            label="More sources"
            side="top"
            align="end"
            width={280}
          >
            <div className="workspace-source-overflow">
              {selection.items
                .slice(visible)
                .map((item, index) => chip(item, index + visible))}
            </div>
          </Popover>
        </>
      )}
    </div>
  );
}
