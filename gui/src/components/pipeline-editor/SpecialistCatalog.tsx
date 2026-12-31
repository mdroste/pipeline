import { useEffect, useId, useState, type Ref } from "react";
import { workflowSchemaClient } from "../../lib/workflowSchemaClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type {
  AutoReviewCatalog,
  AutoReviewCatalogGroup,
  AutoReviewCatalogRole,
} from "../../lib/reviewCatalogTypes";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import SegmentedControl from "../../ui/SegmentedControl";
import Spinner from "../../ui/Spinner";
import Tag from "../../ui/Tag";
import TextField from "../../ui/TextField";

export type SpecialistKind = "subjects" | "methods";

/** The catalog and what is shown of it. One owner per dialog; its controls
 *  and its list are drawn apart, since the controls stay fixed. */
export function useSpecialistCatalog({
  kind: initialKind = "subjects",
  discipline = "",
  active = true,
}: {
  kind?: SpecialistKind;
  /** The discipline to open on, when the catalog has it. */
  discipline?: string;
  /** False puts off loading until the catalog is shown. */
  active?: boolean;
} = {}) {
  const [catalog, setCatalog] = useState<AutoReviewCatalog | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [kind, setKind] = useState<SpecialistKind>(initialKind);
  const [query, setQuery] = useState("");
  const [group, setGroup] = useState({ subjects: discipline, methods: "" });

  const wanted = active && !catalog;
  useEffect(() => {
    if (!wanted) return;
    let stale = false;
    setError(null);
    workflowSchemaClient
      .catalog()
      .then((value) => {
        if (!stale) setCatalog(value);
      })
      .catch((caught) => {
        if (!stale) setError(workbenchErrorMessage(caught));
      });
    return () => {
      stale = true;
    };
  }, [wanted, attempt]);

  return {
    catalog,
    error,
    retry: () => setAttempt((current) => current + 1),
    kind,
    setKind,
    query,
    setQuery,
    group: group[kind],
    setGroup: (id: string) =>
      setGroup((current) => ({ ...current, [kind]: id })),
  };
}

type SpecialistCatalogState = ReturnType<typeof useSpecialistCatalog>;

/** Subjects or methods, and the search. */
export function SpecialistCatalogControls({
  state,
  searchRef,
  autoFocus = false,
}: {
  state: SpecialistCatalogState;
  searchRef?: Ref<HTMLInputElement>;
  /** Put the dialog's first focus in the search. */
  autoFocus?: boolean;
}) {
  const { catalog, kind, setKind, query, setQuery } = state;
  return (
    <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <SegmentedControl<SpecialistKind>
        label="Specialist type"
        value={kind}
        onChange={setKind}
        options={[
          {
            value: "subjects",
            label: `Subjects${catalog ? ` (${catalog.subjectCount})` : ""}`,
          },
          {
            value: "methods",
            label: `Methods${catalog ? ` (${catalog.methodCount})` : ""}`,
          },
        ]}
      />
      <TextField
        ref={searchRef}
        label="Search specialists"
        hideLabel
        data-autofocus={autoFocus || undefined}
        type="search"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        placeholder="Search e.g. macro, causal, proof…"
        className="w-full sm:max-w-xs"
      />
    </div>
  );
}

function matches(role: AutoReviewCatalogRole, query: string): boolean {
  return `${role.label} ${role.description}`.toLowerCase().includes(query);
}

function shortLabel(role: AutoReviewCatalogRole, group: string): string {
  const prefix = `${group} — `;
  return role.label.startsWith(prefix)
    ? role.label.slice(prefix.length)
    : role.label.replace(/^(Method|Genre) — /, "");
}

interface Choice {
  selectedId: string;
  onSelect: (role: AutoReviewCatalogRole) => void;
}

