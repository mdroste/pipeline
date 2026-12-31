import SourcePassageReview, {
  useSourceReviewRequest,
} from "./SourcePassageReview";
import type { SourceAnchor } from "../../lib/passageReview";
// One open file: its toolbar and the viewer its kind selects. The viewer puts
// its own controls in that toolbar and its ⋯ menu (PaneTools). Heavy viewers
// are lazy, so opening a text file never loads PDF, table or notebook code.
import {
  lazy,
  Suspense,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { scriptAdapter } from "../../lib/analysisSetup";
import { ScriptContext } from "../project-surface/scriptContext";
import type { FileAdapter } from "../../lib/fileWorkspaceClient";
import { fetchRange, streamUrl } from "../../lib/fileWorkspaceClient";
import type { FileLocation } from "../../lib/fileLinks";
import {
  availableModes,
  defaultMode,
  fileKind,
  modeLabel,
  type FileMode,
} from "../../lib/fileKinds";
import { notify } from "../DialogService";
import { confirmDiscard } from "../confirmDiscard";
import { copyText } from "../../lib/clipboard";
import { comboAria, comboLabel } from "../app/shortcuts";
import { couldnt, workbenchErrorMessage } from "../../lib/workbenchError";
import { parentFolder } from "../../lib/fileTree";
import { SHOW_IN_FOLDER } from "../../lib/platform";
import {
  Button,
  EmptyState,
  IconButton,
  Menu,
  MenuItem,
  Notice,
  PaneToolbar,
  SegmentedControl,
  Spinner,
  Tooltip,
} from "../../ui";
import { Icon } from "../../ui/icons";
import ReportViewer from "../ReportViewer";
import ResearchTablePreview from "../ResearchTablePreview";
import SplitView from "../SplitView";
import {
  createViewerMenu,
  PaneMenuGroups,
  PaneToolsContext,
} from "./PaneTools";
import SourceDiff from "./SourceDiff";
import type { ReferenceNavigation } from "./useReferenceNavigation";
import SourceEditor, { type SourceEditorHandle } from "./SourceEditor";
import type { ExecuteScript } from "./ScriptRunMenu";
import { interactiveScript } from "./useScriptTools";
import { isStranded, type Buffer } from "./useFileBuffers";
import type { FilePassage } from "./FileWorkspace";
import type { PdfSelection } from "./PdfReader";
import MediaViewer from "./viewers/MediaViewer";
import HtmlViewer from "./viewers/HtmlViewer";
import "./viewers/viewers.css";
import { ArtifactRunOutput, useArtifactRun } from "./ArtifactRunOutput";
import { formatBytes } from "../../lib/format";

const PdfReader = lazy(() => import("./PdfReader"));
const ImageViewer = lazy(() => import("./viewers/ImageViewer"));
const ConvertedImage = lazy(() =>
  import("./viewers/ImageViewer").then((m) => ({ default: m.ConvertedImage })),
);
const TableViewer = lazy(() => import("./viewers/TableViewer"));
const NotebookViewer = lazy(() => import("./viewers/NotebookViewer"));
const DocumentTextViewer = lazy(() => import("./viewers/DocumentTextViewer"));
const DataViewer = lazy(() => import("./viewers/DataViewer"));

/** The largest file a "Show more" view keeps in memory. */
const MAX_LOADED_TEXT = 64 * 1024 * 1024;
const LOAD_STEP = 2 * 1024 * 1024;

interface Props {
  adapter: FileAdapter;
  location: FileLocation;
  buffer: Buffer;
  runControls?: (execute?: ExecuteScript) => ReactNode;
  mode?: FileMode;
  setMode: (mode: FileMode) => void;
  saving: string | null;
  editOnDemand?: boolean;
  references?: ReferenceNavigation;
  completionTexts: string[];
  onDraft: (draft: string) => void;
  onDiscard: () => void;
  onSave: () => void;
  onCompare: () => void;
  onReload: () => void;
  onExternal: () => void;
  onOpenInFiles?: () => void;
  onReveal: () => void;
  onPassage: (passage: FilePassage | null) => void;
}
function byteOffset(text: string, index: number) {
  return new TextEncoder().encode(text.slice(0, index)).length;
}
/** How long typing pauses before the preview beside the editor catches up. */
const SPLIT_PREVIEW_DELAY_MS = 200;
/**
 * The text a preview shows. Beside the editor it follows a pause in typing,
 * because rendering a report on every keystroke makes typing lag. It starts
 * from the current text whenever the split opens, and elsewhere it is current.
 */
function usePreviewText(text: string, beside: boolean) {
  const [settled, setSettled] = useState(text);
  const [wasBeside, setWasBeside] = useState(beside);
  if (beside !== wasBeside) {
    setWasBeside(beside);
    if (beside) setSettled(text);
  }
  useEffect(() => {
    if (!beside) return;
    const timer = setTimeout(() => setSettled(text), SPLIT_PREVIEW_DELAY_MS);
    return () => clearTimeout(timer);
  }, [text, beside]);
  return beside ? settled : text;
}
export default function FilePane({
  adapter,
  location,
  buffer,
  runControls,
  mode: chosen,
  setMode,
  saving,
  editOnDemand,
  references,
  completionTexts,
  onDraft,
  onDiscard,
  onSave,
  onCompare,
  onReload,
  onExternal,
  onOpenInFiles,
  onReveal,
  onPassage,
}: Props) {
  const file = buffer.file;
  const sourceReview = useSourceReviewRequest(
    JSON.stringify([adapter.id, file.path]),
  );
  const [editing, setEditing] = useState(!editOnDemand);
  const [reviewSelection, setReviewSelection] = useState<{
    start: number;
    end: number;
    quote: string;
  } | null>(null);
  const [reviewReveal, setReviewReveal] = useState<{
    anchor: SourceAnchor;
    location: FileLocation;
  } | null>(null);
  const canEdit = file.editable && editing;
  const kind = fileKind(file);
  const dirty = buffer.draft !== file.text;
  /** The file is gone, so its draft can only become a new file. */
  const stranded = isStranded(buffer);
  const artifact = useArtifactRun(adapter.artifactSessionId, file);
  const modes = availableModes(file);
  const mode = chosen && modes.includes(chosen) ? chosen : defaultMode(file);
  const runnable = Boolean(runControls && scriptAdapter(file.path));
  const projectEditor = Boolean(runControls && (runnable || file.editable));
  const scripts = useContext(ScriptContext);
  const editorRef = useRef<SourceEditorHandle>(null);
  const [scriptSlot, setScriptSlot] = useState<HTMLDivElement | null>(null);
  const [viewerSlot, setViewerSlot] = useState<HTMLDivElement | null>(null);
  const [viewerMenu] = useState(createViewerMenu);
  const interactive =
    scripts?.workspaceId &&
    interactiveScript(file.path) &&
    mode === "source" &&
    file.text !== null &&
    !file.truncated;
  const stream = useMemo(
    () => (file.streamToken ? streamUrl(file.streamToken) : null),
    [file.streamToken],
  );
  const [extra, setExtra] = useState("");
  const [extraBytes, setExtraBytes] = useState(0);
  const [loading, setLoading] = useState(false);
  // One decoder for the whole tail: a chunk can end inside a character.
  const tailDecoder = useRef(new TextDecoder());
  const [loadError, setLoadError] = useState("");
  const [menu, setMenu] = useState(false);
  const [openingCopy, setOpeningCopy] = useState(false);
  const menuButton = useRef<HTMLButtonElement>(null);
  const folder = parentFolder(file.path);
  const openCopyWith = async () => {
    setOpeningCopy(true);
    try {
      await adapter.openCopyWith?.(file.path);
    } catch (error) {
      notify(workbenchErrorMessage(error), "error");
    } finally {
      setOpeningCopy(false);
    }
  };
  const shownText = file.truncated ? buffer.draft + extra : buffer.draft;
  const headBytes = useMemo(
    () => file.textBytes ?? new TextEncoder().encode(file.text ?? "").length,
    [file.textBytes, file.text],
  );
  const shownBytes = file.truncated ? headBytes + extraBytes : file.bytes;
  const canLoadMore =
    file.truncated &&
    Boolean(stream) &&
    shownBytes < file.bytes &&
    shownBytes < MAX_LOADED_TEXT;
  const loadMore = async () => {
    setLoading(true);
    setLoadError("");
    try {
      const bytes = await fetchRange(
        stream!,
        shownBytes,
        Math.min(file.bytes, shownBytes + LOAD_STEP),
      );
      const text = tailDecoder.current.decode(bytes, { stream: true });
      setExtra((old) => old + text);
      setExtraBytes((old) => old + bytes.length);
    } catch (e) {
      setLoadError(couldnt("load more of this file", e));
    } finally {
      setLoading(false);
    }
  };
  const loadWhole = useMemo(
    () =>
      stream
        ? async () => {
            const response = await fetch(stream);
            if (!response.ok)
              throw new Error("Reload this notebook to continue.");
            return response.text();
          }
        : undefined,
    [stream],
  );
  const svgPreview = file.mime === "image/svg+xml" && file.text !== null;
  const previewText = usePreviewText(buffer.draft, mode === "split");
  const renderedPreview = svgPreview ? (
    <img
      alt={file.path}
      src={`data:${file.mime};charset=utf-8,${encodeURIComponent(previewText)}`}
    />
  ) : (
    <ReportViewer markdown={previewText} />
  );
  const editor = (
    <SourceEditor
      ref={editorRef}
      onReviewSelection={
        adapter.reviewScope && !adapter.reviewScope.revisionId
          ? sourceReview.open
          : undefined
      }
      value={shownText}
      path={`${adapter.id}/${file.path}`}
      scriptPath={interactive ? file.path : undefined}
      scriptSlot={runnable ? scriptSlot : undefined}
      label={`Source editor: ${file.path}`}
      readOnly={!canEdit}
      reveal={
        reviewReveal?.location === location ? reviewReveal.anchor : location
      }
      references={references}
      completionTexts={completionTexts}
      onSave={canEdit ? onSave : undefined}
      onChange={canEdit ? onDraft : undefined}
      onSelection={(s) => {
        setReviewSelection({ start: s.start, end: s.end, quote: s.text });
        onPassage(
          s.text
            ? {
                path: file.path,
                hash: file.hash,
                quote: s.text,
                start: byteOffset(buffer.draft, s.start),
                end: byteOffset(buffer.draft, s.end),
                line: s.line,
                draft: dirty,
              }
            : null,
        );
      }}
    />
  );
  const pdfSelection = (value: PdfSelection) =>
    onPassage({
      path: file.path,
      hash: file.hash,
      quote: value.quote,
      start: 0,
      end: 0,
      line: 0,
      page: value.page,
      draft: false,
    });
  const version = file.stamp ?? file.hash;
  /** A status beside a draft is about the file on disk, unless it just saved. */
  const conflict = dirty && file.editable && buffer.status !== "Saved";
  const notice =
    kind === "data"
      ? { title: "This data file can’t be shown here.", type: "Data" }
      : kind === "table"
        ? { title: "This table can’t be previewed here.", type: "Table" }
        : { title: "This type of file can’t be shown here.", type: "Binary" };
  const binaryNotice = (
    <div className="file-empty">
      <EmptyState
        icon={<Icon name="file" size="lg" />}
        title={notice.title}
        description={`${notice.type} file · ${formatBytes(file.bytes)}`}
        action={
          (adapter.external || adapter.reveal) && (
            <span className="flex gap-1">
              {adapter.external && (
                <Button onClick={onExternal}>Open externally</Button>
              )}
              {adapter.reveal && (
                <Button onClick={onReveal}>{SHOW_IN_FOLDER}</Button>
              )}
            </span>
          )
        }
      />
    </div>
  );
  const reload = async () => {
    if (dirty && file.editable && !(await confirmDiscard(file.path))) return;
    setExtra("");
    setExtraBytes(0);
    tailDecoder.current = new TextDecoder();
    onReload();
  };
  const discard = async () => {
    if (
      await confirmDiscard(
        file.path,
        stranded
          ? "The file was moved or deleted, so this text can’t be brought back."
          : undefined,
      )
    )
      onDiscard();
  };
  const body = () => {
    if (kind === "pdf" && (stream || file.base64))
      return (
        <PdfReader
          documentKey={`${adapter.id}:${file.path}:${file.hash}`}
          positionKey={`${adapter.id}:${file.path}`}
          title={file.path}
          reviewScope={adapter.reviewScope}
          reviewHash={file.hash}
          initialPage={location.page}
          reveal={location}
          load={() => Promise.resolve(file.base64 ?? "")}
          stream={stream ? { url: stream, size: file.bytes } : undefined}
          onSelection={stream ? pdfSelection : undefined}
        />
      );
    if (kind === "image" && file.text === null && (stream || file.base64))
      return (
        <ImageViewer
          alt={file.path}
          bytes={file.bytes}
          src={stream ?? `data:${file.mime};base64,${file.base64}`}
        />
      );
    if (kind === "tiff")
      return <ConvertedImage adapter={adapter} file={file} />;
    if ((kind === "audio" || kind === "video") && stream)
      return (
        <MediaViewer src={stream} title={file.path} video={kind === "video"} />
      );
    if (kind === "docx")
      return (
        <DocumentTextViewer
          adapter={adapter}
          path={file.path}
          version={version}
        />
      );
    if (kind === "table" && file.text === null)
      return adapter.table ? (
        <TableViewer adapter={adapter} path={file.path} version={version} />
      ) : (
        binaryNotice
      );
    if (kind === "data" && adapter.dictionary)
      return (
        <DataViewer
          adapter={adapter}
          path={file.path}
          version={version}
          fallback={binaryNotice}
        />
      );
    if (file.text === null || kind === "data") return binaryNotice;
    if (mode === "table")
      return (
        <ResearchTablePreview
          text={shownText}
          partial={file.truncated}
          path={file.path}
        />
      );
    if (mode === "diff")
      return <SourceDiff before={file.text} after={buffer.draft} />;
    if (mode === "source") return editor;
    if (mode === "preview" && kind === "html" && stream)
      return <HtmlViewer src={stream} title={file.path} stale={dirty} />;
    if (mode === "preview" && kind === "notebook")
      return (
        <NotebookViewer
          text={file.truncated ? null : buffer.draft}
          load={loadWhole}
          path={file.path}
        />
      );
    if (mode === "preview")
      return <div className="file-preview">{renderedPreview}</div>;
    return (
      <SplitView
        key={`${adapter.id}:${file.path}`}
        storageKey={`pipeline.files.sourceSplit.${adapter.id}.${file.path}`}
        firstLabel="Source"
        secondLabel="Preview"
        first={editor}
        second={renderedPreview}
      />
    );
  };
  // The project editor's bar is dense; a file read on its own keeps "sm".
  const size = projectEditor ? "xs" : "sm";
  const viewerTools = useMemo(
    () => ({ slot: viewerSlot, menu: viewerMenu, size }) as const,
    [viewerSlot, viewerMenu, size],
  );
  // The tab names the file, so the bar shows only the folder it is in.
  const crumbs = (
    <div className="file-crumbs" title={folder ? file.path : undefined}>
      {folder && <span>{folder.split("/").join(" / ")}</span>}
      {runnable && !dirty && buffer.status === "Saved" && (
        <span role="status">Saved</span>
      )}
    </div>
  );
  /** What this view leaves out, with where to see it. */
  const limits =
    kind === "docx"
      ? ["Text only", "Open externally to see the page layout."]
      : mode === "preview" && kind === "html" && stream
        ? [
            "Scripts off",
            "Scripts and online content are off here. Open externally for interactive pages.",
          ]
        : null;
  return (
    <div className="file-pane" data-script={runnable || undefined} tabIndex={0}>
      <PaneToolbar className={projectEditor ? "file-editor-bar" : ""}>
        {!runnable && crumbs}
        {modes.length > 1 && (
          <SegmentedControl
            className="file-modes"
            size={size}
            label="View"
            value={mode}
            onChange={setMode}
            options={modes.map((m) => ({ value: m, label: modeLabel(m) }))}
          />
        )}
        {runnable && crumbs}
        {adapter.reviewScope &&
          !adapter.reviewScope.revisionId &&
          (mode === "source" || mode === "split") &&
          file.text !== null && (
            <SourcePassageReview
              size={size}
              menu={sourceReview}
              workspaceId={adapter.reviewScope.workspaceId}
              checkpointId={adapter.reviewScope.checkpointId}
              path={file.path}
              text={shownText}
              selection={reviewSelection}
              onApply={canEdit ? onDraft : undefined}
              onReveal={(anchor) => setReviewReveal({ anchor, location })}
            />
          )}
        {editOnDemand && file.editable && (
          <Button
            size={size}
            variant="quiet"
            onClick={() => {
              if (!editing) setMode("source");
              setEditing(!editing);
            }}
          >
            {editing ? "Done editing" : "Edit"}
          </Button>
        )}
        {artifact.enabled && (
          <Button
            size={size}
            variant="quiet"
            disabled={
              artifact.active
                ? artifact.run?.state === "stopping"
                : dirty || saving !== null || artifact.busy
            }
            // Disabled controls show no themed tooltip; the native one says why.
            title={
              dirty && !artifact.active
                ? "Save changes before running"
                : undefined
            }
            onClick={() =>
              void (artifact.active ? artifact.stop() : artifact.start())
            }
          >
            {artifact.active ? "Stop" : artifact.busy ? "Starting…" : "Run"}
          </Button>
        )}
        {runnable && <div className="contents" ref={setScriptSlot} />}
        {file.editable && dirty && (
          <>
            {(!runnable || stranded) && (
              <Button
                size={size}
                variant="quiet"
                onClick={() => void discard()}
              >
                Discard draft…
              </Button>
            )}
            {stranded && !adapter.saveNew ? (
              <Button
                size={size}
                variant="primary"
                onClick={() => void copyText(buffer.draft, "draft")}
              >
                Copy draft
              </Button>
            ) : (
              <Tooltip label={comboLabel(["mod", "S"])}>
                <Button
                  size={size}
                  variant={projectEditor && !stranded ? "default" : "primary"}
                  disabled={saving !== null}
                  aria-keyshortcuts={comboAria(["mod", "S"])}
                  onClick={onSave}
                >
                  {saving === location.path
                    ? "Saving…"
                    : stranded
                      ? "Save as a new file…"
                      : "Save"}
                </Button>
              </Tooltip>
            )}
          </>
        )}
        {runControls?.(
          interactive
            ? (scope) => editorRef.current?.execute?.(scope)
            : undefined,
        )}
        <div className="contents" ref={setViewerSlot} />
        {limits && (
          <Tooltip label={limits[1]} side="bottom">
            <span
              tabIndex={0}
              className="shrink-0 rounded-ui-sm text-ui-meta text-ink-muted"
            >
              {limits[0]}
            </span>
          </Tooltip>
        )}
        <IconButton
          ref={menuButton}
          size={size}
          label="More actions"
          tooltipSide="bottom"
          aria-haspopup="menu"
          aria-expanded={menu}
          onClick={() => setMenu(!menu)}
        >
          <Icon name="more" />
        </IconButton>
        <Menu
          open={menu}
          onClose={() => setMenu(false)}
          anchorRef={menuButton}
          label="More actions"
        >
          <PaneMenuGroups
            menu={viewerMenu}
            groups={[
              [
                file.editable && dirty && !stranded && (
                  <MenuItem disabled={saving !== null} onSelect={onCompare}>
                    Compare with current file
                  </MenuItem>
                ),
                !stranded && (
                  <MenuItem onSelect={() => void reload()}>Reload</MenuItem>
                ),
                runnable && file.editable && dirty && !stranded && (
                  <MenuItem
                    danger
                    disabled={saving !== null}
                    onSelect={() => void discard()}
                  >
                    Discard draft…
                  </MenuItem>
                ),
              ],
              [
                onOpenInFiles && (
                  <MenuItem onSelect={onOpenInFiles}>
                    Open project files
                  </MenuItem>
                ),
                adapter.openCopyWith && (
                  <MenuItem
                    disabled={openingCopy}
                    onSelect={() => void openCopyWith()}
                  >
                    Open a copy with…
                  </MenuItem>
                ),
                adapter.external && (
                  <MenuItem onSelect={onExternal}>Open externally</MenuItem>
                ),
                adapter.reveal && (
                  <MenuItem onSelect={onReveal}>{SHOW_IN_FOLDER}</MenuItem>
                ),
              ],
            ]}
          />
        </Menu>
      </PaneToolbar>
      {(file.truncated || file.approximateText) && (
        <p role="status" className="file-status">
          {file.truncated &&
            `Showing the first ${formatBytes(shownBytes)} of ${formatBytes(file.bytes)}. `}
          {file.approximateText && "Some characters may be wrong (not UTF-8). "}
          Read only.
          {canLoadMore && (
            <Button
              size="sm"
              className="ml-2"
              disabled={loading}
              onClick={() => void loadMore()}
            >
              {loading ? "Loading more…" : "Show more"}
            </Button>
          )}
        </p>
      )}
      {loadError && (
        <Notice
          tone="error"
          role="alert"
          className="file-pane-notice"
          action={
            canLoadMore && (
              <Button
                size="sm"
                disabled={loading}
                onClick={() => void loadMore()}
              >
                Retry
              </Button>
            )
          }
        >
          {loadError}
        </Notice>
      )}
      {buffer.status &&
        !(buffer.status === "Saved" && (runnable || dirty)) &&
        (conflict ? (
          <Notice
            tone="warning"
            role="status"
            className="file-pane-notice"
            action={
              !stranded && (
                <>
                  <Button
                    size="sm"
                    disabled={saving !== null}
                    onClick={onCompare}
                  >
                    Compare with current file
                  </Button>
                  <Button size="sm" onClick={() => void reload()}>
                    Reload
                  </Button>
                </>
              )
            }
          >
            {buffer.status}
          </Notice>
        ) : (
          <p role="status" className="file-status">
            {buffer.status}
          </p>
        ))}
      <PaneToolsContext.Provider value={viewerTools}>
        <Suspense fallback={<Spinner label={`Opening ${file.path}…`} />}>
          {body()}
        </Suspense>
      </PaneToolsContext.Provider>
      <ArtifactRunOutput run={artifact.run} error={artifact.error} />
    </div>
  );
}
