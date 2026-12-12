// Select by source identity, not row position. Deferral and incoming
// updates can reorder or remove a row while its details are open.
import { useRef, useState } from "react";
import { exhibitFile, producerOf } from "../../../lib/project-map/derive";
import { Icon } from "../../../ui/icons";
import {
  Attention,
  Changes,
  PaperHeader,
  PaperTools,
  PickUp,
} from "./Sections";
import type { LayoutProps } from "./useOverviewData";

export default function ActionInbox(props: LayoutProps) {
  const { model, open, act } = props;
  const [selection, setSelection] = useState<string>();
  const inspector = useRef<HTMLElement>(null);
  const select = (id: string) => {
    setSelection(id);
    // In a narrow split the inspector follows the list vertically.
    inspector.current?.scrollIntoView?.({ block: "nearest" });
  };
  const choices = [...model.due.slice(0, 3), ...model.activity.slice(0, 3)];
  const item = choices.find((row) => row.id === selection) ?? choices[0];
  const exhibit = model.reading.map?.exhibits.find(
    (e) => "output:" + e.id === item?.id,
  );
  const producer = exhibit && producerOf(exhibit);
  const file = exhibit && exhibitFile(exhibit);
  const action = item?.action;
  const isChange = model.activity.some((row) => row.id === item?.id);
  return (
    <>
      <PaperHeader {...props} />
      {item ? (
        <div className="ov-inbox">
          <div className="ov-queue">
            <Attention {...props} onSelect={select} selected={item.id} />
            <Changes {...props} onSelect={select} selected={item.id} />
          </div>
          <section
            ref={inspector}
            className="ov-inspector"
            aria-label="Selected item"
            aria-live="polite"
          >
            <span className="overview-meta">
              {isChange
                ? "Since your last visit"
                : exhibit
                  ? "Tables & figures"
                  : "Attention"}
            </span>
            <h2>{item.text}</h2>
            {item.detail && <p>{item.detail}</p>}
            {exhibit && (
              <div className="ov-evidence">
                <strong>
                  {exhibit.caption || exhibit.label || exhibit.path}
                </strong>
                {file && <p>{file.path}</p>}
                {producer && (
                  <button
                    type="button"
                    className="ov-row"
                    onClick={() =>
                      act({
                        kind: "file",
                        label: "Open script",
                        location: {
                          path: producer.script,
                          line: producer.line,
                        },
                      })
                    }
                  >
                    <Icon name="code" />
                    <span>
                      {producer.script} · line {producer.line}
                    </span>
                    <Icon name="chevron-right" />
                  </button>
                )}
                {exhibit.state.because &&
                  exhibit.state.because !== producer?.script && (
                    <p>
                      Changed since this output was written ·{" "}
                      {exhibit.state.because}
                    </p>
                  )}
              </div>
            )}
            <div className="overview-actions">
              {action && (
                <button
                  type="button"
                  className="ui-button ui-button--primary ui-button--sm"
                  onClick={() => act(action)}
                >
                  {action.label}
                </button>
              )}
              {isChange && (
                <button
                  type="button"
                  className="ui-button ui-button--sm"
                  onClick={() => open("since")}
                >
                  Inspect changes
                </button>
              )}
              {action?.kind !== "ask" && (
                <button
                  type="button"
                  className="ui-button ui-button--sm"
                  onClick={() =>
                    act({
                      kind: "ask",
                      label: "Ask",
                      prompt: [
                        "Help me assess this project item.",
                        item.text,
                        item.detail,
                        exhibit?.caption,
                        producer?.script,
                      ]
                        .filter(Boolean)
                        .join("\n"),
                    })
                  }
                >
                  Ask about this
                </button>
              )}
            </div>
          </section>
        </div>
      ) : model.attention.length ? (
        <Attention {...props} />
      ) : (
        <div className="ov-empty">No items need your attention.</div>
      )}
      <PickUp {...props} inline />
      <PaperTools {...props} inline />
    </>
  );
}
