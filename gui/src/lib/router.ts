// Central route model for the app shell. The desktop app has no URL bar, but
// every destination still gets a typed route: navigation runs through one
// guarded channel, the current location survives relaunch, and routes
// serialize to the window hash so locations are copyable in development and
// traverse webview history. Each entry this router writes carries its index in
// the session's history, so Back and Forward know whether they can move; a
// declined move returns to the entry it left. A destination that failed to
// render is recorded until the next navigation, and startup opens Home instead
// of it.

export type AppPage =
  | "home"
  | "dashboard"
  | "main"
  | "workspace"
  | "project-index"
  | "tasks"
  | "pipeline"
  | "settings"
  | "help"
  | "history"
  | "batch"
  | "projects"
  | "gallery"
  | "activity";

export type WorkspaceSurface = "chat" | "project";

/** The tabs of the Automations page. */
export type AutomationView = "active" | "scheduled" | "history";

export type AppRoute =
  | { page: "home" }
  | { page: "dashboard" }
  | {
      page: "main";
      /** A queued, running, or finished review; omitted = new review setup. */
      runKey?: string;
    }
  | {
      page: "project-index";
      /** Open the conversation tab on the requested filter. */
      conversations?: "all" | "unfiled" | "archived";
    }
  | {
      page: "workspace";
      /** Switch to this project on entry; omitted = last-used project. */
      projectId?: string;
      surface?: WorkspaceSurface;
      /** Project destination tab (see workspaceNavigation). */
      destination?: string;
      /** Open this conversation on entry. */
      sessionId?: string;
      /** Scroll that conversation to this message, as a search result does. */
      messageId?: string;
      /** Open this project file on entry, at this PDF page. */
      file?: string;
      filePage?: number;
      fileLine?: number;
      /** A single visit from a report. Never put the match or return action
       *  into saved links, session history or file layouts. */
      reportSource?: {
        message: string;
        runId: string;
        editId: string;
        originProjectId?: string;
      };
      revisionId?: string;
      documentStart?: number;
      documentEnd?: number;
      documentHash?: string;
      documentPage?: number;
      noteId?: string;
      /** Select this assistant edit, on the edits destination. */
      editId?: string;
      /** Show this one of the project's folders in Files or Changes. */
      folderId?: string;
    }
  | {
      page: "tasks";
      taskId?: string;
      projectId?: string;
      taskSessionId?: string;
      discoveryId?: string;
      investigationId?: string;
      /** Prefill the automation builder with this input file. */
      automatePath?: string;
      /** Open on this tab; omitted = Active. */
      view?: AutomationView;
      /** Open the starting points for a new automation. */
      create?: boolean;
    }
  | { page: "pipeline"; stageId?: string; fromSetup?: boolean }
  | { page: "gallery" }
  | { page: "batch"; batchId?: string }
  | {
      page: "projects";
      /** Select this review collection on entry; omitted = the first one. */
      collectionId?: string;
    }
  | {
      page: "history";
      runId?: string;
      findingId?: string;
      projectId?: string;
      /** Return to an edit from Files once, without reopening a picker on relaunch. */
      sourceEdit?: { id: string; choose?: boolean };
    }
  | { page: "settings"; section?: string; targetId?: string }
  | { page: "help"; section?: HelpSection }
  | { page: "activity" };

/** Every Help topic, in the order Help lists them. The first is the default. */
export const HELP_SECTIONS = [
  "setup",
  "reviews",
  "workflows",
  "documents",
  "projects",
  "conversations",
  "automations",
  "shortcuts",
  "backup",
  "privacy",
  "troubleshooting",
] as const;
export type HelpSection = (typeof HELP_SECTIONS)[number];

