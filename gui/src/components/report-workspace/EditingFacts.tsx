/** Details for an edit list: how the reader did on its test, what the editors
 * were asked for, what they read, the caveats they recorded, and the AI wording
 * the author used. The report itself shows only the edits. */
import { useRef, useState } from "react";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import { copyText } from "../../lib/clipboard";
import {
  disclosureSentence,
  JOURNAL_RULES,
  modelSentences,
  readerTestLine,
  usedLine,
  writingModel,
} from "../../lib/disclosure";
import { inForce } from "../../lib/reading";
import type { EditSet } from "../../lib/reviewTypes";
import type { RunProvenance } from "../../lib/runProvenance";
import Button from "../../ui/Button";
import TextField from "../../ui/TextField";
import { notify } from "../DialogService";
import { DetailHeading, FactRow } from "./DetailParts";
import useSavedNotes from "./useSavedNotes";

function Lines({ items }: { items: string[] }) {
  return (
    <ul className="space-y-1">
      {items.map((item) => (
        <li className="break-words" key={item}>
          {item}
        </li>
      ))}
    </ul>
  );
}

function Disclosure({
  sentences,
  model,
}: {
  sentences: number;
  model: string;
}) {
  // What the author typed stays when they decide on more edits.
  const [draft, setDraft] = useState<string | null>(null);
  const text = draft ?? disclosureSentence(sentences, model);
  return (
    <FactRow label="Disclosure">
      <div className="max-w-2xl">
        <p>{usedLine(sentences)}</p>
        <TextField
          className="mt-2"
          label="Disclosure sentence"
          hideLabel
          multiline
          rows={2}
          value={text}
          onChange={(event) => setDraft(event.target.value)}
        />
        <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-2">
          <Button
            size="sm"
            disabled={!text.trim()}
            onClick={() => void copyText(text.trim(), "disclosure")}
          >
            Copy
          </Button>
          <span className="flex flex-wrap items-center gap-x-3 text-ink-muted">
            Journal rules
            {JOURNAL_RULES.map(({ name, url }) => (
              <Button
                key={name}
                size="sm"
                variant="link"
                onClick={() =>
                  void openUrl(url).catch(() =>
                    notify(`Couldn’t open the ${name} page.`),
                  )
                }
              >
                {name} <span aria-hidden="true">↗</span>
              </Button>
            ))}
          </span>
        </div>
      </div>
    </FactRow>
  );
}

export default function EditingFacts({
  set,
  provenance,
}: {
  set: EditSet;
  provenance: Pick<RunProvenance, "run_id" | "usage" | "step_usage">;
}) {
  const { audience, style, reviewed, not_read, caveats } = set.brief;
  const test = set.reading?.test;
  const section = useRef<HTMLElement>(null);
  // Reviews from before the reader show no disclosure, so they need no notes.
  const notes = useSavedNotes(test ? provenance.run_id : null, section);
  const sentences = modelSentences(set.edits, inForce(set, notes));
  return (
    <section
      ref={section}
      aria-labelledby="report-editing-heading"
      className="mt-6"
    >
      <DetailHeading id="report-editing-heading">Editing</DetailHeading>
      <dl>
        {test && (
          <FactRow label="Reader test">
            <p>{readerTestLine(test)}</p>
            {test.passed && (
              <p className="mt-1">
                A verdict is one model’s reading. It can’t show who wrote a
                passage. Light editing by AI usually can’t be seen.
              </p>
            )}
          </FactRow>
        )}
        {audience && <FactRow label="Audience">{audience}</FactRow>}
        {style && <FactRow label="Style">{style}</FactRow>}
        {!!reviewed?.length && (
          <FactRow label="Read">
            <Lines items={reviewed} />
          </FactRow>
        )}
        {!!not_read?.length && (
          <FactRow label="Not read">
            <Lines items={not_read} />
          </FactRow>
        )}
        {!!caveats?.length && (
          <FactRow label="Caveats">
            <Lines items={caveats} />
          </FactRow>
        )}
        {test && sentences > 0 && (
          <Disclosure sentences={sentences} model={writingModel(provenance)} />
        )}
      </dl>
    </section>
  );
}
