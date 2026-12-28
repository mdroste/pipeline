// Notice when open files change on disk. Polling, because researchers keep
// projects in sync folders and on network volumes, where system file events
// are least reliable. It stops while Files is hidden.
import { useEffect, useRef, type RefObject } from "react";
import type { FileAdapter } from "../../lib/fileWorkspaceClient";
import { CHANGED_ON_DISK, isDirty, type Buffer } from "./useFileBuffers";

import { MISSING_FILE, MISSING_WITH_DRAFT } from "./draftOfMissingFile";
import { pollFiles, pollPage } from "./filePolling";
/** A clean buffer still showing text older than the disk; it must reload. */
const outdated = (buffer: Buffer) => buffer.stale === true && !isDirty(buffer);

export default function useFileChanges({
  activePath,
  adapter,
  root,
  latest,
  load,
  update,
  release,
}: {
  activePath?: string;
  adapter: FileAdapter;
  root: RefObject<HTMLElement | null>;
  latest: RefObject<Record<string, Buffer>>;
  load: (
    path: string,
    reload?: boolean,
    preview?: Buffer["file"],
  ) => Promise<void>;
  update: (path: string, change: (buffer: Buffer) => Buffer) => void;
  release: (file: Buffer["file"] | undefined) => void;
}) {
  const running = useRef(false);
  const cursor = useRef(0);
  const priority = useRef(activePath);
  priority.current = activePath;
  useEffect(() => {
    let live = true;
    const stat = adapter.stat;
    if (!stat) return;
    const check = async (readStamps: NonNullable<FileAdapter["stat"]>) => {
      const element = root.current;
      if (
        running.current ||
        document.visibilityState === "hidden" ||
        !element ||
        element.closest("[hidden]")
      )
        return;
      // A draft restored after its file went has no stamp, but the file can
      // still come back.
      const open = Object.values(latest.current).filter(
        (b) => b.file.stamp || b.missing,
      );
      if (!open.length) return;
      running.current = true;
      try {
        const stamps = await readStamps(
          pollPage(
            open.map((b) => b.file.path),
            cursor,
            priority.current,
          ),
        );
        if (!live) return;
        const changed = stamps.filter(({ path, stamp, unavailable }) => {
          const buffer = latest.current[path];
          return (
            buffer &&
            (unavailable ||
              buffer.missing ||
              outdated(buffer) ||
              stamp !== buffer.file.stamp ||
              /^This file (is temporarily unavailable|could not be read consistently)/.test(
                buffer.status ?? "",
              ))
          );
        });
        if (!changed.length) return;
        // Sync clients often replace a file in several steps. Let the burst settle.
        await new Promise((resolve) => setTimeout(resolve, 150));
        if (!live) return;
        const settled = await stat(changed.map((item) => item.path));
        for (const { path, stamp, unavailable } of settled) {
          try {
            if (!live) return;
            const buffer = latest.current[path];
            if (!buffer) continue;
            if (unavailable) {
              update(path, (old) => ({
                ...old,
                status:
                  "This file is temporarily unavailable. Make cloud files available offline; your open text is preserved.",
              }));
              continue;
            }
            const first = stamps.find((item) => item.path === path);
            if (!first || first.unavailable || first.stamp !== stamp) continue;
            if (stamp === null) {
              if (!buffer.missing)
                update(path, (old) => ({
                  ...old,
                  missing: true,
                  status: isDirty(old) ? MISSING_WITH_DRAFT : MISSING_FILE,
                }));
              continue;
            }
            // A file that returns can bring back the stamp it left with.
            if (
              buffer.file.stamp === stamp &&
              !buffer.missing &&
              !outdated(buffer)
            ) {
              if (
                /^This file (is temporarily unavailable|could not be read consistently)/.test(
                  buffer.status ?? "",
                )
              )
                update(path, (old) => ({ ...old, status: "" }));
              continue;
            }
            const current = await adapter.read(path);
            if (!live) {
              release(current);
              return;
            }
            // Typing can land during that read, so decide from the buffer as it
            // is now. Whatever the disk holds, a draft stays.
            const now = latest.current[path];
            if (!now) {
              release(current);
              continue;
            }
            // Our own save, or a touch that left the bytes alone.
            if (current.hash === now.file.hash) {
              release(now.file);
              update(path, (old) => ({
                ...old,
                file: current,
                missing: false,
                stale: false,
                status: old.missing ? "" : old.status,
              }));
            } else if (isDirty(now)) {
              release(current);
              update(path, (old) => ({
                ...old,
                missing: false,
                // The base keeps the draft's starting text; only the stamp
                // moves on, so this change is not reported again.
                file: { ...old.file, stamp: current.stamp },
                stale: true,
                status: CHANGED_ON_DISK,
              }));
            } else {
              await load(path, true, current);
            }
          } catch {
            if (live && latest.current[path])
              update(path, (old) => ({
                ...old,
                status:
                  "This file could not be read consistently. Your open text is preserved; Pipeline will retry.",
              }));
          }
        }
      } catch {
        /* The next check retries; saving still detects any conflict. */
      } finally {
        running.current = false;
      }
    };
    const stop = pollFiles(adapter, check);
    const focus = () => void check(stat);
    window.addEventListener("focus", focus);
    return () => {
      live = false;
      stop();
      window.removeEventListener("focus", focus);
    };
  }, [adapter, root, latest, load, update, release]);
}