// Hash paths use product vocabulary; internal page ids keep their older names
// (see "Names in the app and in the code" in docs/architecture.md).
const PAGE_TO_PATH: Record<AppPage, string> = {
  home: "/home",
  dashboard: "/dashboard",
  main: "/reviews/new",
  "project-index": "/projects",
  workspace: "/project",
  tasks: "/automations",
  pipeline: "/reviews/designer",
  gallery: "/reviews/gallery",
  batch: "/reviews/batch",
  projects: "/reviews/collections",
  history: "/reviews/history",
  settings: "/settings",
  help: "/help",
  activity: "/activity",
};

/** One review in the run queue (`main` with a run key). */
const RUN_PATH = "/reviews/run";

const PATH_TO_PAGE = new Map<string, AppPage>([
  ...Object.entries(PAGE_TO_PATH).map(
    ([page, path]) => [path, page as AppPage] as const,
  ),
  [RUN_PATH, "main"],
  // Saved links from before chats moved into Projects.
  ["/conversations", "project-index"],
]);

export function serializeRoute(route: AppRoute): string {
  let path = PAGE_TO_PATH[route.page];
  const query = new URLSearchParams();
  switch (route.page) {
    case "batch":
      if (route.batchId) query.set("batch", route.batchId);
      break;
    case "pipeline":
      if (route.stageId) query.set("stage", route.stageId);
      if (route.fromSetup) query.set("from", "setup");
      break;
    case "main":
      if (route.runKey)
        path = `${RUN_PATH}/${encodeURIComponent(route.runKey)}`;
      break;
    case "workspace":
      if (route.projectId) path += `/${encodeURIComponent(route.projectId)}`;
      if (route.destination) query.set("dest", route.destination);
      if (route.surface) query.set("surface", route.surface);
      if (route.sessionId) query.set("session", route.sessionId);
      if (route.sessionId && route.messageId)
        query.set("message", route.messageId);
      if (route.file) query.set("file", route.file);
      if (route.revisionId) query.set("revision", route.revisionId);
      if (route.noteId) query.set("note", route.noteId);
      if (route.editId) query.set("edit", route.editId);
      if (route.folderId) query.set("folder", route.folderId);
      if (route.file && route.filePage)
        query.set("filePage", String(route.filePage));
      if (route.file && route.fileLine)
        query.set("fileLine", String(route.fileLine));
      if (route.revisionId) {
        if (route.documentStart !== undefined)
          query.set("start", String(route.documentStart));
        if (route.documentEnd !== undefined)
          query.set("end", String(route.documentEnd));
        if (route.documentHash) query.set("hash", route.documentHash);
        if (route.documentPage)
          query.set("documentPage", String(route.documentPage));
      }
      break;
    case "tasks":
      if (route.projectId) query.set("project", route.projectId);
      if (route.taskId) query.set("task", route.taskId);
      if (route.taskSessionId) query.set("session", route.taskSessionId);
      if (route.investigationId)
        query.set("investigation", route.investigationId);
      if (route.discoveryId) query.set("discovery", route.discoveryId);
      if (route.automatePath) query.set("automate", route.automatePath);
      if (route.view && route.view !== "active") query.set("view", route.view);
      if (route.create) query.set("new", "1");
      break;
    case "projects":
      if (route.collectionId) query.set("collection", route.collectionId);
      break;
    case "project-index":
      if (route.conversations) query.set("conversations", route.conversations);
      break;
    case "history":
      if (route.runId) query.set("run", route.runId);
      if (route.findingId) query.set("finding", route.findingId);
      if (route.projectId) query.set("project", route.projectId);
      break;
    case "settings":
      if (route.section) path += `/${encodeURIComponent(route.section)}`;
      if (route.targetId) query.set("target", route.targetId);
      break;
    case "help":
      if (route.section) query.set("section", route.section);
      break;
  }
  const suffix = query.toString();
  return `#${path}${suffix ? `?${suffix}` : ""}`;
}

