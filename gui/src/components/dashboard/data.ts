/** Small reads owned by each source. Share pending requests and cap native work
 * across repeated modules. Changing views cancels queued reads for the old scope. */
import { useCallback, useEffect, useRef, useState } from "react";
import { listenNative } from "../../lib/nativeEvents";
import {
  automationClient,
  automationListQuery,
  type AutomationSummary,
} from "../../lib/automationClient";
import { projectClient } from "../../lib/projectClient";
import { projectMapClient } from "../../lib/project-map/client";
import type { HistoryCommit } from "../../lib/project-map/types";
import { folderClient } from "../../lib/projectFolders";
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
/** Conversation and note events arrive in bursts; one refresh covers each. */
const EVENT_DELAY_MS = 500;
/** Coming back to the window refreshes data at most this often. */
const FOCUS_REFRESH_MS = 60_000;
/** Account allowances start a Claude Code process to read, and change slowly. */
const ACCOUNT_REFRESH_MS = 5 * 60_000;
export function useUpdates() {
  const [revision, set] = useState(0);
  const [automation, setAutomation] = useState(0);
  const [accounts, setAccounts] = useState(0);
  const last = useRef({ data: Date.now(), accounts: Date.now() });
  const refreshData = useCallback(() => {
    last.current.data = Date.now();
    set((r) => r + 1);
  }, []);
  const refreshAccounts = useCallback(() => {
    last.current.accounts = Date.now();
    setAccounts((r) => r + 1);
  }, []);
  // The Refresh button reads everything again, at once.
  const refreshAll = useCallback(() => {
    refreshData();
    refreshAccounts();
  }, [refreshData, refreshAccounts]);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let dataTimer: ReturnType<typeof setTimeout> | undefined;
    let accountTimer: ReturnType<typeof setTimeout> | undefined;
    const change = () => {
      if (!timer)
        timer = setTimeout(() => {
          timer = undefined;
          setAutomation((r) => r + 1);
        }, EVENT_DELAY_MS);
    };
    const changed = () => {
      if (!dataTimer)
        dataTimer = setTimeout(() => {
          dataTimer = undefined;
          refreshData();
        }, EVENT_DELAY_MS);
    };
    const accountChanged = () => {
      if (!accountTimer)
        accountTimer = setTimeout(() => {
          accountTimer = undefined;
          refreshAccounts();
        }, EVENT_DELAY_MS);
    };
    const focus = () => {
      const now = Date.now();
      if (now - last.current.data >= FOCUS_REFRESH_MS) refreshData();
      if (now - last.current.accounts >= ACCOUNT_REFRESH_MS) refreshAccounts();
    };
    const stops = (
      ["tasks:changed", "missions:changed", "discovery:changed"] as const
    ).map((e) => listenNative(e, change));
    const off = appEvents.on("conversations-changed", changed);
    const offProjects = appEvents.on("project-notes-changed", changed);
    stops.push(
      listenNative("workbench:event", ({ payload }) => {
        if (
          payload.kind === "turnCompleted" ||
          payload.kind === "sessionTitleUpdated"
        )
          changed();
      }),
      listenNative("chatgpt:account-changed", accountChanged),
    );
    window.addEventListener("focus", focus);
    return () => {
      clearTimeout(timer);
      clearTimeout(dataTimer);
      clearTimeout(accountTimer);
      window.removeEventListener("focus", focus);
      off();
      offProjects();
      for (const stop of stops)
        void stop.then((dispose) => dispose()).catch(() => {});
    };
  }, [refreshData, refreshAccounts]);
  return {
    revision,
    autoRevision: revision + automation,
    accountRevision: accounts,
    refresh: refreshData,
    refreshAll,
  };
}
export const actions = (id: string) =>
  projectClient.taskPage(id, null, "", "open");
export type FolderCommit = HistoryCommit & {
  /** The further folder it was made in; nothing for the main one. */
  folderId?: string;
};
/** Recent commits from each of the project's folders on this computer. One
 * folder that can't be read leaves the others' commits in the list. */
export async function commits(id: string) {
  const folders = (await folderClient.list(id)).filter(
    (folder) => folder.root && !folder.missingRootAt,
  );
  const pages = await Promise.allSettled(
    folders.map((folder) => projectMapClient.history(folder.id, 0)),
  );
  const problems = pages.flatMap((page, i) =>
    page.status === "rejected"
      ? [`${folders[i].name}: ${workbenchErrorMessage(page.reason)}`]
      : [],
  );
  if (problems.length && problems.length === pages.length)
    throw Error(problems.join(" "));
  return {
    problems,
    commits: pages.flatMap((page, i): FolderCommit[] =>
      page.status === "fulfilled"
        ? page.value.commits.map((commit) => ({
            ...commit,
            ...(folders[i].main ? {} : { folderId: folders[i].id }),
          }))
        : [],
    ),
  };
}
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
  const view = history ? "history" : "active";
  return automationClient.list(view, 0, {
    workspaceId: id === "all" ? "" : id,
    kind: kind === "discovery" ? "discovery" : "",
    project: "",
    state: "",
    query: "",
    // A saved filter holds a type and a status group, as on Automations.
    ...(filter && automationListQuery(view, filter)),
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
