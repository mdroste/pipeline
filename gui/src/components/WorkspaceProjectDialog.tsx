import { useProjectEnvironment } from "../lib/projectEnvironment";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import AssistantAccessChoice, {
  isAssistantAccess,
  type AssistantAccess,
} from "./AssistantAccessChoice";
import {
  documentTypes,
  documentExtensions,
  documentRole,
  type DocumentType,
} from "../lib/documentTypes";
import { workbenchErrorMessage } from "../lib/workbenchError";
import type { Workspace } from "../lib/workbench/sessionTypes";
import { primaryButton } from "../ui/classes";
import { Button, Dialog, Notice, Select, TextField } from "../ui";
import ReportIssueLink from "./ReportIssueLink";
import { appEvents } from "../lib/appEvents";
import DiscoverOutputs from "./project-surface/DiscoverOutputs";

const basename = (path: string) =>
  path
    .replace(/[\\/]+$/, "")
    .split(/[\\/]/)
    .pop() || path;

/** A failure in the dialog: what failed and the reason. */
interface CreateError {
  lead: string;
  detail: string;
}

/**
 * One-step project creation: a name, folder and assistant access, plus an
 * optional paper. Each step is recorded so a retry after a partial failure
 * does not create a second project or import the paper twice.
 *
 * It is a ui/Dialog. Inside the project tutorial (embeddedDialogs) the
 * tutorial owns focus and background isolation, so the same form renders in
 * place, in the same frame, as a group the tutorial can point at.
 */