/** One specialist: a row to read, or with `choice` a row to choose. */
function Specialist({
  role,
  group,
  choice,
}: {
  role: AutoReviewCatalogRole;
  group: string;
  choice?: Choice;
}) {
  const descriptionId = useId();
  const Name = choice ? "span" : "h4";
  const Text = choice ? "span" : "p";
  const selected = choice?.selectedId === role.id;
  const content = (
    <>
      <span className="flex items-start justify-between gap-3">
        <Name className="text-ui-label font-medium text-ink">
          {shortLabel(role, group)}
        </Name>
        {(role.level === "discipline" || role.level === "family") && (
          <Tag>General reviewer</Tag>
        )}
      </span>
      <Text
        id={descriptionId}
        className="mt-1 block text-ui-meta leading-5 font-normal text-ink-muted"
      >
        {role.description}
        {selected && (
          <span className="mt-1 block">Out of scope: {role.exclusions}</span>
        )}
      </Text>
    </>
  );
  if (!choice)
    return <article className="border-b border-line py-2.5">{content}</article>;
  return (
    <button
      type="button"
      aria-label={role.label}
      aria-describedby={descriptionId}
      aria-pressed={selected}
      onClick={() => choice.onSelect(role)}
      className={`block w-full border-b border-line px-2.5 py-2.5 text-left ${selected ? "ui-selected" : "hover:bg-sunken"}`}
    >
      {content}
    </button>
  );
}

function Specialists({
  group,
  choice,
}: {
  group: AutoReviewCatalogGroup;
  choice?: Choice;
}) {
  return (
    <section aria-label={group.label}>
      <SectionHeading level={3} className="mb-1">
        {group.label}
      </SectionHeading>
      <div className="grid grid-cols-[repeat(auto-fill,minmax(min(16rem,100%),1fr))] items-start gap-x-6">
        {group.roles.map((role) => (
          <Specialist
            key={role.id}
            role={role}
            group={group.label}
            choice={choice}
          />
        ))}
      </div>
    </section>
  );
}

/** The catalog's specialists by discipline or method, or those that match the
 *  search. Pass `choice` where one is picked. */
export default function SpecialistCatalogList({
  state,
  choice,
}: {
  state: SpecialistCatalogState;
  choice?: Choice;
}) {
  const { catalog, error, retry, kind, query, setQuery, setGroup } = state;
  if (error)
    return (
      <Notice
        tone="error"
        role="alert"
        action={
          <Button size="sm" onClick={retry}>
            Retry
          </Button>
        }
      >
        Couldn’t load the specialist catalog. {error}
      </Notice>
    );
  if (!catalog) return <Spinner label="Loading specialist catalog…" />;

  const groups =
    kind === "subjects" ? catalog.disciplines : catalog.methodFamilies;
  const search = query.trim().toLowerCase();
  if (search) {
    const found = groups
      .map((group) => ({
        ...group,
        roles: group.roles.filter((role) => matches(role, search)),
      }))
      .filter((group) => group.roles.length > 0);
    if (!found.length)
      return (
        <EmptyState
          title="No matches."
          action={<Button onClick={() => setQuery("")}>Clear search</Button>}
        />
      );
    return (
      <div className="space-y-5">
        {found.map((group) => (
          <Specialists key={group.id} group={group} choice={choice} />
        ))}
      </div>
    );
  }

  const shown = groups.find((group) => group.id === state.group) ?? groups[0];
  if (!shown) return null;
  return (
    <div className="grid gap-4 md:grid-cols-[13rem_minmax(0,1fr)]">
      <nav
        aria-label={
          kind === "subjects" ? "Academic disciplines" : "Method categories"
        }
        className="max-h-[50vh] overflow-auto border-r border-line pr-2"
      >
        {groups.map((group) => (
          <button
            key={group.id}
            type="button"
            onClick={() => setGroup(group.id)}
            aria-current={group.id === shown.id ? "true" : undefined}
            className="ui-row flex w-full items-center justify-between rounded-ui-sm px-2.5 py-1.5 text-left text-ui-label"
          >
            <span>{group.label}</span>
            <span className="ml-2 text-ui-meta text-ink-muted">
              {group.roles.length}
            </span>
          </button>
        ))}
      </nav>
      <Specialists group={shown} choice={choice} />
    </div>
  );
}
