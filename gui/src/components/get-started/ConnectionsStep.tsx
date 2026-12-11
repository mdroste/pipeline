import type { DepsReport } from "../../lib/settingsTypes";
import { Button } from "../../ui";
import { connectionRows, connectionSummary, savedApiProviders } from "./guide";
import type { GuideStatus } from "./useGuideStatus";

/** Read-only connection overview; every change happens in Settings. */
export default function ConnectionsStep({
  dependencies,
  dependenciesLoading,
  onCheckDependencies,
  onOpenConnections,
  status: {
    account,
    accountError,
    settings,
    apiCheck,
    verifyApiKeys,
    reload: load,
  },
  headingId,
}: {
  dependencies: DepsReport | null;
  dependenciesLoading: boolean;
  onCheckDependencies: () => void;
  onOpenConnections: (target?: string) => void;
  status: GuideStatus;
  headingId: string;
}) {
  const rows = connectionRows({
    dependencies,
    dependenciesLoading,
    account,
    accountError,
    apiCheck,
    settings,
  });

  return (
    <section aria-labelledby={headingId} className="space-y-4">
      <div>
        <h3
          id={headingId}
          tabIndex={-1}
          className="text-ui-body font-semibold outline-none"
        >
          Models
        </h3>
        <p className="mt-1 text-ui-label text-ink-muted">
          Reviews and conversations run on your own model accounts. Connect one
          of these; you can add others later.
        </p>
      </div>
      <p
        role="status"
        className="rounded-ui-md bg-sunken px-3 py-2 text-ui-label"
      >
        {connectionSummary(rows)}
      </p>
      <ul aria-label="Model connections" className="space-y-2">
        {rows.map((row) => (
          <li
            key={row.id}
            className="flex flex-wrap items-start gap-x-3 gap-y-2 rounded-ui-md border border-line px-3 py-2.5"
          >
            <div className="min-w-[12rem] flex-1">
              <p className="text-ui-label font-medium">{row.name}</p>
              <p className="text-ui-meta text-ink-muted">{row.use}</p>
              <p className="mt-0.5 text-ui-meta">
                <span className="font-medium">{row.status}</span>
                {row.detail && (
                  <span className="text-ink-muted"> · {row.detail}</span>
                )}
              </p>
            </div>
            {row.id === "api" &&
              settings &&
              savedApiProviders(settings).length > 0 && (
                <Button disabled={apiCheck?.checking} onClick={verifyApiKeys}>
                  {apiCheck?.checking
                    ? "Checking API keys…"
                    : "Verify API keys"}
                </Button>
              )}
            <Button
              aria-label={
                row.tone === "error"
                  ? `Retry ${row.name} status`
                  : `${row.tone === "ok" ? "Manage" : "Connect"} ${row.name} in Settings`
              }
              onClick={() => {
                if (row.tone === "error") {
                  onCheckDependencies();
                  load();
                } else onOpenConnections(row.target);
              }}
            >
              {row.tone === "error"
                ? "Retry"
                : row.tone === "ok"
                  ? "Manage"
                  : "Connect"}
            </Button>
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          disabled={dependenciesLoading}
          onClick={() => {
            onCheckDependencies();
            load();
          }}
        >
          {dependenciesLoading ? "Checking…" : "Check again"}
        </Button>
        <Button variant="link" onClick={() => onOpenConnections()}>
          Open Settings → Models
        </Button>
      </div>
    </section>
  );
}
