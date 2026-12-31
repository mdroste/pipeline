import { useEffect, useRef, useState } from "react";
import useReopenCount from "../../hooks/useReopenCount";
import { deskClient, type DeskRecord } from "../../lib/deskClient";
import {
  projectIntegrations,
  type CheckPolicy,
} from "../../lib/projectIntegrations";
import { studioClient } from "../../lib/studioClient";
import { dateTimeLabel } from "../../lib/time";
import {
  Button,
  Checkbox,
  EmptyState,
  Fact,
  Facts,
  Fold,
  TextField,
} from "../../ui";
import SaveFeedback from "../SaveFeedback";
import { CopyDetails } from "../research-studio/shared";
import { useStudioAction } from "../research-studio/useStudioAction";
import ActionError from "./ActionError";
import {
  checkFindings,
  checkOutcome,
  type CitationResult,
} from "./citationCheck";
import { useComposerRequest } from "./composerRequest";
import { Card, muted } from "./shared";
import useSaveFeedback from "./useSaveFeedback";

const UNSET: CheckPolicy = {
  enabled: false,
  sourcePath: "main.tex",
  bibliographies: ["references.bib"],
};

/**
 * The citation-key check in Project settings: the files it compares, when it
 * runs, and its past results. The Checks page runs it and shows the latest
 * result. Opening this never runs a check.
 */
export default function ProjectChecks({
  workspaceId,
  active = true,
}: {
  workspaceId: string;
  /** False while this retained view is hidden; showing it again reads the
   * settings. */
  active?: boolean;
}) {
  const [saved, setSaved] = useState<CheckPolicy>(UNSET);
  // The researcher's edits; null while they match what was read.
  const [draft, setDraft] = useState<CheckPolicy | null>(null);
  // Null until the settings are read, 0 when none were saved yet.
  const [revision, setRevision] = useState<number | null>(null);
  const [history, setHistory] = useState<DeskRecord<CitationResult>[] | null>(
    null,
  );
  const [showHistory, setShowHistory] = useState(false);
  const { error, run } = useStudioAction();
  const past = useStudioAction();
  const save = useSaveFeedback();
  const policy = draft ?? saved;
  const changed =
    draft !== null && JSON.stringify(draft) !== JSON.stringify(saved);
  const load = async () => {
    const [record] = await studioClient.records(workspaceId, "check_policy");
    setSaved(record?.body ?? UNSET);
    setRevision(record?.revision ?? 0);
  };
  const reopened = useReopenCount(active);
  useEffect(() => {
    if (active) void run(load);
  }, [workspaceId, reopened]);
  const loadPast = () =>
    void past.run(async () =>
      setHistory(
        await deskClient.records<CitationResult>(workspaceId, "check_receipt"),
      ),
    );
  useEffect(() => {
    if (active && showHistory) loadPast();
  }, [workspaceId, reopened, showHistory]);

  // Check settings on the Checks page leads here.
  const root = useRef<HTMLDivElement>(null);
  const source = useRef<HTMLInputElement>(null);
  const [asked, setAsked] = useState(false);
  useComposerRequest(
    workspaceId,
    "citation-check",
    () => setAsked(true),
    active,
  );
  useEffect(() => {
    // Once the form is read, or couldn't be.
    if (!asked || (revision === null && !error)) return;
    setAsked(false);
    root.current?.scrollIntoView?.({ block: "start" });
    source.current?.focus({ preventScroll: true });
  }, [asked, revision, error]);

  const write = () =>
    void save.run(async () => {
      try {
        const next = await projectIntegrations.saveCheckPolicy(
          workspaceId,
          revision ?? 0,
          {
            ...policy,
            bibliographies: policy.bibliographies
              .map((path) => path.trim())
              .filter(Boolean),
          },
        );
        setSaved(next.body);
        setRevision(next.revision);
        setDraft((current) => (current === draft ? null : current));
      } catch (cause) {
        // Another window may have saved first. Read its version, so Retry
        // saves over what is there now.
        await load().catch(() => undefined);
        throw cause;
      }
    });
  return (
    <div ref={root}>
      <Card title="Citation check">
        <p className={muted}>
          Checks for missing and duplicate citation keys on this computer. No
          model or network access needed.
        </p>
        <ActionError
          lead="Couldn’t load the check settings."
          error={error}
          retry={() => void run(load)}
        />
        {revision !== null && (
          <>
            <TextField
              ref={source}
              label="TeX source"
              value={policy.sourcePath}
              onChange={(event) =>
                setDraft({ ...policy, sourcePath: event.target.value })
              }
            />
            <TextField
              multiline
              label="Bibliographies (one project path per line)"
              value={policy.bibliographies.join("\n")}
              onChange={(event) =>
                setDraft({
                  ...policy,
                  bibliographies: event.target.value.split("\n"),
                })
              }
            />
            <Checkbox
              label="Check after saving one of these files in Pipeline"
              checked={policy.enabled}
              onChange={(enabled) => setDraft({ ...policy, enabled })}
            />
            <div>
              <Button
                disabled={save.feedback.pending || (!changed && revision > 0)}
                onClick={write}
              >
                Save check settings
              </Button>
              <SaveFeedback {...save.feedback} dirty={changed} retry={write} />
            </div>
          </>
        )}
        <Fold title="Past results" onToggle={setShowHistory}>
          <ActionError
            lead="Couldn’t load the past results."
            error={past.error}
            retry={loadPast}
          />
          {history?.length === 0 && (
            <EmptyState compact title="No results yet." />
          )}
          {history?.map((receipt) => (
            <Fold
              key={receipt.id}
              title={checkOutcome(receipt.body.outcome)}
              detail={dateTimeLabel(receipt.createdAt)}
            >
              <Facts>
                <Fact label="TeX source">{receipt.body.sourcePath}</Fact>
                {receipt.body.details.versions && (
                  <Fact label="Bibliographies">
                    {Object.keys(receipt.body.details.versions)
                      .filter((path) => path !== receipt.body.sourcePath)
                      .join(", ")}
                  </Fact>
                )}
                <Fact label="Result">
                  {checkFindings(receipt.body).map((line) => (
                    <p key={line}>{line}</p>
                  ))}
                </Fact>
              </Facts>
              <CopyDetails value={receipt.body} />
            </Fold>
          ))}
        </Fold>
      </Card>
    </div>
  );
}
