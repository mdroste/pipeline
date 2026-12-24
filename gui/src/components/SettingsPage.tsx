import PageHeader from "../ui/PageHeader";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { SettingsNavigation } from "./settings/SettingsNavigation";
import {
  useSettingsDraft,
  type SystemChange,
} from "./settings/useSettingsDraft";
import {
  type Section,
  type SettingsSection,
  sectionForTarget,
  SECTION_INFO,
  PROVIDER_LINKS,
  WORKFLOW_LINKS,
  focusSettingsTarget,
} from "./settings/navigation";
export type { SettingsSection } from "./settings/navigation";
import {
  SettingsCard,
  ProviderHeader,
  SectionHeader,
  Toggle,
} from "./settings/controls";
import {
  ModelDefaultsSection,
  WorkflowSection,
} from "./settings/WorkflowDefaults";
import {
  LocalProviderSection,
  ProvidersSection,
} from "./settings/ProviderSettings";
import { ExtractionSection } from "./settings/PdfExtractionSettings";
import PangramSettings from "./settings/PangramSettings";
import { RunRetention } from "./settings/HistorySettings";
import {
  AppearanceSettings,
  EditorSettings,
  StartupSettings,
  ConversationBehavior,
} from "./settings/PreferenceSettings";
import ConversationTitleSettings from "./settings/ConversationTitleSettings";
import AboutYouSettings from "./settings/AboutYouSettings";
import NotificationSettings from "./settings/NotificationSettings";
import AdvancedSettings from "./settings/AdvancedSettings";
import AppVersionSettings from "./settings/AppVersionSettings";
import ConnectionStatus from "./settings/ConnectionStatus";
import DefaultModelSettings from "./settings/DefaultModelSettings";
import {
  SettingsOperations,
  ReviewSaveState,
  ReviewSaveFeedback,
  type SaveState,
} from "./settings/SaveState";
import {
  searchSettings,
  settingsSearchEntries,
  type SettingsSearchEntry,
} from "./settings/search";
import { useParserControls } from "./settings/useParserControls";
import { confirmDiscardSettings } from "./settings/discardChanges";
import type { DepsReport, Settings } from "../lib/settingsTypes";
import type { ThemePreference } from "../lib/theme";
import { useAppPreferences } from "../lib/appPreferences";
import { router } from "../lib/router";
import StorageSettings from "./StorageSettings";
import DropboxSyncSettings from "./sync/DropboxSyncSettings";
import WorkspaceResearchDataSettings from "./WorkspaceResearchDataSettings";
import "./SettingsPage.css";
import ReportIssueLink from "./ReportIssueLink";
import { Button, EmptyState, Notice, Skeleton } from "../ui";

const ConnectionSettings = lazy(() =>
  import("./dashboard/Sources").then((m) => ({
    default: m.ConnectionSettings,
  })),
);

interface Props {
  onClose: () => void;
  onDirtyChange?: (dirty: boolean) => void;
  showBack?: boolean | string;
  theme: ThemePreference;
  onThemeChange: (theme: ThemePreference) => void;
  /** `change` is absent when the caller cannot tell what changed. */
  onSystemChange?: (change?: SystemChange) => void;
  onOpenDiagnostics?: () => void;
  initialSection?: SettingsSection;
  targetId?: string;
  navigationKey?: number;
  dependencies?: DepsReport | null;
}

const STORED_KEY_LABELS: Record<string, string> = {
  anthropic: "Anthropic",
  openai: "OpenAI",
  google: "Google",
  local: "local server",
};

