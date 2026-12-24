/** Pure file-change and byte-selection projections; no transport or UI state. */
import type {
  Application,
  Checkpoint,
  DocumentSelection,
  DocumentView,
  ProjectRecord,
} from "./projectTypes";
export function changedPaths(checkpoint: Checkpoint): string[] {
  return [
    ...new Set([
      ...Object.keys(checkpoint.base),
      ...Object.keys(checkpoint.proposed),
    ]),
  ]
    .filter(
      (path) =>
        checkpoint.base[path]?.hash !== checkpoint.proposed[path]?.hash ||
        checkpoint.base[path]?.executable !==
          checkpoint.proposed[path]?.executable,
    )
    .sort();
}
/** The edit with the files it had accepted, for one that is finished. Accepting
 * moves an edit's base on, so a finished edit no longer differs from it. */
export function withAcceptedFiles(
  edit: ProjectRecord<Checkpoint>,
  applications: ProjectRecord<Application>[],
): ProjectRecord<Checkpoint> {
  if (edit.body.state !== "accepted" || changedPaths(edit.body).length)
    return edit;
  const base = { ...edit.body.base };
  const proposed = { ...edit.body.proposed };
  const seen = new Set<string>();
  // Newest first, so the first version of a file is its last one accepted.
  for (const { body } of applications) {
    if (body.checkpointId !== edit.id || body.state !== "applied") continue;
    for (const file of body.files) {
      const entry = (hash: string | null, executable: boolean) => ({
        path: file.path,
        hash,
        size: 0,
        status: "captured",
        executable,
      });
      if (!seen.has(file.path)) {
        seen.add(file.path);
        delete proposed[file.path];
        if (file.after)
          proposed[file.path] = entry(file.after, file.afterExecutable);
      }
      delete base[file.path];
      if (file.before)
        base[file.path] = entry(file.before, file.beforeExecutable);
    }
  }
  return { ...edit, body: { ...edit.body, base, proposed } };
}
/** DOM string offsets are UTF-16; stored locators are UTF-8 bytes. */
export function textSelection(
  text: string,
  start: number,
  end: number,
  view: DocumentView,
): DocumentSelection {
  const encoder = new TextEncoder();
  return {
    revisionId: view.revision.id,
    revisionHash: view.revision.contentHash,
    start: view.start + encoder.encode(text.slice(0, start)).length,
    end: view.start + encoder.encode(text.slice(0, end)).length,
    quote: text.slice(start, end),
    page: null,
    region: null,
  };
}