/** Parse a serialized route ("#/reviews/history?run=…"). Unknown or malformed → null. */
export function parseRoute(
  serialized: string | null | undefined,
): AppRoute | null {
  if (!serialized) return null;
  const raw = serialized.startsWith("#") ? serialized.slice(1) : serialized;
  const [pathPart, queryPart] = raw.split("?", 2);
  const query = new URLSearchParams(queryPart ?? "");
  const position = (name: string, minimum = 1) => {
    const raw = query.get(name);
    const value = Number(raw);
    return raw !== null &&
      raw.trim() !== "" &&
      Number.isSafeInteger(value) &&
      value >= minimum
      ? value
      : undefined;
  };
  const segments = pathPart.split("/").filter(Boolean);
  if (segments.length === 0) return null;
  // Longest-prefix match so "/reviews/history" wins over "/reviews".
  for (let take = segments.length; take >= 1; take--) {
    const candidate = `/${segments.slice(0, take).join("/")}`;
    const page = PATH_TO_PAGE.get(candidate);
    if (!page) continue;
    let rest: string[];
    try {
      rest = segments.slice(take).map(decodeURIComponent);
    } catch {
      return null;
    }
    switch (page) {
      case "batch":
        return {
          page,
          ...(query.get("batch") ? { batchId: query.get("batch")! } : {}),
        };
      case "pipeline":
        return {
          page,
          ...(query.get("stage") ? { stageId: query.get("stage")! } : {}),
          ...(query.get("from") === "setup" ? { fromSetup: true } : {}),
        };
      case "main":
        return rest[0] ? { page, runKey: rest[0] } : { page };
      case "workspace":
        return {
          page,
          ...(rest[0] ? { projectId: rest[0] } : {}),
          ...(query.get("dest") ? { destination: query.get("dest")! } : {}),
          ...(query.get("surface") === "chat" ||
          query.get("surface") === "project"
            ? { surface: query.get("surface") as WorkspaceSurface }
            : {}),
          ...(query.get("session") ? { sessionId: query.get("session")! } : {}),
          ...(query.get("session") && query.get("message")
            ? { messageId: query.get("message")! }
            : {}),
          ...(query.get("file") ? { file: query.get("file")! } : {}),
          ...(query.get("revision")
            ? { revisionId: query.get("revision")! }
            : {}),
          ...(query.get("note") ? { noteId: query.get("note")! } : {}),
          ...(query.get("edit") ? { editId: query.get("edit")! } : {}),
          ...(query.get("folder") ? { folderId: query.get("folder")! } : {}),
          ...(query.get("file") && position("filePage") !== undefined
            ? { filePage: position("filePage") }
            : {}),
          ...(query.get("file") && position("fileLine") !== undefined
            ? { fileLine: position("fileLine") }
            : {}),
          ...(query.get("revision") &&
          query.get("hash") &&
          position("start", 0) !== undefined &&
          position("end", 0) !== undefined &&
          position("end", 0)! >= position("start", 0)!
            ? {
                documentStart: position("start", 0),
                documentEnd: position("end", 0),
                documentHash: query.get("hash")!,
                ...(position("documentPage") !== undefined
                  ? { documentPage: position("documentPage") }
                  : {}),
              }
            : {}),
        };
      case "tasks":
        return {
          page,
          ...(query.get("project") ? { projectId: query.get("project")! } : {}),
          ...(query.get("task") ? { taskId: query.get("task")! } : {}),
          ...(query.get("session")
            ? { taskSessionId: query.get("session")! }
            : {}),
          ...(query.get("investigation")
            ? { investigationId: query.get("investigation")! }
            : {}),
          ...(query.get("discovery")
            ? { discoveryId: query.get("discovery")! }
            : {}),
          ...(query.get("automate")
            ? { automatePath: query.get("automate")! }
            : {}),
          ...(query.get("view") === "scheduled" ||
          query.get("view") === "history"
            ? { view: query.get("view") as AutomationView }
            : {}),
          ...(query.get("new") === "1" ? { create: true } : {}),
        };
      case "projects":
        return {
          page,
          ...(query.get("collection")
            ? { collectionId: query.get("collection")! }
            : {}),
        };
      case "project-index": {
        const conversations =
          query.get("conversations") ??
          (candidate === "/conversations" ? "all" : null);
        return conversations === "unfiled" ||
          conversations === "all" ||
          conversations === "archived"
          ? { page, conversations }
          : { page };
      }
      case "history":
        return {
          page,
          ...(query.get("run") ? { runId: query.get("run")! } : {}),
          ...(query.get("finding") ? { findingId: query.get("finding")! } : {}),
          ...(query.get("project") ? { projectId: query.get("project")! } : {}),
        };
      case "settings":
        return {
          page,
          ...(rest[0] ? { section: rest[0] } : {}),
          ...(query.get("target") ? { targetId: query.get("target")! } : {}),
        };
      case "help": {
        const section = HELP_SECTIONS.find((id) => id === query.get("section"));
        return section ? { page, section } : { page };
      }
      default:
        return { page };
    }
  }
  return null;
}

