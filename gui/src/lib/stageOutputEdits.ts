import { projectClient } from "./projectClient";
import { studioClient, type EditorFile } from "./studioClient";
import { workbenchErrorMessage } from "./workbenchError";

export async function stageOutputEdits(
  ws: string,
  objective: string,
  changes: { source: EditorFile; content: string }[],
) {
  if (!changes.length) throw new Error("Choose at least one output.");
  const paths = changes.map((change) => change.source.path);
  const verify = async (checkpoint: string | null) => {
    for (const { source } of changes) {
      if (
        (await studioClient.editor(ws, source.path, checkpoint)).hash !==
        source.hash
      )
        throw new Error(
          source.path + " changed after this was prepared. Try again.",
        );
    }
  };
  await verify(null);
  const task = await projectClient.mutate(ws, {
    action: "createTask",
    objective,
    anchorId: null,
    expectedOutputs: paths,
    expectedChecks: [],
  });
  const copy = await projectClient.mutate(ws, {
    action: "checkpoint",
    taskId: task.id,
    paths,
    backend: "copy",
  });
  try {
    await verify(copy.id);
    for (const { source, content } of changes) {
      await studioClient.mutate(ws, {
        action: "saveText",
        checkpointId: copy.id,
        path: source.path,
        expectedHash: source.hash,
        content,
      });
    }
    await projectClient.mutate(ws, {
      action: "captureChanges",
      checkpointId: copy.id,
    });
  } catch (error) {
    throw new Error(
      "The private copy is in Edits. No working files were changed. " +
        workbenchErrorMessage(error),
    );
  }
  return copy.id;
}
