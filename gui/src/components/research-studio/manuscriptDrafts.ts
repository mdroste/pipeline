import {
  legacyManuscriptPaths,
  legacyManuscriptDraft,
} from "../../lib/manuscriptDraftStorage";
// A build includes drafts retained when switching files, in this working copy
// only. Each save uses its original hash; conflicts stop before compilation.
import { studioClient } from "../../lib/studioClient";
import {
  projectFileScope,
  readFileDraft,
  writeFileDraft,
  listFileDraftPaths,
} from "../../lib/sharedFileDrafts";
import { isFileMissing } from "../file-workspace/draftOfMissingFile";

export const LATEX_SOURCE = /\.(tex|bib|sty|cls|bst)$/i;
const MANUSCRIPT_SOURCE = /\.(tex|bib|sty|cls|bst|typ|qmd|rmd|md|markdown)$/i;
/** Typst and Quarto documents can include any file. A TeX build reads no
 * Markdown, so an unsaved draft of someone's notes must not stop it. */
const readsAnyFile = (engine?: string) =>
  !engine || ["typst", "quarto"].includes(engine);

/** Files this engine may read whose drafts are still unsaved. These are above
 * all scripts: a build can run one, and saving it half edited would change the
 * results, so the researcher is told instead. */
export function draftsLeftOutOfBuild(
  workspaceId: string,
  checkpoint: string,
  engine: string,
) {
  try {
    return listFileDraftPaths(projectFileScope(workspaceId, checkpoint))
      .filter((path) => readsAnyFile(engine) || LATEX_SOURCE.test(path))
      .sort();
  } catch {
    return [];
  }
}

/** Says which files have unsaved changes that the build will not include. */
export function leftOutOfBuildNote(paths: string[]) {
  const named = paths.slice(0, 3);
  if (paths.length > 3) named.push(`${paths.length - 3} more`);
  const last = named.pop();
  return named.length
    ? `${named.join(", ")} and ${last} have unsaved changes. The build uses the files as last saved.`
    : `${last} has unsaved changes. The build uses the file as last saved.`;
}

/** The draft of a file that is gone can't be saved here, but the file menu still
 * lists it, so the error says where it can be kept or dropped. */
async function saveKeptDraft(
  workspaceId: string,
  checkpointId: string | null,
  path: string,
  expectedHash: string,
  content: string,
): Promise<{ hash: string }> {
  try {
    return await studioClient.mutate(workspaceId, {
      action: "saveText",
      checkpointId,
      path,
      expectedHash,
      content,
    });
  } catch (cause) {
    if (!isFileMissing(cause)) throw cause;
    throw new Error(
      `${path} was moved or deleted, and it still has an unsaved draft. Choose it in the file menu to save the draft as a new file or discard it, then build again.`,
    );
  }
}

/** `engine` limits this to the sources that engine reads. */
export async function saveRetainedManuscriptDrafts(
  workspaceId: string,
  checkpoint: string,
  currentPath?: string,
  engine?: string,
) {
  const scope = projectFileScope(workspaceId, checkpoint);
  const sources = readsAnyFile(engine) ? MANUSCRIPT_SOURCE : LATEX_SOURCE;
  const sharedPaths = listFileDraftPaths(scope);
  // Resolve old duplicate buffers before writing any shared file.
  for (const path of sharedPaths) {
    const retained = legacyManuscriptDraft(workspaceId, checkpoint, path);
    const legacy = retained.value;
    if (legacy && legacy.draft !== readFileDraft(scope, path)?.draft)
      throw new Error(
        "An earlier manuscript draft differs from the shared draft. Open that file in Write and resolve the recovered draft before building.",
      );
    if (legacy) retained.remove();
  }
  for (const path of sharedPaths) {
    if (path === currentPath || !sources.test(path)) continue;
    const value = readFileDraft(scope, path);
    if (!value)
      throw new Error(
        "Couldn’t read a saved draft. Open that file before building.",
      );
    const result = await saveKeptDraft(
      workspaceId,
      checkpoint || null,
      path,
      value.file.hash,
      value.draft,
    );
    const latest = readFileDraft(scope, path);
    writeFileDraft(scope, {
      file: { ...value.file, text: value.draft, hash: result.hash },
      draft: latest?.draft ?? value.draft,
    });
    if (latest && latest.draft !== value.draft)
      throw new Error(
        "A file was edited while preparing the build. Review and build again.",
      );
  }
  for (const path of legacyManuscriptPaths(workspaceId, checkpoint).sort()) {
    const retained = legacyManuscriptDraft(workspaceId, checkpoint, path);
    if (!retained.raw || !retained.value) continue;
    const value = retained.value;
    if (value.file?.path === currentPath) continue;
    if (readFileDraft(scope, value.file?.path))
      throw new Error(
        "An earlier manuscript draft differs from the shared draft. Open that file in Write and resolve the recovered draft before building.",
      );
    if (
      typeof value.draft !== "string" ||
      typeof value.file?.hash !== "string" ||
      value.file.checkpointId !== (checkpoint || null) ||
      path !== value.file.path
    )
      throw new Error(
        "Couldn’t read a saved draft. Open that file before building.",
      );
    if (value.draft !== value.file.content) {
      const result = await saveKeptDraft(
        workspaceId,
        value.file.checkpointId,
        value.file.path,
        value.file.hash,
        value.draft,
      );
      writeFileDraft(scope, {
        file: { path: value.file.path, hash: result.hash, text: value.draft },
        draft: value.draft,
      });
    }
    retained.removeUnchanged();
  }
}
