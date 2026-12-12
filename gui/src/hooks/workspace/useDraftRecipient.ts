import { useCallback, useRef, useState } from "react";
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "../../lib/optionalPreference";
import type { DraftRecipient } from "../../lib/workspaceSessionState";
import type { WorkbenchSession } from "../../lib/workbench/sessionTypes";

// The saved draft owns its address. Keep the same information beside the
// temporary recovery text for a quit or refusal before the autosave lands.
const key = (id: string) => `pipeline.pendingRecipient.${id}`;

function restored(session: WorkbenchSession): DraftRecipient | null {
  let value = session.draft ? session.overrides.draftRecipient : null;
  if (readOptionalPreference(`pipeline.pendingDraft.${session.id}`) !== null) {
    const pending = readOptionalPreference(key(session.id));
    if (pending !== null) {
      try {
        value = JSON.parse(pending);
      } catch {
        return { to: "second", expected: null };
      }
    }
  }
  if (!value) return null;
  const address = value as DraftRecipient;
  return address.to === "both" || address.to === "second"
    ? address
    : { to: "second", expected: null };
}

export default function useDraftRecipient(session: WorkbenchSession | null) {
  const addresses = useRef(new Map<string, DraftRecipient | null>());
  const [, render] = useState(0);
  if (session && !addresses.current.has(session.id))
    addresses.current.set(session.id, restored(session));
  const read = useCallback(
    (id: string) => addresses.current.get(id) ?? null,
    [],
  );
  const change = useCallback(
    (id: string, next: DraftRecipient | null, previous?: DraftRecipient) => {
      // A late acknowledgement must not clear a new address.
      if (previous && previous !== read(id)) return;
      addresses.current.set(id, next);
      writeOptionalPreference(key(id), next ? JSON.stringify(next) : null);
      render((revision) => revision + 1);
    },
    [read],
  );
  return { address: session && read(session.id), read, change };
}

export type DraftDestination = ReturnType<typeof useDraftRecipient>;
