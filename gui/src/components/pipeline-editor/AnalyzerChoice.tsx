import { useEffect, useState } from "react";
import Checkbox from "../../ui/Checkbox";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import {
  listAnalyzers,
  standsAlone,
  type AnalyzerInfo,
} from "../../lib/analyzers";
import ReportIssueLink from "../ReportIssueLink";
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
        Couldn't load Pipeline checks. {error}
        <ReportIssueLink />
      </Notice>
    );
  }
  if (!analyzers) {
    return <Spinner label="Loading checks…" />;
  }
  return (
    <div className="space-y-3">
      <p className="text-xs leading-5 text-ink-muted">
        Pipeline checks run on this computer and make no model call. Their
        results can feed later steps or serve as this Review&apos;s findings.
      </p>
      <div role="radiogroup" aria-label="Pipeline check" className="space-y-2">
        {analyzers.map((info) => {
          const checked =
            value?.info.id === info.id && value.info.version === info.version;
          return (
            <label
              key={`${info.id}@${info.version}`}
              className={`flex cursor-pointer items-start gap-2.5 rounded-lg border p-3 ${
                checked
                  ? "border-ink bg-sunken"
                  : "border-line hover:border-line-strong"
              }`}
            >
              <input
                type="radio"
                name="pipeline-check"
                checked={checked}
                onChange={() =>
                  onChange({ info, network: value?.network ?? false })
                }
                className="mt-0.5"
              />
              <span>
                <span className="block text-xs font-medium text-ink">
                  {info.label}
                </span>
                <span className="mt-0.5 block text-ui-meta leading-relaxed text-ink-muted">
                  {info.description}
                </span>
                <span className="mt-1 block text-ui-meta text-ink-muted">
                  Reads: {info.reads.join("; ")}
                </span>
              </span>
            </label>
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
