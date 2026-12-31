import { useEffect, useState } from "react";
import Checkbox from "../../ui/Checkbox";
import Notice from "../../ui/Notice";
import Radio from "../../ui/Radio";
import Spinner from "../../ui/Spinner";
import {
  listAnalyzers,
  standsAlone,
  type AnalyzerInfo,
} from "../../lib/analyzers";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export interface AnalyzerSelection {
  info: AnalyzerInfo;
  network: boolean;
}

/** Network disclosure for an analyzer that can contact outside services. */
export function NetworkDisclosure({
  info,
  enabled,
  onChange,
}: {
  info: AnalyzerInfo;
  enabled: boolean;
  onChange: (enabled: boolean) => void;
}) {
  if (info.networkServices.length === 0) return null;
  const services = info.networkServices.join(" and ");
  return (
    <Notice tone="warning">
      <Checkbox
        label={`Look up at ${services}`}
        description={`Sends: ${info.networkPayload} Without lookups, the check runs only local tests on this computer.`}
        checked={enabled}
        onChange={onChange}
      />
    </Notice>
  );
}

/** Lists the Pipeline checks a workflow can run, for the Add Step dialog. */
export default function AnalyzerChoice({
  value,
  onChange,
}: {
  value: AnalyzerSelection | null;
  onChange: (selection: AnalyzerSelection) => void;
}) {
  const [analyzers, setAnalyzers] = useState<AnalyzerInfo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let stale = false;
    listAnalyzers()
      .then((items) => {
        if (!stale) setAnalyzers(items.filter(({ id }) => !standsAlone(id)));
      })
      .catch((caught) => {
        if (!stale) setError(workbenchErrorMessage(caught));
      });
    return () => {
      stale = true;
    };
  }, []);

  if (error) {
    return (
      <Notice tone="error" role="alert">
        Couldn’t load Pipeline checks. {error}
      </Notice>
    );
  }
  if (!analyzers) {
    return <Spinner label="Loading checks…" />;
  }
  return (
    <div className="space-y-3">
      <p className="text-ui-meta leading-5 text-ink-muted">
        Pipeline checks run on this computer and make no model call. Their
        results can feed later steps or serve as this Review’s findings.
      </p>
      <div
        role="radiogroup"
        aria-label="Pipeline check"
        className="space-y-2.5"
      >
        {analyzers.map((info) => {
          const id = `${info.id}@${info.version}`;
          return (
            <Radio
              key={id}
              name="pipeline-check"
              value={id}
              checked={
                value?.info.id === info.id &&
                value.info.version === info.version
              }
              onChange={() =>
                onChange({ info, network: value?.network ?? false })
              }
              label={info.label}
              description={
                <>
                  {info.description}
                  <span className="block">Reads: {info.reads.join("; ")}</span>
                </>
              }
            />
          );
        })}
      </div>
      {value && (
        <NetworkDisclosure
          info={value.info}
          enabled={value.network}
          onChange={(network) => onChange({ ...value, network })}
        />
      )}
    </div>
  );
}