export interface RouterSnapshot {
  route: AppRoute;
  /** Increments on every commit, including re-commits of an equal route, so
   * subscribers can honor repeated entry requests ("open project" twice). */
  revision: number;
}

export type NavigationGuard = (next: AppRoute) => Promise<boolean>;

/** Whether Back and Forward have somewhere to go in this session. */
interface HistoryPosition {
  canGoBack: boolean;
  canGoForward: boolean;
}

const ROUTE_STORAGE_KEY = "pipeline.ui.route";
/** The destination whose last render failed, so a relaunch does not reopen it. */
const FAILED_ROUTE_KEY = "pipeline.ui.failedRoute";
/** The history.state field holding an entry's place in this session. */
const HISTORY_INDEX_KEY = "pipelineHistoryIndex";

const entryIndex = (state: unknown): number | null => {
  const value =
    state && typeof state === "object"
      ? (state as Record<string, unknown>)[HISTORY_INDEX_KEY]
      : undefined;
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0
    ? value
    : null;
};

class Router {
  private snapshot: RouterSnapshot = { route: { page: "home" }, revision: 0 };
  private listeners = new Set<(snapshot: RouterSnapshot) => void>();
  private guard: NavigationGuard | null = null;
  private hashInstalled = false;
  private recoveryRoute: AppRoute | null = null;
  /** The active history entry and the furthest one Forward can reach. */
  private historyIndex = 0;
  private historyEnd = 0;
  /** The entry whose address is on screen, and that address. */
  private shownIndex = 0;
  private shownHash = "";
  /** A Back or Forward waiting for the leave guard. */
  private pendingHash: string | null = null;
  private position: HistoryPosition = { canGoBack: false, canGoForward: false };

  /** Set the initial route without persisting or guarding (startup only). */
  init(route: AppRoute) {
    this.snapshot = { route, revision: this.snapshot.revision + 1 };
  }

  /**
   * After the whole interface failed, the app remounts and starts again. This
   * route replaces the startup route until the next navigation.
   */
  restartAt(route: AppRoute) {
    this.recoveryRoute = route;
  }

  /** The route set by restartAt, if nothing has navigated since. */
  get restartRoute(): AppRoute | null {
    return this.recoveryRoute;
  }

  getSnapshot = (): RouterSnapshot => this.snapshot;

  get route(): AppRoute {
    return this.snapshot.route;
  }

