import { useEffect, useMemo, useState } from "react";
import { workflowSchemaClient } from "../lib/workflowSchemaClient";
import Dialog from "../ui/Dialog";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import Spinner from "../ui/Spinner";
import Tag from "../ui/Tag";
import TextField from "../ui/TextField";
import useTabList from "../hooks/useTabList";
import { workbenchErrorMessage } from "../lib/workbenchError";
import type {
  AutoReviewCatalog,
  AutoReviewCatalogGroup,
  AutoReviewCatalogRole,
} from "../lib/reviewCatalogTypes";
import ReportIssueLink from "./ReportIssueLink";

interface Props {
  onClose: () => void;
  initialTab?: CatalogTab;
}

type CatalogTab = "subjects" | "methods";

function matches(role: AutoReviewCatalogRole, query: string): boolean {
  if (!query) return true;
  const searchable = `${role.label} ${role.description}`.toLowerCase();
  return searchable.includes(query);
}

function shortRoleLabel(role: AutoReviewCatalogRole, group?: string): string {
  if (!group) return role.label.replace(/^(Method|Genre) — /, "");
  const prefix = `${group} — `;
  return role.label.startsWith(prefix)
    ? role.label.slice(prefix.length)
    : role.label.replace(/^(Method|Genre) — /, "");
}

function RoleCard({
  role,
  group,
}: {
  role: AutoReviewCatalogRole;
  group?: string;
}) {
  const isFallback = role.level === "discipline" || role.level === "family";
  return (
    <article className="border-b border-line py-2.5">
      <div className="flex items-start justify-between gap-3">
        <h3 className="text-ui-label font-medium text-ink">
          {shortRoleLabel(role, group)}
        </h3>
        {isFallback && <Tag className="shrink-0">General reviewer</Tag>}
      </div>
      <p className="mt-1 text-ui-meta leading-5 text-ink-muted">
        {role.description}
      </p>
    </article>
  );
}

function GroupedTab({
  groups,
  navLabel,
  selectedGroup,
  onSelectGroup,
  hint,
}: {
  groups: AutoReviewCatalogGroup[];
  navLabel: string;
  selectedGroup: string;
  onSelectGroup: (id: string) => void;
  hint?: string;
}) {
  const active =
    groups.find((group) => group.id === selectedGroup) ?? groups[0];
  if (!active) return null;
  return (
    <div className="grid gap-4 md:grid-cols-[13rem_minmax(0,1fr)]">
      <nav
        aria-label={navLabel}
        className="max-h-[58vh] overflow-auto border-r border-line pr-2"
      >
        {groups.map((group) => (
          <button
            key={group.id}
            type="button"
            onClick={() => onSelectGroup(group.id)}
            aria-current={group.id === active.id ? "true" : undefined}
            className={`flex w-full items-center justify-between rounded-ui-sm px-2.5 py-2 text-left text-ui-label ${group.id === active.id ? "ui-selected" : "text-ink-muted hover:bg-sunken"}`}
          >
            <span>{group.label}</span>
            <span className="ml-2 text-ui-meta text-ink-muted">
              {group.roles.length}
            </span>
          </button>
        ))}
      </nav>
      <section aria-label={active.label}>
        <div className="mb-3">
          <h3 className="text-ui-title font-semibold text-ink">
            {active.label}
          </h3>
          {hint && <p className="mt-0.5 text-ui-meta text-ink-muted">{hint}</p>}
        </div>
        <div className="grid gap-x-6 xl:grid-cols-2">
          {active.roles.map((role) => (
            <RoleCard key={role.id} role={role} group={active.label} />
          ))}
        </div>
      </section>
    </div>
  );
}

