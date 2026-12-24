/** Where a workflow's unsaved edits wait out a crash. A copy lasts until the
 *  edits are saved or the researcher chooses to throw them away. */
export const workflowDraftKey = (profile: string) =>
  `pipeline.workflowDraft.${profile}`;

export function forgetWorkflowDraft(profile: string) {
  try {
    window.localStorage.removeItem(workflowDraftKey(profile));
  } catch {
    // Unavailable storage holds nothing that could be offered back.
  }
}
