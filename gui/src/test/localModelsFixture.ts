import type { LocalOverview } from "../lib/localModels";

/** A computer with room, Pipeline's engine not set up, and nothing found. */
export function localOverview(
  patch: Partial<LocalOverview> = {},
): LocalOverview {
  return {
    sources: [],
    downloads: [],
    token: false,
    engine: {
      supported: true,
      installed: false,
      downloadBytes: 17_906_617,
      received: null,
      loaded: null,
      interrupted: null,
      room: 8e9,
      most: 40e9,
    },
    ...patch,
  };
}
