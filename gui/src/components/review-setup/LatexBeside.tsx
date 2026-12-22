// Offers the LaTeX that sits beside a chosen PDF under the same name, for a
// workflow that edits prose: text read from a PDF loses its commands and can
// split words, and the LaTeX has neither problem.
import { useEffect, useState } from "react";
import type { PrimaryInputSelection } from "../../lib/workflowTypes";
import Button from "../../ui/Button";
import { useReviewSetupEnvironment } from "../reviewSetupEnvironment";

const parts = (path: string) => {
  const at = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return { folder: path.slice(0, at + 1), name: path.slice(at + 1) };
};

export default function LatexBeside({
  path,
  onUse,
  disabled,
}: {
  /** The chosen PDF. */
  path: string;
  onUse: (selection: PrimaryInputSelection) => void;
  disabled: boolean;
}) {
  const environment = useReviewSetupEnvironment();
  const [found, setFound] = useState<{ pdf: string; tex: string } | null>(null);
  useEffect(() => {
    let live = true;
    const { folder, name } = parts(path);
    const wanted = name.replace(/\.pdf$/i, ".tex").toLowerCase();
    if (folder)
      environment.inputFiles(folder).then(
        (files) => {
          const tex = files.find(
            (file) => parts(file).name.toLowerCase() === wanted,
          );
          if (live && tex) setFound({ pdf: path, tex });
        },
        // Without a look at the folder there is nothing to offer.
        () => {},
      );
    return () => {
      live = false;
    };
  }, [path, environment]);
  if (found?.pdf !== path) return null;
  return (
    <Button
      size="sm"
      className="mt-3"
      disabled={disabled}
      onClick={() =>
        onUse({
          paths: [found.tex],
          interpretation: "document",
          selectionKind: "file",
        })
      }
    >
      Use {parts(found.tex).name} instead
    </Button>
  );
}
