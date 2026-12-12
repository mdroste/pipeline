import { useState } from "react";
import type { FileAdapter } from "../../lib/fileWorkspaceClient";
import type { FileLocation } from "../../lib/fileLinks";
import {
  manuscriptPath,
  suggestedRoot,
  type ReferencePosition,
} from "../../lib/manuscriptReferences";
import { isDirty, type Buffer } from "./useFileBuffers";
import type { ReferenceNavigation } from "./useReferenceNavigation";

export type FileVisit = FileLocation &
  Partial<ReferencePosition> & {
    group?: number;
    focusEditor?: boolean;
  };

/** File tabs use their normal history, including the pane a jump left.
 * Reads for a preview never open tabs or keep a native stream alive. */
export function useFileReferences(
  adapter: FileAdapter,
  paths: string[],
  buffers: Record<string, Buffer>,
  open: (target: FileVisit, group: number, origin: FileVisit) => Promise<void>,
  failed: (path: string, cause: unknown) => void,
  back?: () => void,
) {
  const [roots, setRoots] = useState(new Map<string, string>());
  return (buffer: Buffer, group: number): ReferenceNavigation | undefined => {
    const { file } = buffer;
    if (!manuscriptPath.test(file.path)) return;
    const candidates = [...new Set([...paths, ...Object.keys(buffers)])];
    const root =
      roots.get(file.path) ??
      suggestedRoot(file.path, candidates, buffer.draft);
    return {
      path: file.path,
      paths: candidates,
      draft: isDirty(buffer),
      partial: file.truncated || file.approximateText,
      scope: adapter.id,
      root,
      setRoot: (path) => setRoots((old) => new Map(old).set(file.path, path)),
      back,
      read: async (path) => {
        const cached = buffers[path];
        if (cached)
          return {
            text: cached.draft,
            draft: isDirty(cached),
            partial: cached.file.truncated || cached.file.approximateText,
          };
        const preview = await adapter.read(path);
        if (preview.streamToken) adapter.release?.(preview.streamToken);
        if (preview.text === null) throw new Error("Source unavailable");
        return {
          text: preview.text,
          partial: preview.truncated || preview.approximateText,
        };
      },
      jump: (target, origin) => {
        setRoots((old) =>
          new Map(old).set(origin.path, root).set(target.path, root),
        );
        void open({ ...target, focusEditor: true, group }, group, {
          ...origin,
          focusEditor: true,
          group,
        }).catch((cause) => failed(target.path, cause));
      },
    };
  };
}
