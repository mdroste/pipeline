// A report shares its run's file labels with every evidence link inside it, so
// a citation of a saved response reads "Methods reviewer, line 12" rather than
// its storage path. Outside a report the map is empty and links fall back to
// the file's own name.
import { createContext, useContext } from "react";
import type { ArtifactLabels } from "./evidenceLabel";

const EMPTY: ArtifactLabels = new Map();

export const ArtifactLabelsContext = createContext<ArtifactLabels>(EMPTY);

export function useArtifactLabels(): ArtifactLabels {
  return useContext(ArtifactLabelsContext);
}
