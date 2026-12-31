// Discover once per open build sheet; explicit choices survive later detection.
import {
  useEffect,
  useState,
  useRef,
  type Dispatch,
  type SetStateAction,
} from "react";
import { executionClient } from "../../lib/workbench/executionClient";
import type { DetectedToolchain } from "../../lib/workbench/toolchains";
import type { BuildConfig } from "../../lib/studioClient";
import { couldnt } from "../../lib/workbenchError";
import { Button, Fold, Spinner, TextField } from "../../ui";

export default function ManuscriptTexTools({
  workspaceId,
  config,
  setConfig,
  saved,
}: {
  workspaceId: string;
  config: BuildConfig;
  setConfig: Dispatch<SetStateAction<BuildConfig>>;
  saved: boolean;
}) {
  const savedChoice = useRef(saved);
  savedChoice.current = saved;
  const [tools, setTools] = useState<DetectedToolchain[]>([]);
  /** What was found; null while looking. */
  const [status, setStatus] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let live = true;
    setStatus(null);
    void executionClient
      .detectToolchains(workspaceId)
      .then((report) => {
        if (!live) return;
        const found = report.tools.filter((t) => t.adapter === "latex");
        setTools(found);
        setStatus(
          found.length
            ? "Installed TeX tools"
            : "No TeX installation found. Install TeX or enter its executable path below, then detect again.",
        );
        if (!savedChoice.current)
          setConfig((current) => {
            if (
              current.executable ||
              current.advancedArgv ||
              current.engine !== config.engine
            )
              return current;
            const matching =
              found.find((t) => engineName(t.path) === current.engine) ??
              (attempt === 0 && current.engine === "latexmk"
                ? found[0]
                : undefined);
            return matching
              ? {
                  ...current,
                  engine: engineName(matching.path) ?? current.engine,
                  executable: matching.path,
                }
              : current;
          });
      })
      .catch((error) => {
        if (live) setStatus(couldnt("look for TeX", error));
      });
    return () => {
      live = false;
    };
  }, [workspaceId, attempt]);
  const matching = tools.filter((t) => engineName(t.path) === config.engine);
  const current = matching.find((t) => t.path === config.executable);
  return (
    <div className="space-y-2">
      {current || status ? (
        <p className="text-ui-meta text-ink-muted" role="status">
          {current
            ? `${config.engine} detected · ${current.version ?? "Ready"}`
            : status}
        </p>
      ) : (
        <Spinner inline label="Looking for TeX…" />
      )}
      {tools.length > 0 &&
        config.engine !== "latexmk" &&
        !tools.some((t) => engineName(t.path) === "latexmk") && (
          <p className="text-ui-meta text-ink-muted">
            latexmk isn’t installed, so a build runs {config.engine} once and
            leaves citations as “?”.
          </p>
        )}
      <Fold title="TeX installation">
        {matching.map((tool) => (
          <Button
            size="sm"
            variant="quiet"
            key={tool.path}
            onClick={() => setConfig((c) => ({ ...c, executable: tool.path }))}
          >
            Use {tool.path}
            {tool.version ? ` (${tool.version})` : ""}
          </Button>
        ))}
        <TextField
          label="TeX executable path (optional)"
          value={config.executable ?? ""}
          onChange={(e) =>
            setConfig((c) => ({ ...c, executable: e.target.value || null }))
          }
        />
        <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>
          Detect TeX again
        </Button>
      </Fold>
    </div>
  );
}

function engineName(path: string) {
  return path
    .replaceAll("\\", "/")
    .split("/")
    .pop()
    ?.replace(/\.exe$/i, "")
    .toLowerCase();
}
