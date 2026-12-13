/** Small reads owned by each source. Share pending requests and cap native work
 * across repeated modules. Changing views cancels queued reads for the old scope. */
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  automationClient,
  type AutomationSummary,
} from "../../lib/automationClient";
import { projectClient } from "../../lib/projectClient";
import { projectMapClient } from "../../lib/project-map/client";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { AppRoute } from "../../lib/router";
import type { ProjectIndexItem } from "../../lib/projectIndex";
import { conversationClient } from "../../lib/workbench/conversationClient";
import { appEvents } from "../../lib/appEvents";
import type { Tile } from "./layout";

export type Project = ProjectIndexItem;
export type Source<T> = { data?: T; error?: string; pending: boolean };
const reads = new Map<string, Promise<unknown>>();
const queue: Array<() => void> = [];
let active = 0;
function next() {
  while (active < 4 && queue.length) queue.shift()!();
}
function shared<T>(key: string, read: () => Promise<T>) {
  let request = reads.get(key) as Promise<T> | undefined;
  if (!request) {
    request = Promise.resolve()
      .then(read)
      .finally(() => {
        reads.delete(key);
        active--;
        next();
      });
    active++;
    reads.set(key, request);
  }
  return request;
}
export function useSource<T>(
  key: string,
  revision: number,
  read: () => Promise<T>,
): Source<T> {
  const [result, set] = useState<Source<T> & { key: string }>({
    pending: true,
    key,
  });
  useEffect(() => {
    let live = true;
    set((old) =>
      old.key === key ? { ...old, pending: true } : { key, pending: true },
    );
    const run = () => {
      if (live)
        void shared(JSON.stringify([key, revision]), read).then(
          (data) => {
            if (live) set({ key, data, pending: false });
          },
          (cause) => {
            if (live)
              set((old) => ({
                ...old,
                error: workbenchErrorMessage(cause),
                pending: false,
              }));
          },
        );
    };
    queue.push(run);
    next();
    return () => {
      live = false;
    };
    // The key includes the read parameters, not the render's function identity.
  }, [key, revision]);
  return result.key === key ? result : { pending: true };
}
export function useUpdates() {
  const [revision, set] = useState(0);
  const [automation, setAutomation] = useState(0);
  const refresh = () => set((r) => r + 1);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const change = () => {
      if (!timer)
        timer = setTimeout(() => {
          timer = undefined;
          setAutomation((r) => r + 1);
        }, 500);
    };
    const stops = [
      "tasks:changed",
      "missions:changed",
      "discovery:changed",
    ].map((e) => listen(e, change));
    const off = appEvents.on("conversations-changed", refresh);
    const offProjects = appEvents.on("project-notes-changed", refresh);
    stops.push(
      listen<{ kind: string }>("workbench:event", ({ payload }) => {
        if (
          payload.kind === "turnCompleted" ||
          payload.kind === "sessionTitleUpdated"
        )
          refresh();
      }),
    );
    window.addEventListener("focus", refresh);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("focus", refresh);
      off();
      offProjects();
      for (const stop of stops)
        void stop.then((dispose) => dispose()).catch(() => {});
    };
  }, []);
  return { revision, autoRevision: revision + automation, refresh };
}
export const actions = (id: string) =>
  projectClient.taskPage(id, null, "", "open");
export const commits = (id: string) => projectMapClient.history(id, 0);
export const chats = (id: string, tile: Tile) =>
  conversationClient.index(
    !!tile.archived,
    id === "unfiled",
    tile.query ?? "",
    false,
    null,
    id === "unfiled" || id === "all" ? null : id,
    10,
  );
export function runs(
  id: string,
  kind: "attention" | "discovery" | "runs",
  history: boolean,
  filter?: Tile["runFilter"],
) {
  return automationClient.list(history ? "history" : "active", 0, {
    workspaceId: id === "all" ? "" : id,
    kind: kind === "discovery" ? "discovery" : "",
    project: "",
    state: "",
    query: "",
    ...(filter && {
      kind: filter.kind,
      project: filter.project,
      query: filter.query,
      state: filter.state,
    }),
    attentionOnly: kind === "attention",
  });
}
export function runRoute(run: AutomationSummary, history: boolean): AppRoute {
  return {
    page: "tasks",
    view: history ? "history" : "active",
    ...(run.kind === "task"
      ? { taskId: run.id }
      : run.kind === "research"
        ? { investigationId: run.id }
        : { discoveryId: run.id }),
  };
}
export function useRows<T>(
  key: string,
  ids: string[],
  revision: number,
  read: (id: string) => Promise<T>,
) {
  const signature = JSON.stringify([key, ids]);
  const [state, set] = useState<{ key: string; rows: Map<string, Source<T>> }>({
    key: signature,
    rows: new Map(),
  });
  useEffect(() => {
    let live = true;
    set((old) => ({
      key: signature,
      rows: new Map(
        ids.map((id) => [
          id,
          {
            ...(old.key === signature ? old.rows.get(id) : undefined),
            pending: true,
          },
        ]),
      ),
    }));
    const update = (id: string, value: Partial<Source<T>>) => {
      if (live)
        set((old) => ({
          key: signature,
          rows: new Map(old.rows).set(id, {
            ...old.rows.get(id),
            pending: false,
            ...value,
          }),
        }));
    };
    for (const id of ids)
      queue.push(() => {
        if (live)
          void shared(JSON.stringify([key, id, revision]), () => read(id)).then(
            (data) => update(id, { data, error: undefined }),
            (e) => update(id, { error: workbenchErrorMessage(e) }),
          );
      });
    next();
    return () => {
      live = false;
    };
  }, [signature, revision]);
  const rows =
    state.key === signature ? state.rows : new Map<string, Source<T>>();
  return {
    rows,
    pending: ids.some((id) => rows.get(id)?.pending !== false),
    errors: [...rows].flatMap(([id, v]) =>
      v.error ? [{ id, message: v.error }] : [],
    ),
  };
}
