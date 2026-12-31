// The Build sheet: what to build, and the approval to run it. Saved settings
// lead with the run step, because a build is run far more often than set up.
import ManuscriptTexTools from "./ManuscriptTexTools";
import type { Dispatch, SetStateAction } from "react";
import { Button, Checkbox, Fold, Notice, TextField } from "../../ui";
import {
  studioClient,
  type BuildConfig,
  type BuildRecord,
} from "../../lib/studioClient";
import { parseArgvText } from "../../lib/argvText";
import type { ProjectRecord } from "../../lib/projectClient";
import type { ExecutionProfile } from "../../lib/workbench/executionTypes";
import { Select, lines } from "./shared";
import ManuscriptBuildReview from "./ManuscriptBuildReview";
import { leftOutOfBuildNote } from "./manuscriptDrafts";

export const initialBuild: BuildConfig = {
  name: "Manuscript build",
  checkpointId: null,
  directory: ".",
  rootDocument: "main.tex",
  expectedPdf: "main.pdf",
  engine: "latexmk",
  automaticDependencies: true,
  executable: null,
  timeoutSeconds: 120,
  inputs: ["main.tex"],
  advancedArgv: null,
};
/** Packages that pdfLaTeX stops at. */
const NEEDS_XELATEX =
  /^[^%\n]*\\(?:usepackage|RequirePackage)\s*(?:\[[^\]]*\])?\s*\{[^}]*\b(?:fontspec|unicode-math)\b/m;
/** Start with the root only; the backend discovers dependencies before each build. */
export function suggestBuild(path: string, source = ""): BuildConfig {
  const slash = path.lastIndexOf("/");
  const directory = slash < 0 ? "." : path.slice(0, slash);
  const prefix = slash < 0 ? "" : `${directory}/`;
  const rootDocument = path.slice(prefix.length);
  const expectedPdf = rootDocument.replace(/\.[^.]*$/, "") + ".pdf";
  return {
    ...initialBuild,
    ...(/\.typ$/i.test(path)
      ? { engine: "typst", automaticDependencies: false }
      : /\.(qmd|rmd)$/i.test(path)
        ? { engine: "quarto", automaticDependencies: false }
        : NEEDS_XELATEX.test(source)
          ? { engine: "xelatex" }
          : {}),
    directory,
    rootDocument,
    expectedPdf,
    inputs: [rootDocument],
  };
}

