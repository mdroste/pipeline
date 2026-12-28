import { capturedPdfHash } from "../../lib/passageReview";
import { completionFiles } from "../../lib/fileLanguages";
import SourcePassageReview, {
  useSourceReviewRequest,
} from "../file-workspace/SourcePassageReview";
import type { SourceAnchor } from "../../lib/passageReview";
import { useManuscriptReferences } from "./useManuscriptReferences";
import { useManuscriptNavigation } from "./useManuscriptNavigation";
import { useManuscriptBuilds } from "./useManuscriptBuilds";
import { useManuscriptDocument } from "./useManuscriptDocument";
import { manuscriptDraftStorage } from "../../lib/manuscriptDraftStorage";
import { MISSING_WITH_DRAFT } from "../file-workspace/draftOfMissingFile";
import { saveRetainedManuscriptDrafts } from "./manuscriptDrafts";
import Citations from "./Citations";
import RecoveredManuscriptDraft from "./RecoveredManuscriptDraft";
import SourceEditor, {
  type SourceEditorHandle,
} from "../file-workspace/SourceEditor";
import { workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
const PdfReader = lazy(() => import("../file-workspace/PdfReader"));
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import {
  Button,
  EmptyState,
  IconButton,
  Menu,
  MenuItem,
  Notice,
  PaneToolbar,
  SegmentedControl,
  Select,
  Sheet,
  Spinner,
  Tooltip,
} from "../../ui";
import useTabList from "../../hooks/useTabList";
import ReportIssueLink from "../ReportIssueLink";
import { plainLabel } from "../research-panel/format";
import { relativeTime } from "../../lib/time";
import { Icon } from "../../ui/icons";
import { studioClient } from "../../lib/studioClient";
import { appEvents } from "../../lib/appEvents";
import { projectClient } from "../../lib/projectClient";
import useReopenCount from "../../hooks/useReopenCount";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { useRevealOnError, type StudioProps } from "./shared";
import { useStudioAction } from "./useStudioAction";
import EstimatePlacement from "./EstimatePlacement";
import ManuscriptBuildSheet, { suggestBuild } from "./ManuscriptBuildSheet";
import ManuscriptBuilds from "./ManuscriptBuilds";
import ManuscriptChanges, { type ChangesMode } from "./ManuscriptChanges";
import "./manuscript.css";

const BUILD_STARTED = "Build started. The result opens here when it ends.";
const FILE_CHANGED =
  "This file changed outside the editor. Compare with the current file to keep your draft, or reload to discard it.";
const FILE_COMPARED =
  "Changes now compares your draft with the current file. Saving replaces the current file with your draft.";
const EDITABLE = /\.(tex|bib|md|markdown|rmd|qmd|typ|txt|py|r|jl|do)$/i;
type SidePanel = "pdf" | "builds";

function buildFolderPath({
  directory,
  rootDocument,
}: {
  directory: string;
  rootDocument: string;
}) {
  return directory === "." || !directory
    ? rootDocument
    : `${directory}/${rootDocument}`;
}

/** LaTeX names files from its build folder, and the editor from the project's
 * top folder. The saved settings say which folder a build ran in. */
export function buildFolder(cwd: string | undefined, directories: string[]) {
  const from = (cwd ?? "").replaceAll("\\", "/");
  const folder = directories
    .filter((d) => d !== "." && from.endsWith(`/${d}`))
    .sort((a, b) => b.length - a.length)[0];
  return folder ? `${folder}/` : "";
}
export default function Manuscript({
  workspaceId,
  documentId,
  documentPath,
  data,
  onRefresh,
  onDocument,
  onAskSource,
  onRelatedTarget,
  active,
}: StudioProps) {
  /* The file opens by itself, so the page starts on the manuscript rather than
     on a form. Build opens a sheet, which still shows the exact command for
     approval. The side panel holds the build's PDF and its results. */
  const [diffMode, setDiffMode] = useState<ChangesMode>("source");
  const [showChanges, setShowChanges] = useState(false);
  const [estimate, setEstimate] = useState(false);
  const [menu, setMenu] = useState(false);
  const menuButton = useRef<HTMLButtonElement>(null);
  const [buildSheet, setBuildSheet] = useState(false);
  const [buildPrepared, setBuildPrepared] = useState(false);
  const [side, setSide] = useState<SidePanel | null>(null);
  const sideClosed = useRef(false);
  const editor = useRef<SourceEditorHandle>(null);
  const saveButton = useRef<HTMLButtonElement>(null);
  const [completionTexts, setCompletionTexts] = useState<string[]>([]);
  const { error, busy, run, setError } = useStudioAction();
  const errorRef = useRevealOnError(error);
  const sideTabs = useTabList<SidePanel>(
    ["pdf", "builds"],
    side ?? "pdf",
    setSide,
  );
  const reopened = useReopenCount(active);
  const draftStorage = manuscriptDraftStorage(workspaceId, documentId);
  const buildState = useManuscriptBuilds({
    workspaceId,
    documentId,
    data,
    onRefresh,
    setError,
    reopened,
    active,
  });
  const {
    buildsLoaded,
    config,
    setConfig,
    profiles,
    configId,
    setConfigId,
    advanced,
    setAdvanced,
    setSelectedBuild,
    configs,
    receipts,
    chosen,
    latestBuild,
    shownBuild,
    receipt,
    refresh,
  } = buildState;
  const {
    path,
    setPath,
    checkpoint,
    setCheckpoint,
    file,
    draft,
    recoveredDraft,
    setRecoveredDraft,
    fileState,
    notice,
    setNotice,
    dirty,
    editDraft,
    stashDraft,
    openFile,
    forgetDraft,
    discard,
    load,
    switchFile,
    compare,
    saveCurrent,
    save,
    saveAsNew,
    draftPaths,
    hasLegacyDraft,
    hasDraftIn,
  } = useManuscriptDocument({
    workspaceId,
    documentId,
    active,
    onRefresh,
    reopened,
    run,
    setError,
    onOpen: () => setSourcePassage(null),
    onCompare: () => setShowChanges(true),
  });
  // New projects need an inventory before the file switcher can list sections.
  const inventoryRequested = useRef(false);
  useEffect(() => {
    if (active === false || data.inventory || inventoryRequested.current)
      return;
    inventoryRequested.current = true;
    void projectClient
      .mutate(workspaceId, { action: "checkForChanges" })
      .then(onRefresh)
      .catch((cause) => setError(workbenchErrorMessage(cause)));
  }, [workspaceId, active, data.inventory, onRefresh, setError]);
  const prefix = buildFolder(
    data.executions.find((e) => e.id === receipt?.executionId)?.cwd,
    configs.map((c) => c.body.config.directory),
  );
  const navigation = useManuscriptNavigation({
    workspaceId,
    receipt,
    prefix,
    run,
    navigateSource: (target, line, copy) =>
      navigateSource(target, line, copy ?? ""),
  });
  const {
    setSourceLine,
    sourcePassage,
    setSourcePassage,
    sourceRequest,
    setSourceRequest,
    pdfPage,
    setPdfPage,
    pdfPosition,
    revealLine,
    fromPdf,
  } = navigation;
  const workingCopies = data.changes
    .filter((c) => ["isolated", "review"].includes(c.body.state))
    .map((c) => ({
      value: c.id,
      label:
        data.tasks.find((t) => t.id === c.body.taskId)?.body.objective ?? c.id,
    }));
  const projectFiles = useMemo(
    () => (data.inventory?.body.files ?? []).map((f) => f.path),
    [data.inventory],
  );
  const fileOptions = useMemo(
    () => projectFiles.filter((p) => EDITABLE.test(p)),
    [projectFiles],
  );
  const references = useManuscriptReferences({
    workspaceId,
    documentId,
    checkpoint,
    path: file?.path ?? "",
    paths: fileOptions,
    dirty,
    selected:
      documentPath ||
      (chosen ? buildFolderPath(chosen.body.config) : undefined),
    run,
    stashDraft,
    openFile,
    reveal: (target) => {
      setShowChanges(false);
      setSourceRequest(target);
      setSourceLine(String(target.line));
    },
  });
  // Open the manuscript without asking: a retained draft's file, the saved
  // build's root, then the project's main TeX file. A project with none of
  // these starts on the file menu, which is not an error.
  const autoOpened = useRef(false);
  useEffect(() => {
    if (autoOpened.current || !buildsLoaded) return;
    if (documentId && !documentPath && !data.inventory && !configs.length)
      return;
    autoOpened.current = true;
    let preferred: string | null = null;
    try {
      preferred = draftStorage.readBuild();
    } catch {
      /* Use the latest saved configuration. */
    }
    const selected = configs.find((c) => c.id === preferred) ?? configs[0];
    const saved = selected?.body.config;
    if (saved) {
      setConfigId(selected.id);
      setConfig(documentId ? { ...saved, documentId } : saved);
      setAdvanced(
        saved.advancedArgv ? JSON.stringify(saved.advancedArgv, null, 2) : "",
      );
    }
    const root = saved && buildFolderPath(saved);
    const target =
      path ||
      root ||
      documentPath ||
      (!documentId
        ? fileOptions.find((p) => /(^|\/)main\.tex$/i.test(p)) ||
          fileOptions.find((p) => /\.tex$/i.test(p)) ||
          fileOptions[0] ||
          "main.tex"
        : "");
    if (!target) return;
    // A draft reopens in the edit copy it was written in, which need not be
    // the one the build uses; Build explains that difference.
    const buildCopy = saved?.checkpointId ?? "";
    const draftCopy =
      path &&
      target === path &&
      (hasLegacyDraft || hasDraftIn(checkpoint, path));
    const copy = draftCopy ? checkpoint : buildCopy;
    void run(async () => {
      try {
        await openFile(target, copy);
        return;
      } catch {
        /* Try the build's copy. */
      }
      if (copy !== buildCopy) {
        try {
          await openFile(target, buildCopy);
          setNotice(
            `An unsaved draft of ${target} belongs to an edit copy that is no longer available.`,
          );
          return;
        } catch {
          /* Start on the file menu. */
        }
      }
      setCheckpoint(buildCopy);
      setPath(fileOptions.includes(target) ? target : "");
    });
  }, [buildsLoaded, documentPath, data.inventory]);
  // A new result opens the PDF, or the errors when there is no PDF. Choosing
  // an older build leaves the panel where it is.
  useEffect(() => {
    const latest = receipts.find((r) => r.id === latestBuild)?.body;
    if (!latest || sideClosed.current) return;
    setSelectedBuild("");
    setNotice((old) => (old === BUILD_STARTED ? "" : old));
    setSide(
      latest.pdf?.revision &&
        !latest.diagnostics.some((d) => d.severity === "error")
        ? "pdf"
        : "builds",
    );
  }, [latestBuild]);
  const jumpLine = (line: number) => editor.current?.goToLine(line);
  const navigateSource = async (
    target: string,
    line: number,
    copy = checkpoint,
  ) => {
    if (file?.path === target && copy === checkpoint) {
      revealLine(line);
      return;
    }
    stashDraft();
    await openFile(target, copy);
    revealLine(line);
    setNotice(
      "Opened the source location saved with this build. The file may have changed since then.",
    );
  };
  // Citation and label completion reads the project's TeX and BibTeX files.
  // A project refresh gives a new inventory object even when no file changed,
  // so key on the files' hashes, and read again only files that changed.
  const texFiles = useMemo(
    () =>
      JSON.stringify(
        completionFiles(data.inventory?.body.files ?? [], path).map((f) => [
          f.path,
          f.hash,
        ]),
      ),
    [data.inventory, path],
  );
  const texCache = useRef(new Map<string, string>());
  const shown = useRef(active);
  shown.current = active;
  useEffect(() => {
    // A hidden Write view reads again when it returns (`reopened`).
    if (shown.current === false) return;
    let live = true;
    const candidates = JSON.parse(texFiles) as [string, string | null][];
    // An edit copy can change without the project's inventory noticing.
    const cached = (path: string, hash: string | null) =>
      !checkpoint && hash ? `${workspaceId}\0${path}\0${hash}` : null;
    void Promise.all(
      candidates.map(([path, hash]) => {
        const key = cached(path, hash);
        const known = key ? texCache.current.get(key) : undefined;
        if (known !== undefined) return known;
        return studioClient
          .editor(workspaceId, path, checkpoint || null)
          .then((v) => {
            if (key) texCache.current.set(key, v.content);
            return v.content;
          })
          .catch(() => "");
      }),
    ).then((texts) => {
      if (!live) return;
      setCompletionTexts(texts);
      // Keep only the versions still listed.
      const listed = new Set(candidates.map(([p, h]) => cached(p, h)));
      for (const key of texCache.current.keys())
        if (!listed.has(key)) texCache.current.delete(key);
    });
    return () => {
      live = false;
    };
  }, [workspaceId, checkpoint, texFiles, reopened]);

  const [reviewReveal, setReviewReveal] = useState<{
    anchor: SourceAnchor;
    path: string;
    cp: string;
    prior: typeof sourceRequest;
  } | null>(null);
  const sourceReview = useSourceReviewRequest(
    JSON.stringify([workspaceId, checkpoint, file?.path]),
  );
  const scriptOutput =
    file &&
    !checkpoint &&
    !configs.length &&
    /\.(py|r|do|jl)$/i.test(file.path);
  const openBuild = () =>
    run(async () => {
      if (recoveredDraft !== null)
        throw new Error(
          "Resolve the earlier manuscript draft before preparing a build. Both versions are still available.",
        );
      sideClosed.current = false;
      setBuildPrepared(false);
      if (configId && (config.checkpointId ?? "") !== checkpoint) {
        setBuildSheet(true);
        throw new Error(
          "The saved build uses a different working copy. Choose Build in under Build settings to match the editor before building.",
        );
      }
      if (dirty && !(await saveCurrent())) return;
      await saveRetainedManuscriptDrafts(workspaceId, checkpoint, file?.path);
      if (!configId && !configs.length && file)
        setConfig({
          ...suggestBuild(file.path, file.content),
          checkpointId: checkpoint || null,
        });
      setBuildPrepared(true);
      setBuildSheet(true);
    });
  const building = data.executions.some(
    (e) =>
      configs.some((c) => c.body.profile.id === e.profileId) &&
      ["queued", "running"].includes(e.outcome),
  );
  const errors = receipt?.diagnostics.filter(
    (d) => d.severity === "error",
  ).length;
  const shownFiles = [
    ...new Set([
      ...(path ? [path] : []),
      ...fileOptions,
      ...draftPaths.filter((p) => EDITABLE.test(p)),
    ]),
  ];
  /** The file is gone, so its draft can only become a new file. */
  const stranded = dirty && fileState === "missing";
  const conflict = !dirty
    ? ""
    : stranded
      ? MISSING_WITH_DRAFT
      : fileState === "changed"
        ? FILE_CHANGED
        : fileState === "compared"
          ? FILE_COMPARED
          : "";
  const saveLabel = stranded
    ? "Save as a new file…"
    : file?.checkpointId
      ? "Save task draft"
      : "Save working copy";
  const buildSucceeded = receipt && /complete|succe/.test(receipt.outcome);
  const lastBuild =
    receipt &&
    (buildSucceeded
      ? "Last build succeeded"
      : `Last build ${plainLabel(receipt.outcome).toLowerCase()}`);
  const diagnostics = errors
    ? ` · ${errors} error${errors === 1 ? "" : "s"}`
    : "";

  return (
    <div className="manuscript">
      <PaneToolbar>
        {shownFiles.length > 1 || !path ? (
          <Select
            size="sm"
            disabled={busy}
            label="File"
            className="manuscript-file"
            value={path}
            placeholder="Choose a file…"
            onChange={(next) => void switchFile(next)}
            options={shownFiles.map((p) => ({ value: p, label: p }))}
          />
        ) : (
          <strong className="manuscript-file" title={path}>
            {path}
          </strong>
        )}
        {(workingCopies.length > 0 || checkpoint) && (
          <Select
            size="sm"
            disabled={busy}
            label="Edit in"
            className="manuscript-file"
            value={checkpoint}
            onChange={(next) => {
              if (path) void switchFile(path, next);
              else setCheckpoint(next);
            }}
            options={[
              { value: "", label: "Project working copy" },
              ...(checkpoint &&
              !workingCopies.some((copy) => copy.value === checkpoint)
                ? [
                    {
                      value: checkpoint,
                      label: "Earlier task copy (no longer available)",
                      disabled: true,
                    },
                  ]
                : []),
              ...workingCopies,
            ]}
          />
        )}
        {file && (
          <SourcePassageReview
            menu={sourceReview}
            workspaceId={workspaceId}
            checkpointId={file.checkpointId}
            path={file.path}
            text={draft}
            selection={sourcePassage}
            onApply={!busy ? editDraft : undefined}
            onReveal={(anchor) => {
              setShowChanges(false);
              setReviewReveal({
                anchor,
                path: file.path,
                cp: checkpoint,
                prior: sourceRequest,
              });
            }}
          />
        )}
        <span
          role={conflict ? undefined : "status"}
          className="manuscript-status"
          data-dirty={dirty || undefined}
        >
          {dirty ? "Unsaved changes" : notice}
        </span>
        {file && dirty && (
          <SegmentedControl
            label="View"
            value={showChanges ? "changes" : "source"}
            onChange={(next) => setShowChanges(next === "changes")}
            options={[
              { value: "source", label: "Source" },
              { value: "changes", label: "Changes" },
            ]}
          />
        )}
        {stranded && (
          <Button
            size="sm"
            variant="quiet"
            disabled={busy}
            onClick={() => void discard()}
          >
            Discard draft
          </Button>
        )}
        <IconButton
          size="sm"
          label={side ? "Hide PDF and builds" : "Show PDF and builds"}
          tooltipSide="bottom"
          aria-pressed={Boolean(side)}
          onClick={() => {
            sideClosed.current = Boolean(side);
            setSide(side ? null : receipt?.pdf?.revision ? "pdf" : "builds");
          }}
        >
          <Icon name="columns" className="h-4 w-4" />
        </IconButton>
        {receipt && (
          <Button
            size="sm"
            variant="quiet"
            aria-label={`${lastBuild}${diagnostics}`}
            tooltip={`${lastBuild}${diagnostics} · Show builds`}
            tooltipSide="bottom"
            onClick={() => {
              sideClosed.current = false;
              setSide("builds");
            }}
          >
            <span className="manuscript-expanded">{lastBuild}</span>
            <span className="manuscript-compact">
              <Icon name={buildSucceeded ? "check" : "warning"} size="md" />
            </span>
            {diagnostics}
          </Button>
        )}
        <div className="manuscript-actions">
          {file && dirty && (
            <Tooltip label={`${saveLabel} (Command/Ctrl+S)`} side="bottom">
              <Button
                ref={saveButton}
                aria-label={saveLabel}
                aria-keyshortcuts="Meta+S Control+S"
                size="sm"
                variant="quiet"
                disabled={busy}
                onClick={() => void (stranded ? saveAsNew() : save())}
              >
                {stranded ? (
                  saveLabel
                ) : (
                  <>
                    <span className="manuscript-expanded">{saveLabel}</span>
                    <span className="manuscript-compact">Save</span>
                  </>
                )}
              </Button>
            </Tooltip>
          )}
          <Button
            size="sm"
            variant="primary"
            disabled={busy || building || fileState === "changed" || stranded}
            onClick={() =>
              scriptOutput
                ? void run(async () => {
                    if (dirty && !(await saveCurrent())) return;
                    appEvents.emit("open-file", {
                      workspaceId,
                      location: { path: file!.path },
                    });
                  })
                : void openBuild()
            }
          >
            {scriptOutput
              ? dirty
                ? "Save and open in Files"
                : "Open in Files to run"
              : building
                ? "Building…"
                : dirty
                  ? "Save and build"
                  : "Build"}
          </Button>
          <IconButton
            ref={menuButton}
            size="sm"
            label="More manuscript actions"
            tooltipSide="bottom"
            aria-haspopup="menu"
            aria-expanded={menu}
            onClick={() => setMenu(!menu)}
          >
            <Icon name="more" className="h-4 w-4" />
          </IconButton>
        </div>
        <Menu
          open={menu}
          onClose={() => setMenu(false)}
          anchorRef={menuButton}
          label="More manuscript actions"
        >
          <MenuItem
            disabled={busy}
            onSelect={() => {
              setBuildPrepared(false);
              setBuildSheet(true);
            }}
          >
            Build settings
          </MenuItem>
          {file &&
            !checkpoint &&
            onRelatedTarget &&
            /\.(tex|md|qmd|rmd)$/i.test(file.path) && (
              <MenuItem
                disabled={busy || dirty}
                onSelect={() => setEstimate(true)}
              >
                Use recorded estimate…
              </MenuItem>
            )}
          {!stranded && (
            <MenuItem disabled={!path || busy} onSelect={() => void load()}>
              Reload file
            </MenuItem>
          )}
          {dirty && !stranded && (
            <MenuItem disabled={busy} onSelect={() => void discard()}>
              Discard unsaved draft
            </MenuItem>
          )}
          {dirty && !stranded && (
            <MenuItem disabled={busy} onSelect={() => void compare()}>
              Compare with current file
            </MenuItem>
          )}
          <MenuItem
            disabled={!file || busy || stranded}
            onSelect={() =>
              void run(() =>
                studioClient.externalEditor(
                  workspaceId,
                  file!.path,
                  file!.checkpointId,
                ),
              )
            }
          >
            Open external editor
          </MenuItem>
        </Menu>
      </PaneToolbar>
      {conflict && (
        <Notice
          tone="warning"
          role="status"
          className="manuscript-notice"
          action={
            fileState === "changed" && (
              <Button size="sm" disabled={busy} onClick={() => void compare()}>
                Compare with current file
              </Button>
            )
          }
        >
          {conflict}
        </Notice>
      )}
      {error && (
        <Notice
          ref={errorRef}
          tone="error"
          role="alert"
          className="manuscript-notice"
        >
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {file && (
        <Citations
          key={`${workspaceId}/${file.checkpointId ?? "working"}/${file.path}`}
          workspaceId={workspaceId}
          paths={(data.inventory?.body.files ?? [])
            .filter((entry) => entry.path.endsWith(".bib"))
            .map((entry) => entry.path)}
          sourcePath={file.path}
          sourceText={draft}
          checkpointId={file.checkpointId}
          disabled={busy}
          onInsert={(text) => editor.current?.insertText(text)}
        />
      )}
      {estimate && file && onRelatedTarget && (
        <EstimatePlacement
          ws={workspaceId}
          path={file.path}
          paths={[
            ...Object.values(data.settings.body.outputSources ?? {}),
            ...fileOptions,
          ]}
          onClose={() => setEstimate(false)}
          onReview={(id) => {
            setEstimate(false);
            void onRefresh();
            onRelatedTarget("edits", id);
          }}
        />
      )}
      {file && sourcePassage?.quote && onAskSource && (
        <Button
          size="sm"
          className="manuscript-ask"
          onClick={() =>
            onAskSource({
              ...sourcePassage,
              path: file.path,
              hash: file.hash,
              draft: dirty,
              checkpointId: file.checkpointId,
            })
          }
        >
          Ask about selected source
        </Button>
      )}
      {recoveredDraft !== null && (
        <RecoveredManuscriptDraft
          text={recoveredDraft}
          onUse={() => {
            editDraft(recoveredDraft);
            forgetDraft();
            setRecoveredDraft(null);
          }}
          onKeep={() => {
            forgetDraft();
            setRecoveredDraft(null);
          }}
        />
      )}
      <div className="manuscript-body" data-side={Boolean(side)}>
        <div className="manuscript-source">
          {file ? (
            <>
              <div className="manuscript-editor" hidden={showChanges && dirty}>
                <SourceEditor
                  ref={editor}
                  onReviewSelection={sourceReview.open}
                  label="Manuscript source editor"
                  readOnly={busy}
                  path={`${workspaceId}/${file.checkpointId ?? "working"}/${file.path}`}
                  value={draft}
                  onChange={editDraft}
                  onSelection={({ text, ...position }) =>
                    setSourcePassage({ ...position, quote: text })
                  }
                  reveal={
                    reviewReveal?.path === file.path &&
                    reviewReveal.cp === checkpoint &&
                    reviewReveal.prior === sourceRequest
                      ? reviewReveal.anchor
                      : sourceRequest
                  }
                  onSave={() => saveButton.current?.click()}
                  references={references}
                  completionTexts={completionTexts}
                  wrapByDefault
                />
              </div>
              {showChanges && dirty && (
                <ManuscriptChanges
                  before={file.content}
                  after={draft}
                  path={file.path}
                  mode={diffMode}
                  onMode={setDiffMode}
                />
              )}
            </>
          ) : (
            <div className="file-empty">
              {!buildsLoaded || busy ? (
                <Spinner label="Opening manuscript…" />
              ) : (
                <EmptyState
                  icon={<Icon name="file" className="h-8 w-8" />}
                  title="No manuscript file open."
                  description="Choose a TeX, Markdown, BibTeX, or text file from the project."
                />
              )}
            </div>
          )}
        </div>
        {side && (
          <div className="manuscript-side">
            <PaneToolbar>
              <div role="tablist" aria-label="Side panel" className="flex">
                <button {...sideTabs.tabProps("pdf")} className="ui-tab">
                  PDF
                </button>
                <button {...sideTabs.tabProps("builds")} className="ui-tab">
                  Builds
                </button>
              </div>
              {side === "pdf" && receipt?.pdf?.revision && (
                <span className="overview-meta">
                  {shownBuild !== latestBuild
                    ? "Earlier build"
                    : "Latest build"}
                  {receipt.pdf.revision.capturedAt &&
                    ` · ${relativeTime(receipt.pdf.revision.capturedAt)}`}
                  {dirty && " · Draft edits excluded"}
                </span>
              )}
            </PaneToolbar>
            <div
              {...sideTabs.panelProps(side)}
              className="manuscript-side-panel"
            >
              {side === "pdf" &&
                (receipt?.pdf?.revision ? (
                  <div className="manuscript-pdf">
                    <Suspense fallback={<Spinner label="Loading build PDF…" />}>
                      <PdfReader
                        key={receipt.pdf.revision.id}
                        positionKey={`${workspaceId}:${checkpoint}:${documentPath ?? path}`}
                        documentKey={`${workspaceId}:${receipt.pdf.revision.id}`}
                        title={
                          receipt.pdf.revision.entrypoint || "Exact build PDF"
                        }
                        reviewHash={capturedPdfHash(
                          receipt.pdf.revision.dependencyManifest,
                        )}
                        reviewBuild={receipt}
                        reviewBuffer={
                          file && !busy
                            ? {
                                path: file.path,
                                checkpoint: file.checkpointId,
                                text: draft,
                                apply: editDraft,
                              }
                            : undefined
                        }
                        onReviewEdits={
                          onRelatedTarget
                            ? (id) => onRelatedTarget("edits", id)
                            : undefined
                        }
                        onOpenReviewSource={(m) =>
                          void run(() =>
                            navigateSource(
                              m.source.path,
                              m.anchor.line,
                              m.source.checkpointId ?? "",
                            ),
                          )
                        }
                        compact
                        initialPage={pdfPage}
                        position={{ ...pdfPosition.current, page: pdfPage }}
                        onPosition={(position) => {
                          pdfPosition.current = position;
                          setPdfPage(position.page);
                        }}
                        capture={workspaceFileAdapter({
                          workspaceId,
                          revisionId: receipt.pdf.revision.id,
                        })}
                        onSource={(point) => void fromPdf(point)}
                      />
                    </Suspense>
                  </div>
                ) : (
                  <div className="file-empty">
                    <EmptyState
                      icon={<Icon name="file" className="h-8 w-8" />}
                      title="No PDF yet."
                      description="Build the manuscript to see it here."
                    />
                  </div>
                ))}
              {side === "builds" && (
                <ManuscriptBuilds
                  workspaceId={workspaceId}
                  buildState={buildState}
                  navigation={navigation}
                  busy={busy}
                  run={run}
                  fileOpen={Boolean(file)}
                  sourcePath={file?.path ?? path}
                  onInspected={async (id) => {
                    await refresh();
                    setSelectedBuild(`build_${id}`);
                    await onRefresh();
                  }}
                  onDocument={onDocument}
                  onJumpLine={jumpLine}
                  prefix={prefix}
                  onNavigate={(target, line) =>
                    run(() => navigateSource(prefix + target, line))
                  }
                  onCandidate={(found, line) => {
                    const target = prefix + found;
                    void run(async () => {
                      await navigateSource(target, line);
                      setNotice(
                        `Source at build time: ${target}:${line}. The file may have changed.`,
                      );
                    });
                  }}
                />
              )}
            </div>
          </div>
        )}
        <Sheet
          open={buildSheet}
          onClose={() => setBuildSheet(false)}
          title="Build manuscript"
          width={420}
        >
          <ManuscriptBuildSheet
            readyToBuild={
              buildPrepared &&
              !dirty &&
              !building &&
              (config.checkpointId ?? "") === checkpoint
            }
            workspaceId={workspaceId}
            busy={busy}
            run={run}
            documentId={documentId}
            configs={configs}
            configId={configId}
            setConfigId={setConfigId}
            config={config}
            setConfig={setConfig}
            advanced={advanced}
            setAdvanced={setAdvanced}
            workingCopies={workingCopies}
            profile={
              chosen
                ? (profiles.find(
                    (p) =>
                      p.id === chosen.body.profile.id &&
                      p.revision === chosen.body.profile.revision,
                  ) ?? chosen.body.profile)
                : null
            }
            onSaved={refresh}
            onQueued={() => {
              setBuildSheet(false);
              setNotice(BUILD_STARTED);
              sideClosed.current = false;
              void run(onRefresh);
            }}
          />
        </Sheet>
      </div>
    </div>
  );
}
