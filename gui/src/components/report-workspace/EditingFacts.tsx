/** Details for an edit list: what the editors were asked for, what they read,
 * and the caveats they recorded. The report itself shows only the edits. */
import type { EditSet } from "../../lib/reviewTypes";
import { DetailHeading, FactRow } from "./DetailParts";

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

export default function EditingFacts({ set }: { set: EditSet }) {
  const { audience, style, reviewed, not_read, caveats } = set.brief;
  return (
    <section aria-labelledby="report-editing-heading" className="mt-6">
      <DetailHeading id="report-editing-heading">Editing</DetailHeading>
      <dl>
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
      </dl>
    </section>
  );
}
