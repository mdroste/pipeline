import ChoosePassageSource from "./ChoosePassageSource";
import RevisionEditor from "./PassageRevisionEditor";
import { createPortal } from "react-dom";
import { useEffect, useId, useRef, useState } from "react";
import {
  Button,
  EmptyState,
  Notice,
  Select,
  Sheet,
  Skeleton,
  Tooltip,
} from "../../ui";
import {
  locatePassage,
  reviewClient,
  type Comment,
  type MappedPassage,
  type PageAnchor,
  type PassageAnchor,
  type ReviewDocument,
} from "../../lib/passageReview";
import { stageOutputEdits } from "../../lib/stageOutputEdits";
import { studioClient } from "../../lib/studioClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import "./passageReview.css";

export type ReviewIntent = "comment" | "revise" | "source";
export interface PassageRequest<A extends PassageAnchor = PassageAnchor> {
  anchor: A;
  intent: ReviewIntent;
}
interface Props {
  host?: HTMLElement | null;
  initialIntent?: ReviewIntent;
  requested?: PassageRequest | null;
  clearRequest?: () => void;
  readOnly?: boolean;
  document: ReviewDocument;
  selection: PassageAnchor | null;
  text?: string;
  onApply?: (draft: string) => void;
  onReveal: (anchor: PassageAnchor) => void;
  checkpointId?: string | null;
  buffer?: import("../../lib/passageReview").ReviewBuffer;
  findSource?: (anchor: PageAnchor) => Promise<MappedPassage[]>;
  canOpenSource?: (found: MappedPassage) => boolean;
  openSource?: (found: MappedPassage) => void;
  onEdits?: (id: string) => void;
}
export default function PassageReview(props: Props) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <Tooltip label="Comment on or revise source text">
        <Button
          ref={trigger}
          size="sm"
          variant="quiet"
          aria-haspopup="dialog"
          onClick={() => setOpen(true)}
        >
          {props.selection ? "Review passage" : "Comments"}
        </Button>
      </Tooltip>
      {(open || props.requested) && (
        <ReviewSheet
          {...props}
          host={trigger.current?.closest<HTMLElement>(".file-pane,.manuscript")}
          selection={props.requested?.anchor ?? props.selection}
          initialIntent={props.requested?.intent}
          onClose={() => {
            setOpen(false);
            props.clearRequest?.();
          }}
        />
      )}
    </>
  );
}
function location(a: PassageAnchor) {
  return "page" in a ? "Page " + a.page : "Line " + a.line;
}
export function ReviewSheet(props: Props & { onClose: () => void }) {
  const { document: doc, onClose } = props;
  const [target, setTarget] = useState(props.selection);
  const [comments, setComments] = useState<Comment[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [reload, setReload] = useState(0);
  const [note, setNote] = useState("");
  const [message, setMessage] = useState("");
  const [failure, setFailure] = useState("");
  const [busy, setBusy] = useState(false);
  const [matches, setMatches] = useState<MappedPassage[] | null>(null);
  const [chosen, setChosen] = useState<MappedPassage | null>(null);
  const [revising, setRevising] = useState(props.initialIntent === "revise");
  const [revisionBase, setRevisionBase] = useState<string | undefined>(
    props.text,
  );
  const top = useRef<HTMLElement>(null);
  const [offerSource, setOfferSource] = useState(false);
  const [copy, setCopy] = useState("");
  const [draft, setDraft] = useState<string>();
  const [activeId, setActiveId] = useState("");
  useEffect(() => {
    let live = true;
    setLoaded(false);
    reviewClient
      .list(doc)
      .then((rows) => {
        if (live) {
          setComments(rows);
          setLoaded(true);
        }
      })
      .catch((e) => {
        if (live)
          setFailure(`Couldn't load comments. ${workbenchErrorMessage(e)}`);
      });
    return () => {
      live = false;
    };
  }, [doc.workspaceId, doc.key, reload]);
  /** Runs one action; a failure reads "Couldn't <what>. <reason>". */
  const act = async (fn: () => Promise<void>, what = "find the source") => {
    setBusy(true);
    setFailure("");
    setMessage("");
    try {
      await fn();
    } catch (e) {
      setFailure(`Couldn't ${what}. ${workbenchErrorMessage(e)}`);
    } finally {
      setBusy(false);
    }
  };
  const lookup = async (anchor: PageAnchor, requireChoice = false) => {
    setChosen(null);
    setMatches(null);
    setOfferSource(false);
    let found: MappedPassage[];
    try {
      found = await props.findSource!(anchor);
    } catch (error) {
      setOfferSource(true);
      throw error;
    }
    setOfferSource(found.length === 0);
    setMatches(found);
    if (!requireChoice && found.length === 1) setChosen(found[0]);
  };
  const lookupOnOpen = useRef(props.initialIntent === "source");
  useEffect(() => {
    if (
      lookupOnOpen.current &&
      target &&
      "page" in target &&
      props.findSource
    ) {
      lookupOnOpen.current = false;
      void act(() => lookup(target));
    }
  }, [target, props.findSource]);
  const noteField = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (props.initialIntent === "comment") noteField.current?.focus();
  }, [props.initialIntent]);
  const select = (a: PassageAnchor, body: string, id: string) => {
    setDraft(undefined);
    setApplyInBuffer(false);
    setTarget(a);
    setOfferSource(false);
    setChosen(null);
    setMatches(null);
    setRevising(false);
    setFailure("");
    setMessage("");
    setCopy("");
    setActiveId(id);
    requestAnimationFrame(() =>
      top.current?.scrollIntoView?.({ block: "start" }),
    );
    setNote(body);
  };
  const src = target && !("page" in target) ? target : chosen?.anchor;
  const offset =
    src && props.text !== undefined ? locatePassage(props.text, src) : null;
  const savedReplacement =
    draft ?? comments.find((c) => c.id === activeId)?.replacement;
  const pdfOnly =
    target && "page" in target && !chosen && !!target.quote.trim();
  const [applyInBuffer, setApplyInBuffer] = useState(false);
  const buffer =
    chosen &&
    props.buffer?.path === chosen.source.path &&
    props.buffer.checkpoint === chosen.source.checkpointId
      ? props.buffer
      : undefined;
  const canRevise =
    pdfOnly || chosen || (src && offset !== null && props.onApply);
  const [host] = useState(() => props.host);
  const matchesLabel = useId();
  const current = comments.filter((c) => !c.earlier);
  // The place marked on an earlier PDF means nothing on this one.
  const earlier = comments
    .filter((c) => c.earlier)
    .map((c) =>
      "page" in c.anchor
        ? {
            ...c,
            anchor: {
              page: c.anchor.page,
              quote: c.anchor.quote,
              region: null,
            },
          }
        : c,
    );
  const card = (c: Comment) => (
    <article
      key={c.id}
      className="review-comment"
      data-active={activeId === c.id}
    >
      <strong>{location(c.anchor)}</strong>
      {c.anchor.quote && <blockquote>{c.anchor.quote}</blockquote>}
      <p>{c.body}</p>
      {c.replacement != null && (
        <div>
          <strong>Proposed wording</strong>
          <pre>{c.replacement || "(Delete passage)"}</pre>
        </div>
      )}
      <div className="review-actions">
        {!props.readOnly && (
          <Button
            size="sm"
            variant="quiet"
            disabled={busy || revising}
            onClick={() => {
              select(c.anchor, c.body, c.id);
            }}
          >
            Use as guidance
          </Button>
        )}
        <Button
          size="sm"
          variant="quiet"
          disabled={busy || revising}
          onClick={() => {
            props.onReveal(c.anchor);
            onClose();
          }}
        >
          Show passage
        </Button>
      </div>
    </article>
  );
  return createPortal(
    <div className={host ? "passage-host" : "fixed inset-0 z-ui-pane-overlay"}>
      <Sheet open onClose={onClose} title="Comments" width={480}>
        <div className="passage-review">
          <button type="button" className="back-to-passage" onClick={onClose}>
            ← Back to passage
          </button>
          <p className="review-path" title={doc.title}>
            {doc.title}
          </p>
          {props.readOnly ? null : target ? (
            <section ref={top} aria-label="Selected passage">
              <h3>
                {location(target)}
                {chosen && " · " + chosen.source.path}
              </h3>
              {target.quote && (!revising || chosen) && (
                <blockquote>{target.quote}</blockquote>
              )}
              {src && !chosen && offset === null && (
                <p role="status">
                  This passage changed or occurs more than once. Select it again
                  in the editor to revise it.
                </p>
              )}
              {!revising && (
                <>
                  <label>
                    Comment or revision guidance
                    <textarea
                      ref={noteField}
                      disabled={busy}
                      value={note}
                      maxLength={8000}
                      onChange={(e) => setNote(e.target.value)}
                      placeholder="What would you change or remember?"
                    />
                  </label>
                  <div className="review-actions">
                    <Button
                      size="sm"
                      variant="primary"
                      disabled={busy || !note.trim()}
                      onClick={() =>
                        void act(async () => {
                          await reviewClient.add(doc, target, note);
                          setNote("");
                          setMessage("Comment saved.");
                          setReload((n) => n + 1);
                        }, "save the comment")
                      }
                    >
                      Save comment
                    </Button>
                    {canRevise && (
                      <Button
                        size="sm"
                        disabled={busy}
                        onClick={() => {
                          setMessage("");
                          setApplyInBuffer(!!buffer);
                          setRevisionBase(buffer?.text ?? props.text);
                          setRevising(true);
                        }}
                      >
                        {pdfOnly ? "Propose wording" : "Revise passage"}
                      </Button>
                    )}
                    {"page" in target && props.findSource && (
                      <Button
                        size="sm"
                        disabled={busy}
                        onClick={() =>
                          void act(async () => {
                            await lookup(target);
                          })
                        }
                      >
                        {busy && matches === null ? "Working…" : "Find source"}
                      </Button>
                    )}
                  </div>
                </>
              )}
              {matches?.length === 0 && (
                <p role="status">
                  No matching passage in the recorded source files. Try
                  selecting a longer phrase, or rebuild if the source has
                  changed.
                </p>
              )}
              {offerSource &&
                "page" in target &&
                target.quote.trim() &&
                !revising && (
                  <ChoosePassageSource
                    ws={doc.workspaceId}
                    checkpoint={props.checkpointId ?? null}
                    quote={target.quote}
                    onMatches={(found) => {
                      setFailure("");
                      setOfferSource(false);
                      setMatches(found);
                      setChosen(found.length === 1 ? found[0] : null);
                    }}
                  />
                )}
              {matches &&
                (matches.length > 1 || (matches.length === 1 && !chosen)) &&
                !revising && (
                  <div className="review-field">
                    <span id={matchesLabel}>Matching source passages</span>
                    <Select
                      labelledBy={matchesLabel}
                      placeholder="Choose a match…"
                      value={chosen ? String(matches.indexOf(chosen)) : ""}
                      onChange={(value) =>
                        setChosen(matches[Number(value)] ?? null)
                      }
                      options={matches.map((m, i) => ({
                        value: String(i),
                        label: `${m.source.path} · line ${m.anchor.line} · ${m.method}`,
                      }))}
                    />
                  </div>
                )}
              {chosen && !revising && (
                <div className="review-match">
                  <h3>
                    {chosen.source.path} · line {chosen.anchor.line}
                  </h3>
                  <small>{chosen.method}</small>
                  <pre>{chosen.anchor.quote}</pre>
                  {props.openSource &&
                    (props.canOpenSource?.(chosen) ?? true) && (
                      <Button
                        size="sm"
                        className="justify-self-start"
                        onClick={() => {
                          props.openSource!(chosen);
                          onClose();
                        }}
                      >
                        Open source
                      </Button>
                    )}
                </div>
              )}
              {revising && pdfOnly && target && (
                <RevisionEditor
                  source={target.quote}
                  original={target.quote}
                  initialReplacement={savedReplacement}
                  initialGuidance={note}
                  title="Propose PDF wording"
                  applyLabel="Save suggestion"
                  onCancel={() => setRevising(false)}
                  onApply={async (replacement, guidance) => {
                    await reviewClient.add(
                      doc,
                      target,
                      guidance.trim() || "Suggested revision",
                      replacement,
                    );
                    setDraft(undefined);
                    setMessage(
                      "Suggestion saved with this PDF passage. Source unchanged.",
                    );
                    setReload((n) => n + 1);
                    setRevising(false);
                  }}
                />
              )}
              {revising && src && (
                <RevisionEditor
                  source={chosen?.source.content ?? props.text ?? src.quote}
                  original={src.quote}
                  initialReplacement={
                    draft ??
                    (src.quote === target.quote ? savedReplacement : undefined)
                  }
                  initialGuidance={note}
                  applyLabel={
                    chosen && !applyInBuffer
                      ? chosen.source.checkpointId
                        ? "Apply to task draft"
                        : "Stage in Edits"
                      : "Apply to editor"
                  }
                  onCancel={() => setRevising(false)}
                  onRecover={(replacement, guidance) => {
                    setDraft(replacement);
                    setNote(guidance);
                    if ("page" in target && props.findSource) {
                      setRevising(false);
                      setApplyInBuffer(false);
                      void act(() => lookup(target, true));
                    } else if (
                      props.text !== undefined &&
                      locatePassage(props.text, src) !== null
                    ) {
                      setRevisionBase(props.text);
                      setMessage(
                        "Found the passage in the updated editor. Review the wording before applying.",
                      );
                    } else
                      setFailure(
                        "No unique match. Your wording is still here. Copy it before selecting a different passage.",
                      );
                  }}
                  onApply={async (replacement) => {
                    if (chosen && applyInBuffer) {
                      const at = buffer
                        ? locatePassage(buffer.text, src)
                        : null;
                      if (
                        !buffer ||
                        buffer.text !== revisionBase ||
                        at === null
                      )
                        throw new Error(
                          "The source draft changed. Reopen the passage from the editor to revise it.",
                        );
                      buffer.apply(
                        buffer.text.slice(0, at) +
                          replacement +
                          buffer.text.slice(at + src.quote.length),
                      );
                      setMatches(null);
                      setChosen(null);
                      setRevising(false);
                      setMessage(
                        "Applied to the draft. Save to write the file.",
                      );
                      return;
                    }
                    if (chosen) {
                      const f = chosen.source;
                      if (
                        buffer ||
                        f.content.slice(src.start, src.end) !== src.quote
                      )
                        throw new Error(
                          "The working source changed. Find the source again.",
                        );
                      const content =
                        f.content.slice(0, src.start) +
                        replacement +
                        f.content.slice(src.end);
                      if (f.checkpointId) {
                        await studioClient.mutate(doc.workspaceId, {
                          action: "saveText",
                          checkpointId: f.checkpointId,
                          path: f.path,
                          expectedHash: f.hash,
                          content,
                        });
                        setMessage(
                          `Revision saved to the task draft · ${f.path} · ${f.checkpointId}`,
                        );
                      } else {
                        const id = await stageOutputEdits(
                          doc.workspaceId,
                          "Revise passage in " + f.path,
                          [{ source: f, content }],
                        );
                        setCopy(id);
                        setMessage(
                          "Revision staged. Review and apply it in Edits.",
                        );
                      }
                      setMatches(null);
                      setChosen(null);
                    } else {
                      if (
                        props.text !== revisionBase ||
                        offset === null ||
                        props.text === undefined ||
                        !props.onApply
                      )
                        throw new Error(
                          "The source changed. Select the passage again.",
                        );
                      props.onApply(
                        props.text.slice(0, offset) +
                          replacement +
                          props.text.slice(offset + src.quote.length),
                      );
                      setTarget(null);
                      setMessage(
                        "Applied to the draft. Save to write the file.",
                      );
                    }
                    setDraft(undefined);
                    setRevising(false);
                  }}
                />
              )}
            </section>
          ) : (
            <p>Select text in the editor to comment on or revise a passage.</p>
          )}
          {message && (
            <p role="status">
              {message}{" "}
              {copy && props.onEdits && (
                <Button
                  size="sm"
                  variant="link"
                  onClick={() => {
                    props.onEdits!(copy);
                    onClose();
                  }}
                >
                  Assistant edits
                </Button>
              )}
            </p>
          )}
          {failure && (
            <Notice
              tone="error"
              role="alert"
              action={
                !loaded && (
                  <Button
                    size="sm"
                    onClick={() => {
                      setFailure("");
                      setReload((n) => n + 1);
                    }}
                  >
                    Retry
                  </Button>
                )
              }
            >
              {failure}
            </Notice>
          )}
          <section aria-label="Saved comments">
            <h3>All comments{loaded && " (" + current.length + ")"}</h3>
            {!loaded && !failure && (
              <Skeleton label="Loading comments…" lines={2} />
            )}
            {loaded && !comments.length && (
              <EmptyState compact title="No comments yet." />
            )}
            {current.map(card)}
          </section>
          {earlier.length > 0 && (
            <section aria-label="Comments from earlier versions">
              <h3>From earlier versions ({earlier.length})</h3>
              {earlier.map(card)}
            </section>
          )}
        </div>
      </Sheet>
    </div>,
    host ?? window.document.body,
  );
}
