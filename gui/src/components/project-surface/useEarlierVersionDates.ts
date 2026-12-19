// When each earlier version of a document was saved, read from its record, so
// a version no longer listed with its document is named by its date instead
// of a fragment of its identifier. A version that cannot be read stays
// unnamed rather than failing the page.
import { useEffect, useState } from "react";
import { projectClient } from "../../lib/projectClient";

export function useEarlierVersionDates(
  workspaceId: string,
  revisionIds: string[],
): Record<string, string> {
  const [dates, setDates] = useState<Record<string, string>>({});
  const key = revisionIds.join("\n");
  useEffect(() => {
    let live = true;
    for (const id of revisionIds)
      void Promise.resolve()
        .then(() => projectClient.read(workspaceId, id))
        .then((view) => {
          const at = view?.revision?.capturedAt;
          if (live && at) setDates((old) => ({ ...old, [id]: at }));
        })
        .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [workspaceId, key]);
  return dates;
}
