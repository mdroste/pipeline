import type { ProjectFolder } from "../projectFolders";
import type { ProjectHome, ProjectRecord } from "../projectTypes";

const revision = ({ id, revision, updatedAt }: ProjectRecord<unknown>) => [
  id,
  revision,
  updatedAt,
];

/** The scanner reads the folder and paper selection. A check writes a new
 * inventory even for an identical tree. Keep coverage and errors, omit its clock. */
export function projectMapStamp(
  {
    inventory,
    settings,
    papers,
    workingCopyStatus,
    workingCopyChanged,
  }: ProjectHome,
  folders: ProjectFolder[] = [],
): string {
  const { primaryDocumentId, ignoredPaths, outputSources } = settings.body;
  const body = inventory?.body;
  return JSON.stringify([
    primaryDocumentId,
    ignoredPaths,
    outputSources,
    papers,
    workingCopyStatus,
    workingCopyChanged,
    body && [body.rootIdentity, body.files, body.warnings, body.complete],
    folders
      .filter((folder) => !folder.main)
      .map((folder) => [folder.name, folder.root, folder.filesStamp]),
  ]);
}

/** A note or context edit updates the home view directly. The dependent
 * status readers need neither the text nor its history. */
export function projectSignalsStamp(
  home: ProjectHome,
  folder = projectMapStamp(home),
): string {
  return (
    folder +
    "\n" +
    JSON.stringify([
      revision(home.settings),
      home.tasks.map(revision),
      home.anchors.map(revision),
      home.changes.map(revision),
      home.applications.map(revision),
      home.checks?.map(revision),
      home.executions,
      home.ledger,
      home.fileAcceptance,
    ])
  );
}