export default function WorkspaceProjectDialog({
  onClose,
  onCreated,
  initialFolder,
}: {
  onClose: () => void;
  onCreated: (workspace: Workspace) => Promise<void>;
  initialFolder?: string | null;
}) {
  const {
    workspaceClient,
    researchClient,
    harnessClient,
    choose: open,
    embeddedDialogs,
  } = useProjectEnvironment();
  const [name, setName] = useState(
    initialFolder ? basename(initialFolder) : "",
  );
  const [folder, setFolder] = useState<string | null>(initialFolder ?? null);
  const [discover, setDiscover] = useState(false);
  const [paper, setPaper] = useState<string | null>(null);
  const [documentType, setDocumentType] = useState<DocumentType>("paper");
  const [access, setAccess] = useState<AssistantAccess>("inspect");
  const accessChosen = useRef(false);
  const accessSaved = useRef(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CreateError | null>(null);
  const created = useRef<Workspace | null>(null);
  const paperImported = useRef(false);
  const titleId = useId();
  const documentTypeId = useId();
  const fail = (lead: string, cause: unknown) =>
    setError({ lead, detail: workbenchErrorMessage(cause) });

  // Start from the global default; the choice made here is saved to the project.
  useEffect(() => {
    let stale = false;
    void Promise.resolve()
      .then(() => harnessClient.getWorkspaceConfig(null))
      .then(({ body }) => {
        if (!stale && !accessChosen.current && isAssistantAccess(body.mode))
          setAccess(body.mode);
      })
      .catch(() => undefined);
    return () => {
      stale = true;
    };
  }, [harnessClient]);

  const chooseFolder = async () => {
    const selected = await open({ directory: true, multiple: false });
    if (typeof selected === "string") {
      setFolder(selected);
      if (!name.trim()) setName(basename(selected));
    }
  };
  const choosePaper = async () => {
    const selected = await open({
      multiple: false,
      filters: [{ name: "Document", extensions: documentExtensions }],
    });
    if (typeof selected === "string") {
      setPaper(selected);
      if (/\.pptx$/i.test(selected)) setDocumentType("slides");
      if (!name.trim()) setName(basename(selected).replace(/\.[^.]+$/, ""));
    }
  };
  const create = async () => {
    const trimmed = name.trim();
    if (!trimmed || !folder || busy) return;
    setBusy(true);
    setError(null);
    try {
      let workspace = created.current;
      if (!workspace) {
        workspace = (
          await workspaceClient.createWorkspace({
            name: trimmed,
            root: folder,
            operationId: `create-workspace-${crypto.randomUUID()}`,
          })
        ).record;
        created.current = workspace;
        if (!embeddedDialogs) appEvents.emit("projects-changed", {});
      }
      if (!accessSaved.current) {
        const config = await harnessClient.getWorkspaceConfig(workspace.id);
        await harnessClient.saveWorkspaceConfig({
          workspaceId: workspace.id,
          expectedRevision: config.revision,
          body: { ...config.body, mode: access },
          operationId: `project-access-${crypto.randomUUID()}`,
        });
        accessSaved.current = true;
      }
      if (paper && !paperImported.current) {
        await researchClient.importPaper({
          workspaceId: workspace.id,
          paperId: null,
          title: basename(paper).replace(/\.[^.]+$/, ""),
          role: documentRole(documentType),
          documentType,
          path: paper,
          operationId: `import-paper-${crypto.randomUUID()}`,
        });
        paperImported.current = true;
      }
      if (!embeddedDialogs) {
        setDiscover(true);
        return;
      }
      await onCreated(workspace);
    } catch (cause) {
      setError(
        created.current
          ? {
              lead: `Couldn't finish setting up “${created.current.name}”.`,
              detail: `The project was created and saved. ${workbenchErrorMessage(cause)}`,
            }
          : {
              lead: "Couldn't create the project.",
              detail: workbenchErrorMessage(cause),
            },
      );
    } finally {
      setBusy(false);
    }
  };
  /** Opens a project whose later setup steps failed, reporting a failure here. */
  const openAnyway = async () => {
    const workspace = created.current;
    if (!workspace || busy) return;
    // The earlier error stays up, with this button, until the open settles.
    setBusy(true);
    try {
      await onCreated(workspace);
    } catch (cause) {
      setError({
        lead: `Couldn't open “${workspace.name}”.`,
        detail: `The project was created. ${workbenchErrorMessage(cause)}`,
      });
    } finally {
      setBusy(false);
    }
  };

  if (discover && created.current) {
    const workspace = created.current;
    return (
      <DiscoverOutputs
        workspaceId={workspace.id}
        connected
        onDone={async (first) => {
          if (first) {
            try {
              sessionStorage.setItem(
                "pipeline.openFile." + workspace.id,
                JSON.stringify({ path: first }),
              );
            } catch {
              /* Files still opens normally. */
            }
          }
          await onCreated(workspace);
        }}
      />
    );
  }
  const title = created.current ? "Project created" : "New project";
  const submit = (event: { preventDefault: () => void }) => {
    event.preventDefault();
    void create();
  };
  const fields = (
    <div className="space-y-4">
      <TextField
        data-autofocus
        label="Project name"
        value={name}
        onChange={(event) => setName(event.target.value)}
        placeholder="e.g. Monetary policy and inequality"
        disabled={busy || Boolean(created.current)}
      />
      <div className="text-ui-label">
        <span className="ui-field-label block">
          Folder <span className="text-ink-muted">(required)</span>
        </span>
        <div className="mt-1 flex flex-wrap items-center gap-2">
          <Button
            disabled={busy || Boolean(created.current?.root)}
            onClick={() =>
              void chooseFolder().catch((cause) =>
                fail("Couldn't choose the folder.", cause),
              )
            }
          >
            Choose folder…
          </Button>
          <span
            className={`min-w-0 text-ink-muted ${folder ? "flex-1 truncate focus:whitespace-normal focus:break-all" : "basis-full"}`}
            title={folder ?? undefined}
            tabIndex={folder && !busy ? 0 : undefined}
          >
            {folder ?? "Research folder or an existing local Git repository."}
          </span>
          {folder && !created.current?.root && (
            <Button
              size="sm"
              variant="link"
              disabled={busy}
              onClick={() => setFolder(null)}
            >
              Clear
            </Button>
          )}
        </div>
      </div>
      <AssistantAccessChoice
        value={access}
        onChange={(value) => {
          accessChosen.current = true;
          setAccess(value);
        }}
        disabled={busy || accessSaved.current}
        hint="Change this in Project settings, or override it for a conversation in Assistant settings."
      />
      <details
        open={embeddedDialogs || undefined}
        className="border-t border-line pt-3 text-ui-label"
      >
        <summary className="cursor-pointer break-words">
          {paper
            ? `Document · ${basename(paper)}`
            : "Add a document (optional)"}
        </summary>
        <div className="mt-1 flex flex-wrap items-center gap-2">
          <Button
            disabled={busy || paperImported.current}
            onClick={() =>
              void choosePaper().catch((cause) =>
                fail("Couldn't choose the document.", cause),
              )
            }
          >
            Choose file…
          </Button>
          <span
            className={`min-w-0 text-ink-muted ${paper ? "flex-1 truncate focus:whitespace-normal focus:break-all" : "basis-full"}`}
            title={paper ?? undefined}
            tabIndex={paper && !busy ? 0 : undefined}
          >
            {paper
              ? basename(paper)
              : "Choose a PDF, Word document, PowerPoint deck, LaTeX or Typst source, or text file. You can add more later."}
          </span>
          {paper && !paperImported.current && (
            <Button
              size="sm"
              variant="link"
              disabled={busy}
              onClick={() => setPaper(null)}
            >
              Clear
            </Button>
          )}
        </div>
        {paper && (
          <div className="mt-3">
            <span id={documentTypeId} className="ui-field-label block">
              Document type
            </span>
            <Select
              labelledBy={documentTypeId}
              className="mt-1 w-full"
              value={documentType}
              disabled={busy || paperImported.current}
              onChange={setDocumentType}
              options={documentTypes.map((item) => ({
                value: item.id,
                label: item.label,
              }))}
            />
          </div>
        )}
      </details>
      {error && (
        <Notice tone="error" role="alert" title={error.lead}>
          {error.detail}
          <ReportIssueLink />
        </Notice>
      )}
    </div>
  );
  const footer: ReactNode = (
    <>
      {created.current && error && (
        <Button
          className="mr-auto"
          disabled={busy}
          onClick={() => void openAnyway()}
        >
          Open project anyway
        </Button>
      )}
      <Button disabled={busy} onClick={onClose}>
        {created.current ? "Done" : "Cancel"}
      </Button>
      {/* No type attribute: the project tutorial points at the submit button
          as button:not([type]). */}
      <button
        className={primaryButton}
        disabled={!name.trim() || !folder || busy}
      >
        {busy ? "Creating…" : created.current ? "Retry" : "Create project"}
      </button>
    </>
  );
  if (embeddedDialogs)
    return (
      <div
        data-project-tour="create"
        role="group"
        aria-labelledby={titleId}
        aria-busy={busy}
        className="fixed inset-0 z-ui-dialog flex items-center justify-center bg-[var(--ui-scrim)] p-4"
        onPointerDown={(event) => {
          if (event.target === event.currentTarget && !busy) onClose();
        }}
      >
        <form
          className="ui-overlay-frame ui-dialog ui-dialog--sm"
          onSubmit={submit}
        >
          <header className="ui-dialog-header">
            <h2 id={titleId} className="ui-dialog-title">
              {title}
            </h2>
          </header>
          <div className="ui-dialog-body">{fields}</div>
          <footer className="ui-dialog-footer">{footer}</footer>
        </form>
      </div>
    );
  return (
    <Dialog
      open
      size="sm"
      title={title}
      onClose={onClose}
      dismissible={!busy}
      inertBackground
      onSubmit={submit}
      footer={footer}
    >
      {fields}
    </Dialog>
  );
}