  subscribe = (listener: (snapshot: RouterSnapshot) => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  /** Step back through this session's history. The leave guard still runs,
   * and a step it is still deciding holds further steps. */
  back() {
    if (this.position.canGoBack && this.pendingHash === null)
      window.history.back();
  }

  forward() {
    if (this.position.canGoForward && this.pendingHash === null)
      window.history.forward();
  }

  setGuard(guard: NavigationGuard | null) {
    this.guard = guard;
  }

  /** Guarded navigation. Resolves false when the guard declined. */
  async navigate(next: AppRoute): Promise<boolean> {
    if (this.guard && !(await this.guard(next))) return false;
    this.apply(next);
    return true;
  }

  /** Commit a route without running the guard (for flows that already asked). */
  apply(next: AppRoute) {
    this.commit(next, false);
  }

  /**
   * Record where a page has moved to on its own, for the next launch and for
   * Back and Forward returning to this entry. Nothing is navigating, so
   * subscribers hear nothing. A page that has been left no longer speaks for
   * the saved route.
   */
  remember(next: AppRoute) {
    if (next.page !== this.snapshot.route.page) return;
    try {
      localStorage.setItem(ROUTE_STORAGE_KEY, serializeRoute(next));
    } catch {
      /* Preference storage is optional. */
    }
    if (this.hashInstalled && this.pendingHash === null)
      this.writeHash(serializeRoute(next), true);
  }

  /**
   * Reopen `next` after a restart instead of the page on screen, whose address
   * lasts only until Pipeline quits. The window's address stays as it is.
   */
  rememberForRestart(next: AppRoute) {
    try {
      localStorage.setItem(ROUTE_STORAGE_KEY, serializeRoute(next));
    } catch {
      /* Preference storage is optional. */
    }
  }

  /** Reflect committed routes into the window hash and honor back/forward. */
  installHashSync() {
    if (this.hashInstalled || typeof window === "undefined") return;
    this.hashInstalled = true;
    // After a reload the entry keeps its place in this session's history.
    const stamped = entryIndex(window.history.state);
    if (stamped !== null) {
      this.historyIndex = stamped;
      this.historyEnd = stamped;
    } else {
      try {
        window.history.replaceState(
          this.entryState(this.historyIndex),
          "",
          window.location.href,
        );
      } catch {
        /* History access is optional (some webviews restrict it). */
      }
    }
    window.addEventListener("popstate", this.followHistory);
    window.addEventListener("hashchange", this.followHistory);
    // Adopt a pre-set hash (dev deep link) or publish the current route.
    const initial = parseRoute(window.location.hash);
    if (initial) this.commit(initial, true);
    else this.writeHash(serializeRoute(this.snapshot.route), true);
  }

  /** `inPlace`: the route already has its own entry (Back, Forward, a link). */
  private commit(next: AppRoute, inPlace: boolean) {
    const previous = serializeRoute(this.snapshot.route);
    this.snapshot = { route: next, revision: this.snapshot.revision + 1 };
    this.recoveryRoute = null;
    try {
      localStorage.setItem(ROUTE_STORAGE_KEY, serializeRoute(next));
      // A new visit supersedes an earlier render failure.
      localStorage.removeItem(FAILED_ROUTE_KEY);
    } catch {
      /* Preference storage is optional. */
    }
    this.syncHash(previous, inPlace);
    for (const listener of [...this.listeners]) listener(this.snapshot);
  }

  /**
   * Back, Forward, or a hash changed by hand. A traversal fires popstate and,
   * when the address differs, hashchange; both arrive here.
   */
  private followHistory = () => {
    const from = this.shownIndex;
    this.syncHistoryIndex();
    const hash = window.location.hash;
    if (hash === this.shownHash) {
      // A declined move returning, or a step between equal entries.
      this.shownIndex = this.historyIndex;
      return;
    }
    if (hash === this.pendingHash) return;
    const parsed = parseRoute(hash);
    if (!parsed) {
      this.writeHash(this.shownHash, true);
      return;
    }
    const to = this.historyIndex;
    this.pendingHash = hash;
    void (this.guard ? this.guard(parsed) : Promise.resolve(true)).then(
      (allowed) => {
        this.pendingHash = null;
        if (allowed) this.commit(parsed, true);
        else this.returnTo(from, to);
      },
    );
  };

  private syncHistoryIndex() {
    const stamped = entryIndex(window.history.state);
    if (stamped === null) {
      // An entry this router did not write, such as a hash typed during
      // development, follows the one that was active.
      this.historyIndex += 1;
      this.historyEnd = this.historyIndex;
      try {
        window.history.replaceState(
          this.entryState(this.historyIndex),
          "",
          window.location.href,
        );
      } catch {
        /* History access is optional (some webviews restrict it). */
      }
    } else {
      this.historyIndex = stamped;
      this.historyEnd = Math.max(this.historyEnd, stamped);
    }
    this.updatePosition();
  }

  /** Undo a Back or Forward that the leave guard declined. */
  private returnTo(from: number, to: number) {
    if (from !== to && this.historyIndex === to) {
      try {
        window.history.go(from - to);
        return;
      } catch {
        /* Show the current address on this entry instead. */
      }
    }
    this.writeHash(this.shownHash, true);
  }

  private syncHash(previousSerialized: string, inPlace: boolean) {
    if (!this.hashInstalled) return;
    const next = serializeRoute(this.snapshot.route);
    if (next === previousSerialized && window.location.hash === next) {
      this.shownIndex = this.historyIndex;
      this.shownHash = next;
      return;
    }
    this.writeHash(next, inPlace || next === previousSerialized);
  }

  private writeHash(hash: string, replace: boolean) {
    try {
      if (replace) {
        window.history.replaceState(
          this.entryState(this.historyIndex),
          "",
          hash,
        );
      } else {
        window.history.pushState(
          this.entryState(this.historyIndex + 1),
          "",
          hash,
        );
        this.historyIndex += 1;
        this.historyEnd = this.historyIndex;
      }
    } catch {
      /* History access is optional (some webviews restrict it). */
    }
    this.shownIndex = this.historyIndex;
    this.shownHash = window.location.hash;
    this.updatePosition();
  }

  private entryState(index: number) {
    return { [HISTORY_INDEX_KEY]: index };
  }

  private updatePosition() {
    this.position = {
      canGoBack: this.historyIndex > 0,
      canGoForward: this.historyIndex < this.historyEnd,
    };
  }
}

export const router = new Router();

/** Record that a destination failed to render, so startup skips it. */
export function markRouteFailed(route: AppRoute) {
  try {
    localStorage.setItem(FAILED_ROUTE_KEY, serializeRoute(route));
  } catch {
    /* Preference storage is optional. */
  }
}

/** Forget a render failure, for a researcher who tries the page again. */
export function clearRouteFailure() {
  try {
    localStorage.removeItem(FAILED_ROUTE_KEY);
  } catch {
    /* Preference storage is optional. */
  }
}

/** The page whose last render failed, if it has not been visited since. */
export function failedRoutePage(
  storage: Pick<Storage, "getItem">,
): AppPage | null {
  try {
    return parseRoute(storage.getItem(FAILED_ROUTE_KEY))?.page ?? null;
  } catch {
    return null;
  }
}

/** Places a researcher visits to change something, not work to continue. */
const NOT_RESTORED: readonly AppPage[] = ["settings", "help"];

/** The route a fresh launch should restore, from the persisted location. */
export function restoreRoute(
  storage: Pick<Storage, "getItem">,
): AppRoute | null {
  const read = (key: string): string | null => {
    try {
      return storage.getItem(key);
    } catch {
      // A blocked preference store must not prevent startup.
      return null;
    }
  };
  const parsed = parseRoute(read(ROUTE_STORAGE_KEY));
  if (parsed?.page === "workspace" && parsed.messageId) {
    // A search result's message belongs to that visit. A relaunch reopens the
    // conversation where it ends.
    const { messageId: _visited, ...conversation } = parsed;
    return conversation;
  }
  if (parsed)
    return NOT_RESTORED.includes(parsed.page) ? { page: "home" } : parsed;
  // Legacy key from builds that only remembered four pages.
  const legacy = read("pipeline.ui.page");
  if (legacy === "workspace" || legacy === "project-index" || legacy === "home")
    return { page: legacy };
  if (legacy === "conversations")
    return { page: "project-index", conversations: "all" };
  if (legacy === "main") return { page: "main" };
  return null;
}