export default function SettingsPage({
  onClose,
  onDirtyChange,
  showBack = true,
  theme,
  onThemeChange,
  onSystemChange,
  onOpenDiagnostics,
  initialSection = "general",
  targetId,
  navigationKey = 0,
  dependencies,
}: Props) {
  const draft = useSettingsDraft(onSystemChange);
  const {
    settings,
    setSettings: setReviewSettings,
    loading,
    loadError,
    retryLoad,
    saving,
    saved,
    dirty,
    saveError,
    warnings,
    undecryptableKeys,
    discardStoredKey,
    retrySave,
    providerCatalogs,
  } = draft;
  const {
    catalogs,
    catalogLoading,
    catalogBlocked,
    discoveryInputChanged,
    loadCatalog,
  } = providerCatalogs;
  const [storageSaving, setStorageSaving] = useState(false);
  const [researchDataSaving, setResearchDataSaving] = useState(false);
  const [operations, setOperations] = useState<Record<string, SaveState>>({});
  const reportOperation = useCallback(
    (id: string, state: SaveState | null) =>
      setOperations((old) => {
        const next = { ...old };
        if (state) next[id] = state;
        else delete next[id];
        return next;
      }),
    [],
  );
  const [section, setSection] = useState<Section>(
    sectionForTarget(initialSection, targetId),
  );
  const [query, setQuery] = useState("");
  const [destination, setDestination] = useState<string | undefined>();
  const [focusKey, setFocusKey] = useState(0);
  const [saveScope, setSaveScope] = useState("");
  const parserControls = useParserControls(query.trim().length > 0);
  const lastFocusedCard = useRef("");
  const sectionRef = useRef(section);
  const sectionUnfinishedRef = useRef(false);
  const leaveSectionRef = useRef(async () => true);
  const setSettings = (next: Settings) => {
    const card = document.activeElement?.closest(".settings-card");
    setSaveScope(card?.id || lastFocusedCard.current);
    setReviewSettings(next);
  };
  const contentRef = useRef<HTMLDivElement>(null);
  const preferences = useAppPreferences();
  const operationPending = Object.values(operations).some(
    (state) => state.pending,
  );
  const operationDirty = Object.values(operations).some((state) => state.dirty);
  const activeSave =
    saving || storageSaving || researchDataSaving || operationPending;
  const savePending = dirty || operationDirty || activeSave;
  useEffect(() => {
    onDirtyChange?.(savePending);
  }, [onDirtyChange, savePending]);
  useEffect(() => () => onDirtyChange?.(false), [onDirtyChange]);
  useEffect(() => {
    const next = sectionForTarget(initialSection, targetId);
    const open = () => {
      setSection(next);
      setQuery("");
      setDestination(
        targetId ??
          (
            {
              extraction: "workflow-extraction",
              llm: "workflow-models",
              workspace: "workspace-provider",
              "api-keys": "anthropic-provider",
            } as Partial<Record<SettingsSection, string>>
          )[initialSection],
      );
      setFocusKey((key) => key + 1);
    };
    if (next === sectionRef.current || !sectionUnfinishedRef.current) {
      open();
      return;
    }
    // A sidebar or shortcut link stays on this page, so the app's leave guard
    // lets it through; only this section's guard protects what is unfinished.
    let current = true;
    void leaveSectionRef.current().then((allowed) => {
      if (!current) return;
      if (allowed) open();
      else
        void router.navigate({ page: "settings", section: sectionRef.current });
    });
    return () => {
      current = false;
    };
  }, [initialSection, targetId, navigationKey]);
  useEffect(() => {
    if (loading || !destination) return;
    const frame = requestAnimationFrame(() => focusSettingsTarget(destination));
    return () => cancelAnimationFrame(frame);
  }, [loading, section, destination, focusKey]);
  const sectionUnfinished =
    storageSaving || researchDataSaving || operationPending || operationDirty;
  const canLeaveSection = async () =>
    !sectionUnfinished || (await confirmDiscardSettings());
  sectionRef.current = section;
  sectionUnfinishedRef.current = sectionUnfinished;
  leaveSectionRef.current = canLeaveSection;
  const selectSection = async (next: Section, target?: string) => {
    if (next !== section && !(await canLeaveSection())) return;
    setSection(next);
    setQuery("");
    setDestination(target);
    setFocusKey((key) => key + 1);
    if (contentRef.current) contentRef.current.scrollTop = 0;
  };
  // Leaving runs the app's navigation guard, which asks once about changes
  // that have not finished saving (onDirtyChange reports them).
  const handleClose = () => onClose();
  const navigation = (status: ReactNode = null) => (
    <SettingsNavigation
      section={section}
      query={query}
      onQueryChange={setQuery}
      selectSection={(next) => void selectSection(next)}
      showBack={showBack}
      handleClose={handleClose}
      status={status}
    />
  );
  const pageInfo = SECTION_INFO[section];
  const heading = (
    <div className="settings-page-heading">
      <PageHeader
        variant="standard"
        title={pageInfo.title}
        description={pageInfo.description}
      />
    </div>
  );
  const saveState = {
    dirty,
    pending: saving,
    pendingCredentials: draft.pendingCredentials,
    error: saveError ? `Couldn’t save settings: ${saveError}` : null,
    saved,
    retry: retrySave,
    scope: saveScope,
  };
  // While settings load, or when they can't, the page keeps the same frame
  // as the loaded page, so nothing jumps when the content arrives.
  if (loading || loadError || !settings)
    return (
      <SettingsOperations.Provider value={reportOperation}>
        <ReviewSaveState.Provider value={saveState}>
          <div data-testid="settings-page" className="settings-shell">
            {navigation()}
            <div ref={contentRef} className="settings-content">
              {null}
              <div>
                {heading}
                <div className="settings-page-body">
                  {loading ? (
                    <div className="settings-card">
                      <Skeleton label="Loading settings…" lines={5} />
                    </div>
                  ) : (
                    <Notice
                      tone="error"
                      role="alert"
                      title="Couldn’t load settings."
                      action={
                        <>
                          <Button size="sm" onClick={() => void retryLoad()}>
                            Retry
                          </Button>
                          {onOpenDiagnostics && (
                            <Button size="sm" onClick={onOpenDiagnostics}>
                              Open diagnostics
                            </Button>
                          )}
                        </>
                      }
                    >
                      <p>{loadError || "Settings are unavailable."}</p>
                      <ReportIssueLink />
                    </Notice>
                  )}
                </div>
              </div>
            </div>
          </div>
        </ReviewSaveState.Provider>
      </SettingsOperations.Provider>
    );
  // An empty query matches nothing, so skip building every entry.
  const results = query.trim()
    ? searchSettings(
        settingsSearchEntries(settings, preferences, theme, parserControls),
        query,
      )
    : [];
  const openResult = (entry: SettingsSearchEntry) =>
    void selectSection(entry.section, entry.target);
  return (
    <SettingsOperations.Provider value={reportOperation}>
      <ReviewSaveState.Provider value={saveState}>
        <div data-testid="settings-page" className="settings-shell">
          {navigation(
            saveError ? (
              <span className="settings-error">
                Couldn’t save some settings.{" "}
                <Button size="sm" onClick={retrySave}>
                  Retry
                </Button>
              </span>
            ) : activeSave ? (
              "Saving…"
            ) : savePending ? (
              "Unsaved changes"
            ) : null,
          )}
          <div
            ref={contentRef}
            className="settings-content"
            onFocusCapture={(event) => {
              const card = event.target.closest(".settings-card");
              if (card?.id) lastFocusedCard.current = card.id;
            }}
          >
            {/* One slot, so the section page below keeps its place in the
                tree from the loading frame onward. */}
            {query.trim() ? (
              <>
                <div className="settings-page-heading">
                  <PageHeader variant="standard" title="Search results" />
                </div>
                <div className="settings-page-body settings-search-results">
                  <p role="status" className="settings-row-description">
                    {results.length}{" "}
                    {results.length === 1 ? "setting" : "settings"} found.
                  </p>
                  {results.map((entry) => (
                    <button
                      type="button"
                      key={`${entry.section}:${entry.target}`}
                      onClick={() => openResult(entry)}
                      className="settings-search-result"
                    >
                      <span>
                        <strong>{entry.label}</strong>
                        <span className="block settings-row-description">
                          {SECTION_INFO[entry.section].title} ·{" "}
                          {entry.description}
                        </span>
                      </span>
                      <span className="settings-search-value">
                        {entry.value}
                      </span>
                    </button>
                  ))}
                  {!results.length && (
                    <EmptyState
                      title="No matches."
                      description="Try “API key”, “font”, “backup”, or “PDF”."
                      action={
                        <Button onClick={() => setQuery("")}>
                          Clear search
                        </Button>
                      }
                    />
                  )}
                </div>
              </>
            ) : null}
            <div hidden={Boolean(query.trim())}>
              {heading}
              {(section === "providers" || section === "workflow") && (
                <nav
                  className="settings-jump-nav"
                  aria-label={`${pageInfo.title} sections`}
                >
                  {(section === "workflow"
                    ? WORKFLOW_LINKS
                    : PROVIDER_LINKS
                  ).map((link) => (
                    <button
                      type="button"
                      key={link.id}
                      onClick={() => focusSettingsTarget(link.id)}
                    >
                      {link.label}
                    </button>
                  ))}
                </nav>
              )}
              {/* A key that no longer decrypts blocks reviews until it is
                  discarded, so its button outlasts the load warnings. */}
              {(warnings.length > 0 || undecryptableKeys.length > 0) && (
                <Notice
                  tone="warning"
                  role="alert"
                  className="settings-load-warning"
                  action={undecryptableKeys.map((provider) => (
                    <Button
                      key={provider}
                      size="sm"
                      onClick={() => void discardStoredKey(provider)}
                    >
                      Discard stored {STORED_KEY_LABELS[provider] ?? provider}{" "}
                      key
                    </Button>
                  ))}
                >
                  {warnings.map((warning, i) => (
                    <p key={i}>{warning}</p>
                  ))}
                  {warnings.length > 0 ? (
                    <p>
                      If you change a setting, these values replace your
                      settings file.
                    </p>
                  ) : (
                    <p>
                      A stored API key can’t be decrypted on this computer.
                      Reviews that use it fail until you discard it and enter
                      the key again.
                    </p>
                  )}
                  <ReportIssueLink />
                </Notice>
              )}
              <div className="settings-page-body">
                {section === "general" && (
                  <>
                    <SettingsCard id="appearance-settings">
                      <AppearanceSettings
                        theme={theme}
                        onThemeChange={onThemeChange}
                      />
                    </SettingsCard>
                    <SettingsCard id="editor-settings">
                      <EditorSettings />
                    </SettingsCard>
                    <SettingsCard id="startup-settings">
                      <StartupSettings />
                    </SettingsCard>
                  </>
                )}
                {section === "connections" && (
                  <div id="dashboard-connections" tabIndex={-1}>
                    <Suspense
                      fallback={
                        <div className="settings-card">
                          <Skeleton label="Loading Dashboard sources…" />
                        </div>
                      }
                    >
                      <ConnectionSettings />
                    </Suspense>
                  </div>
                )}
                {section === "about" && <AboutYouSettings />}
                {section === "conversations" && (
                  <>
                    <SettingsCard id="conversation-behavior">
                      <ConversationBehavior />
                    </SettingsCard>
                    <SettingsCard id="conversation-naming">
                      <ConversationTitleSettings />
                    </SettingsCard>
                  </>
                )}
                {section === "providers" && (
                  <>
                    <SettingsCard id="default-model">
                      <DefaultModelSettings
                        settings={settings}
                        setSettings={setSettings}
                        catalogs={catalogs}
                        catalogBlocked={catalogBlocked}
                        dependencies={dependencies}
                      />
                      <ReviewSaveFeedback />
                    </SettingsCard>
                    <ProvidersSection
                      settings={settings}
                      setSettings={setSettings}
                      onCodexAccountChange={() => {
                        void loadCatalog("codex", settings, true);
                        void draft.followDefault();
                      }}
                      onCodexStatusChange={onSystemChange}
                      catalogs={catalogs}
                      catalogLoading={catalogLoading}
                      catalogBlocked={catalogBlocked}
                      loadCatalog={loadCatalog}
                      dependencies={dependencies}
                    />
                    <SettingsCard id="local-provider">
                      <ProviderHeader
                        name="Local server"
                        description="Ollama, LM Studio, llama.cpp, or another OpenAI-compatible server."
                      >
                        <ConnectionStatus
                          provider="local"
                          settings={settings}
                          catalog={catalogs.local}
                          loading={catalogLoading.local}
                          blocked={catalogBlocked.local}
                          onCheck={() => loadCatalog("local", settings, true)}
                        />
                      </ProviderHeader>
                      <LocalProviderSection
                        settings={settings}
                        setSettings={setSettings}
                        catalogs={catalogs}
                        catalogBlocked={catalogBlocked}
                        catalogLoading={catalogLoading}
                        discoveryInputChanged={discoveryInputChanged}
                        loadCatalog={loadCatalog}
                      />
                      <ReviewSaveFeedback />
                    </SettingsCard>
                  </>
                )}
                {section === "workflow" && (
                  <>
                    <SettingsCard id="workflow-models">
                      <ModelDefaultsSection
                        settings={settings}
                        setSettings={setSettings}
                        catalogs={catalogs}
                        dependencies={dependencies}
                      />
                      <ReviewSaveFeedback />
                    </SettingsCard>
                    <SettingsCard id="workflow-execution">
                      <WorkflowSection
                        settings={settings}
                        setSettings={setSettings}
                      />
                      <ReviewSaveFeedback />
                    </SettingsCard>
                    <SettingsCard id="workflow-extraction">
                      <ExtractionSection
                        settings={settings}
                        setSettings={setSettings}
                        onSystemChange={onSystemChange}
                        knownControls={parserControls}
                      />
                      <ReviewSaveFeedback />
                    </SettingsCard>
                    <SettingsCard id="pangram-account">
                      <PangramSettings />
                    </SettingsCard>
                    <SettingsCard id="review-comparison">
                      <SectionHeader title="Revision comparison" />
                      <Toggle
                        label="Compare with the previous report"
                        description="When this workflow has reviewed the document before, list the concerns that were addressed, remain, or are new. This uses one extra model call."
                        checked={settings.auto_revision_reconciliation}
                        onChange={(value) =>
                          setSettings({
                            ...settings,
                            auto_revision_reconciliation: value,
                          })
                        }
                      />
                      <ReviewSaveFeedback />
                    </SettingsCard>
                    <SettingsCard id="workflow-history">
                      <SectionHeader
                        title="Review history"
                        description="Limits for completed reviews and their files."
                      />
                      <RunRetention
                        settings={settings}
                        setSettings={setSettings}
                      />
                      <ReviewSaveFeedback />
                    </SettingsCard>
                  </>
                )}
                {section === "storage" && (
                  <>
                    <StorageSettings onSavingChange={setStorageSaving} />
                    <DropboxSyncSettings />
                    <WorkspaceResearchDataSettings
                      expanded
                      onSavingChange={setResearchDataSaving}
                    />
                  </>
                )}
                {section === "notifications" && (
                  <SettingsCard id="notifications-preferences">
                    <NotificationSettings />
                  </SettingsCard>
                )}
                {section === "advanced" && (
                  <AdvancedSettings
                    settings={settings}
                    setSettings={setSettings}
                  />
                )}
                {section === "pipeline" && <AppVersionSettings />}
              </div>
            </div>
          </div>
        </div>
      </ReviewSaveState.Provider>
    </SettingsOperations.Provider>
  );
}