export default function ManuscriptBuildSheet({
  documentId,
  workspaceId,
  busy,
  run,
  configs,
  configId,
  setConfigId,
  config,
  setConfig,
  advanced,
  setAdvanced,
  workingCopies,
  profile,
  onSaved,
  onQueued,
  readyToBuild,
  leftOut,
}: {
  readyToBuild: boolean;
  /** Files whose unsaved changes the build will not include. */
  leftOut: string[];
  documentId?: string | null;
  workspaceId: string;
  busy: boolean;
  run: (work: () => Promise<unknown>) => Promise<void>;
  configs: ProjectRecord<BuildRecord>[];
  configId: string;
  setConfigId: (id: string) => void;
  config: BuildConfig;
  setConfig: Dispatch<SetStateAction<BuildConfig>>;
  advanced: string;
  setAdvanced: (value: string) => void;
  workingCopies: { value: string; label: string }[];
  profile: ExecutionProfile | null;
  onSaved: () => Promise<void>;
  onQueued: () => void;
}) {
  const chosen = configs.find((r) => r.id === configId);
  const tex = !["typst", "quarto"].includes(config.engine);
  const settings = (
    <>
      <div className="grid grid-cols-2 gap-3">
        <TextField
          label={tex ? "Root TeX document" : "Root document"}
          value={config.rootDocument}
          onChange={(e) =>
            setConfig((c) => ({ ...c, rootDocument: e.target.value }))
          }
        />
        <Select
          label="Engine"
          value={config.engine}
          onChange={(engine) =>
            setConfig((c) => ({
              ...c,
              engine,
              executable: null,
              automaticDependencies: ["quarto", "typst"].includes(engine)
                ? false
                : c.automaticDependencies,
            }))
          }
          options={[
            "pdflatex",
            "xelatex",
            "lualatex",
            "latexmk",
            "quarto",
            "typst",
          ].map((v) => ({
            value: v,
            label: v,
          }))}
        />
      </div>
      {tex && (
        <>
          <ManuscriptTexTools
            workspaceId={workspaceId}
            config={config}
            setConfig={setConfig}
            saved={Boolean(chosen)}
          />
          <Checkbox
            label="Track dependencies automatically"
            checked={config.automaticDependencies ?? false}
            onChange={(checked) =>
              setConfig((c) => ({ ...c, automaticDependencies: checked }))
            }
          />
        </>
      )}
      <p className="text-ui-meta text-ink-muted">
        {config.automaticDependencies
          ? "Sources, bibliographies, and figures are tracked before each build."
          : "List every file used by this manuscript in More build settings."}
      </p>
      {config.engine === "typst" && (
        <p className="text-ui-meta text-ink-muted">
          Typst uses installed fonts and its package cache. The compiler can
          fetch packages referenced by the source.
        </p>
      )}
      <Fold title="More build settings">
        <TextField
          label="Additional inputs (one per line, relative to build directory)"
          multiline
          rows={3}
          value={config.inputs.join("\n")}
          onChange={(e) =>
            setConfig((c) => ({ ...c, inputs: e.target.value.split("\n") }))
          }
        />
        {configs.length > 0 && (
          <Select
            label="Saved configuration"
            value={configId}
            onChange={(id) => {
              setConfigId(id);
              const found = configs.find((c) => c.id === id);
              const selected = found?.body.config ?? initialBuild;
              setConfig(documentId ? { ...selected, documentId } : selected);
              setAdvanced(
                found?.body.config.advancedArgv
                  ? JSON.stringify(found.body.config.advancedArgv, null, 2)
                  : "",
              );
            }}
            placeholder="New build configuration"
            options={configs.map((c) => ({
              value: c.id,
              label: c.body.config.name,
            }))}
          />
        )}
        <TextField
          label="Build name"
          value={config.name}
          onChange={(e) => setConfig((c) => ({ ...c, name: e.target.value }))}
        />
        {workingCopies.length > 0 && (
          <Select
            label="Build in"
            value={config.checkpointId ?? ""}
            onChange={(checkpointId) =>
              setConfig((c) => ({ ...c, checkpointId: checkpointId || null }))
            }
            placeholder="Project working copy"
            options={workingCopies}
          />
        )}
        <div className="grid grid-cols-2 gap-3">
          <TextField
            label="Working directory (relative)"
            value={config.directory}
            onChange={(e) =>
              setConfig((c) => ({ ...c, directory: e.target.value }))
            }
          />
          <TextField
            label="Expected PDF"
            value={config.expectedPdf}
            onChange={(e) =>
              setConfig((c) => ({ ...c, expectedPdf: e.target.value }))
            }
          />
        </div>
        <TextField
          label="Timeout (seconds)"
          type="number"
          min={1}
          max={7200}
          value={config.timeoutSeconds}
          onChange={(e) =>
            setConfig((c) => ({
              ...c,
              timeoutSeconds: Number(e.target.value),
            }))
          }
        />
        <TextField
          label="Command arguments as JSON (optional)"
          multiline
          rows={3}
          value={advanced}
          onChange={(e) => setAdvanced(e.target.value)}
        />
      </Fold>
      <Button
        disabled={busy}
        onClick={() =>
          void run(async () => {
            const saved = await studioClient.mutate(workspaceId, {
              action: "saveBuild",
              id: configId || null,
              expectedRevision: chosen?.revision ?? 0,
              config: {
                ...config,
                ...(documentId ? { documentId } : {}),
                inputs: lines(config.inputs.join("\n")),
                advancedArgv: advanced.trim() ? parseArgvText(advanced) : null,
              },
            });
            setConfigId(saved.id);
            setConfig(saved.body.config);
            setAdvanced(
              saved.body.config.advancedArgv
                ? JSON.stringify(saved.body.config.advancedArgv, null, 2)
                : "",
            );
            await onSaved();
          })
        }
      >
        Save build settings
      </Button>
    </>
  );
  return (
    <div className="manuscript-sheet">
      {profile ? (
        <>
          <p className="text-ui-meta text-ink-muted">
            {config.engine} · {config.rootDocument}
          </p>
          {readyToBuild &&
          JSON.stringify(config) === JSON.stringify(chosen?.body.config) &&
          advanced ===
            (config.advancedArgv
              ? JSON.stringify(config.advancedArgv, null, 2)
              : "") ? (
            <>
              {leftOut.length > 0 && (
                <Notice tone="warning" role="status">
                  {leftOutOfBuildNote(leftOut)}
                </Notice>
              )}
              <ManuscriptBuildReview
                key={`${profile.id}:${profile.revision}`}
                profile={profile}
                onQueued={onQueued}
              />
            </>
          ) : (
            <p className="text-ui-body">
              Save these settings, then choose Build. Pipeline saves manuscript
              drafts before building.
            </p>
          )}
          <Fold title="Build settings">{settings}</Fold>
        </>
      ) : (
        settings
      )}
    </div>
  );
}
