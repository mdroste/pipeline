// First-run guided setup: a device-local record of whether the researcher has
// seen the Welcome card and closed the Get started sheet.

export const GET_STARTED_KEY = "pipeline.ui.getStarted.v1";

export interface GetStartedRecord {
  version: 1;
  /** When the sheet was last closed; null while it has never been closed. */
  dismissedAt: string | null;
  /**
   * The guide step to reopen at: 0 Connect a model, 1 You're ready. Records
   * from the earlier four-step guide may hold 2 or 3; the guide reopens
   * those at its last step.
   */
  step?: number;
  pendingSettings?: boolean;
  /** The guide opened by itself, on a first launch. */
  offered?: boolean;
  /** The Welcome card was answered: continued or closed. */
  welcomed?: boolean;
  /**
   * The Claude plan notice was put in front of the researcher once, on the
   * Welcome card or by itself after an update. Later it waits in the guide
   * and Settings.
   */
  planNoticeOffered?: boolean;
}

export type GetStartedView =
  "welcome" | "setup" | "example" | "project-example";

const EMPTY: GetStartedRecord = {
  version: 1,
  dismissedAt: null,
};

export function parseGetStarted(raw: string | null): GetStartedRecord | null {
  if (raw === null) return null;
  try {
    const value: unknown = JSON.parse(raw);
    if (!value || typeof value !== "object" || Array.isArray(value))
      return { ...EMPTY };
    const record = value as Record<string, unknown>;
    return {
      version: 1,
      ...(typeof record.step === "number" &&
      record.step >= 0 &&
      record.step <= 3
        ? { step: record.step }
        : {}),
      ...(record.offered === true ? { offered: true } : {}),
      ...(record.welcomed === true ? { welcomed: true } : {}),
      ...(record.planNoticeOffered === true ? { planNoticeOffered: true } : {}),
      ...(typeof record.pendingSettings === "boolean"
        ? { pendingSettings: record.pendingSettings }
        : {}),
      dismissedAt:
        typeof record.dismissedAt === "string" && record.dismissedAt
          ? record.dismissedAt
          : null,
    };
  } catch {
    // A corrupt record still means the sheet was seen before.
    return { ...EMPTY };
  }
}

export function readGetStarted(
  storage: Pick<Storage, "getItem"> = localStorage,
): GetStartedRecord | null {
  try {
    return parseGetStarted(storage.getItem(GET_STARTED_KEY));
  } catch {
    return null;
  }
}

/** Best effort: a failed write only means the sheet may be offered again. */
export function saveGetStarted(
  patch: Partial<Omit<GetStartedRecord, "version">>,
  storage: Pick<Storage, "getItem" | "setItem"> = localStorage,
): GetStartedRecord {
  const next: GetStartedRecord = {
    ...(readGetStarted(storage) ?? EMPTY),
    ...patch,
    version: 1,
  };
  try {
    storage.setItem(GET_STARTED_KEY, JSON.stringify(next));
  } catch {
    /* Read-only storage. */
  }
  return next;
}

/**
 * Whether this device already has Pipeline interface state, which means the
 * app ran here before this sheet existed. Upgrades then reach the sheet from
 * Home or Settings instead of having it open over their work.
 */
export function hasPriorPipelineState(
  storage: Pick<Storage, "length" | "key">,
): boolean {
  for (let index = 0; index < storage.length; index += 1) {
    const key = storage.key(index);
    if (key?.startsWith("pipeline.") && key !== GET_STARTED_KEY) return true;
  }
  return false;
}

/**
 * Offer the sheet on a first launch, and again on later ones until it has been
 * closed. Opening it from Home or Settings is not an offer, so it never opens
 * by itself over the work of someone who already uses Pipeline.
 */
export function shouldOfferGetStarted(
  storage: Pick<Storage, "getItem" | "length" | "key"> = localStorage,
): boolean {
  try {
    const record = readGetStarted(storage);
    if (record?.dismissedAt) return false;
    return !!record?.offered || !hasPriorPipelineState(storage);
  } catch {
    return false;
  }
}

/** What a first launch opens: the Welcome card once, then the guide. */
export function firstRunView(
  storage: Pick<Storage, "getItem" | "length" | "key"> = localStorage,
): GetStartedView | null {
  if (!shouldOfferGetStarted(storage)) return null;
  return readGetStarted(storage)?.welcomed ? "setup" : "welcome";
}

// Open requests from Home and Settings. Requests carry no state of their own,
// so a closed or unmounted host never leaves a sheet pending.
const listeners = new Set<(view: GetStartedView) => void>();

export function openGetStarted(view: GetStartedView = "setup") {
  for (const listener of [...listeners]) listener(view);
}

export function onGetStartedRequest(
  listener: (view: GetStartedView) => void,
): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
