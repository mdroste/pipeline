// Typed in-app event bus for cross-component commands that are not
// navigation (navigation goes through lib/router). Replaces the untyped
// window CustomEvent channels.

import type { FileLocation } from "./fileLinks";
import type { OpenResearchObject } from "./deskClient";
import type { Workspace } from "./workbench/sessionTypes";
import type { ProjectIssueLedger } from "./reviewCollectionTypes";

/** A file dragged out of a project's file list. `x` and `y` are client pixels. */
export interface ProjectFileDrag {
  paths: string[];
  /** "drop" and "cancel" end the drag. */
  phase: "move" | "drop" | "cancel";
  x: number;
  y: number;
}

export interface AppEventMap {
  "open-search": { kind?: string };
  /** The close-tab key found no tab, so it closes the window. */
  "close-window": Record<string, never>;
  "agent-locks-changed": { workspaceId: string; paths: string[] };
  /** Assistant settings that conversations inherit were saved, for one
   * project or, without a project, as the app's defaults. */
  "assistant-settings-changed": { workspaceId: string | null };
  /** The Claude plan notice was answered outside Settings (lib/claudePlanNotice). */
  "claude-plan-notice-changed": { claude_plan_notice: number };
  "projects-changed": { updated?: Workspace };
  "project-notes-changed": { workspaceId: string };
  /** A folder was added to the project, renamed, moved, or removed. */
  "project-folders-changed": { workspaceId: string };
  /** A Revision list decision or note was saved; every open copy applies it. */
  "revision-list-changed": { ledger: ProjectIssueLedger };
  "project-pins-changed": Record<string, never>;
  /** A review came back from Trash; an open list of reviews reloads. */
  "reviews-changed": Record<string, never>;
  /** A review collection came back from Trash; the open page lists it again. */
  "review-collection-restored": { id: string };
  /** Reveal a project destination tab inside an open workspace. */
  "workspace-destination": { workspaceId: string; tab: string };
  /** Open a project file at a location (from conversation file links). */
  "open-file": { workspaceId: string; location: FileLocation };
  "open-object": { workspaceId: string; object: OpenResearchObject };
  /** A conversation was added, renamed, moved, archived, or deleted. */
  "conversations-changed": Record<string, never>;
  /**
   * Add research objects to the conversation's sources. `whenReady` holds
   * them until the conversation can accept changes, for adds that follow an
   * import; without it an add made at the wrong moment is refused.
   */
  "context-add": {
    workspaceId: string;
    objects: OpenResearchObject[];
    whenReady?: boolean;
  };
  /** A project file is being dragged toward the conversation beside it. */
  "project-file-drag": ProjectFileDrag & { workspaceId: string };
}

type Listener<K extends keyof AppEventMap> = (payload: AppEventMap[K]) => void;

const listeners = new Map<keyof AppEventMap, Set<Listener<never>>>();

export const appEvents = {
  emit<K extends keyof AppEventMap>(event: K, payload: AppEventMap[K]) {
    const set = listeners.get(event) as Set<Listener<K>> | undefined;
    if (!set) return;
    for (const listener of [...set]) listener(payload);
  },
  on<K extends keyof AppEventMap>(event: K, listener: Listener<K>): () => void {
    let set = listeners.get(event) as Set<Listener<K>> | undefined;
    if (!set) {
      set = new Set();
      listeners.set(event, set as Set<Listener<never>>);
    }
    set.add(listener);
    return () => {
      set.delete(listener);
    };
  },
};