export default function AutoReviewCatalogDialog({
  onClose,
  initialTab = "subjects",
}: Props) {
  const [catalog, setCatalog] = useState<AutoReviewCatalog | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<CatalogTab>(initialTab);
  const [query, setQuery] = useState("");
  const [selectedDiscipline, setSelectedDiscipline] = useState("");
  const [selectedFamily, setSelectedFamily] = useState("");

  useEffect(() => {
    let stale = false;
    workflowSchemaClient
      .catalog()
      .then((value) => {
        if (stale) return;
        setCatalog(value);
        setSelectedDiscipline(value.disciplines[0]?.id ?? "");
        setSelectedFamily(value.methodFamilies[0]?.id ?? "");
      })
      .catch((caught) => {
        if (!stale) setError(workbenchErrorMessage(caught));
      });
    return () => {
      stale = true;
    };
  }, []);

  const normalizedQuery = query.trim().toLowerCase();
  const filterGroups = (groups: AutoReviewCatalogGroup[]) =>
    groups
      .map((group) => ({
        ...group,
        roles: group.roles.filter((role) => matches(role, normalizedQuery)),
      }))
      .filter((group) => group.roles.length > 0);
  const matchingDisciplines = useMemo(
    () => (catalog && normalizedQuery ? filterGroups(catalog.disciplines) : []),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [catalog, normalizedQuery],
  );
  const matchingFamilies = useMemo(
    () =>
      catalog && normalizedQuery ? filterGroups(catalog.methodFamilies) : [],
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [catalog, normalizedQuery],
  );

  const tabs = useTabList<CatalogTab>(["subjects", "methods"], tab, setTab);
  const tabButton = (id: CatalogTab, text: string) => (
    <button key={id} {...tabs.tabProps(id)}>
      {text}
    </button>
  );

  return (
    <Dialog
      open
      onClose={onClose}
      size="xl"
      closeOnBackdrop
      closeButton
      closeLabel="Close specialist catalog"
      title="Specialist catalog"
      description={
        <>
          <p>
            Each review chooses 1–2 subject specialists and 1–4 methods
            specialists from this list.
          </p>
          {catalog && (
            <p className="mt-1 text-ui-meta text-ink-muted">
              {catalog.disciplines.length} discipline
              {catalog.disciplines.length === 1 ? "" : "s"} ·{" "}
              {catalog.subjectCount} subject roles · {catalog.methodCount}{" "}
              method roles in {catalog.methodFamilies.length} families
            </p>
          )}
        </>
      }
      toolbar={
        <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <div className="ui-tabs" role="tablist" aria-label="Specialist type">
            {tabButton(
              "subjects",
              `Subjects${catalog ? ` (${catalog.subjectCount})` : ""}`,
            )}
            {tabButton(
              "methods",
              `Methods${catalog ? ` (${catalog.methodCount})` : ""}`,
            )}
          </div>
          <TextField
            label="Search specialists"
            hideLabel
            data-autofocus
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Search roles and review focus…"
            className="w-full sm:max-w-xs"
          />
        </div>
      }
      footer={
        <Button variant="primary" onClick={onClose}>
          Done
        </Button>
      }
    >
      {!catalog && !error && <Spinner label="Loading specialist catalog…" />}
      {error && (
        <Notice tone="error" role="alert">
          Couldn't load the specialist catalog. {error}
          <ReportIssueLink />
        </Notice>
      )}
      {catalog && (
        <div {...tabs.panelProps(tab)} className="outline-none">
          {catalog && tab === "subjects" && !normalizedQuery && (
            <GroupedTab
              groups={catalog.disciplines}
              navLabel="Academic disciplines"
              selectedGroup={selectedDiscipline}
              onSelectGroup={setSelectedDiscipline}
            />
          )}
          {catalog && tab === "subjects" && normalizedQuery && (
            <SearchGroupResults
              groups={matchingDisciplines}
              onClear={() => setQuery("")}
            />
          )}

          {catalog && tab === "methods" && !normalizedQuery && (
            <GroupedTab
              groups={catalog.methodFamilies}
              navLabel="Method categories"
              selectedGroup={selectedFamily}
              onSelectGroup={setSelectedFamily}
              hint="A general reviewer covers methods without a matching specialist."
            />
          )}
          {catalog && tab === "methods" && normalizedQuery && (
            <SearchGroupResults
              groups={matchingFamilies}
              onClear={() => setQuery("")}
            />
          )}
        </div>
      )}
    </Dialog>
  );
}

function SearchGroupResults({
  groups,
  onClear,
}: {
  groups: AutoReviewCatalogGroup[];
  onClear: () => void;
}) {
  if (groups.length === 0)
    return (
      <EmptyState
        title="No matches."
        description="No specialists match this search."
        action={<Button onClick={onClear}>Clear search</Button>}
      />
    );
  return (
    <div className="space-y-5">
      {groups.map((group) => (
        <section key={group.id}>
          <h3 className="mb-1 text-ui-label font-semibold text-ink">
            {group.label}
          </h3>
          <div className="grid gap-x-6 md:grid-cols-2 xl:grid-cols-3">
            {group.roles.map((role) => (
              <RoleCard key={role.id} role={role} group={group.label} />
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}
