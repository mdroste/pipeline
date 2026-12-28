import { useEffect, useMemo, useState } from "react";
import { workflowProfileClient } from "../lib/workflowProfileClient";
import { workflowSchemaClient } from "../lib/workflowSchemaClient";
import type { PipelineConfig, ProfileSummary } from "../lib/workflowTypes";
import { router } from "../lib/router";
import { workbenchErrorMessage } from "../lib/workbenchError";
import {
  cloneGalleryConfig,
  WORKFLOW_GALLERY,
  type WorkflowGalleryItem,
} from "../lib/workflowGallery";
import PageHeader from "../ui/PageHeader";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import { MenuItem } from "../ui/Menu";
import { ContextMenu, useContextMenu } from "../ui/ContextMenu";
import ReportIssueLink from "./ReportIssueLink";
import { uniqueProfileName } from "../lib/profileNames";
import { requestDesign } from "./pipeline-editor/designRequest";

interface Props {
  /** Called when a workflow becomes the one New review uses. */
  onInstalled: (config: PipelineConfig) => void;
}

/** Ready-made workflows. Adding one copies it into your workflows and
 * leaves New review's workflow alone; "Use for a new review" then opens New
 * review with the copy selected. */
export default function WorkflowGalleryPage({ onInstalled }: Props) {
  const [profiles, setProfiles] = useState<ProfileSummary[]>([]);
  const [category, setCategory] = useState("All");
  const [installing, setInstalling] = useState<string | null>(null);
  const [copies, setCopies] = useState<Record<string, ProfileSummary>>({});
  const [announcement, announce] = useState("");
  const [using, setUsing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const menu = useContextMenu<WorkflowGalleryItem>();
  const previouslyInstalled = (item: WorkflowGalleryItem) =>
    profiles.some(
      (profile) =>
        profile.name === item.name || profile.name.startsWith(`${item.name} (`),
    );
  const target = menu.target;
  const addLabel = (item: WorkflowGalleryItem) =>
    previouslyInstalled(item) ? "Add another copy" : "Add workflow";

  useEffect(() => {
    workflowProfileClient
      .profiles()
      .then(setProfiles)
      .catch((caught) => setError(workbenchErrorMessage(caught)));
  }, []);

  const categories = useMemo(
    () => ["All", ...new Set(WORKFLOW_GALLERY.map((item) => item.category))],
    [],
  );
  const visible =
    category === "All"
      ? WORKFLOW_GALLERY
      : WORKFLOW_GALLERY.filter((item) => item.category === category);

  const install = async (item: WorkflowGalleryItem) => {
    if (installing) return;
    setInstalling(item.id);
    announce("");
    setError(null);
    let created: ProfileSummary | null = null;
    try {
      const name = uniqueProfileName(item.name, profiles);
      created = await workflowProfileClient.create({ name });
      const config = cloneGalleryConfig(item);
      if (!config.orientation_schema) {
        const surveyName =
          config.extraction?.input_mode === "folder"
            ? "orientation_folder"
            : "orientation";
        const defaults = await workflowSchemaClient.orientationDefaults({
          name: surveyName,
        });
        config.orientation_schema = defaults.schema;
      }
      await workflowProfileClient.save({ config, profileId: created.id });
      setProfiles((current) => [...current, created!]);
      const copy = created;
      setCopies((old) => ({ ...old, [item.id]: copy }));
      announce("Added “" + copy.name + "” to your workflows.");
    } catch (caught) {
      if (created) {
        await workflowProfileClient
          .remove({ id: created.id })
          .catch(() => undefined);
      }
      setError(`Couldn't add the workflow. ${workbenchErrorMessage(caught)}`);
    } finally {
      setInstalling(null);
    }
  };

  const chooseForReview = async (profile: ProfileSummary) => {
    setUsing(true);
    setError(null);
    try {
      const config = await workflowProfileClient.switch({ id: profile.id });
      onInstalled(config);
      await router.navigate({ page: "main" });
    } catch (caught) {
      setError(
        `Couldn't use the workflow for a new review. ${workbenchErrorMessage(caught)}`,
      );
    } finally {
      setUsing(false);
    }
  };

  return (
    <div className="ui-page ui-page--index">
      <PageHeader title="Workflow gallery" variant="compact" />

      {error && (
        <Notice tone="error" role="alert" className="mb-6">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      <span role="status" className="sr-only">
        {announcement}
      </span>
      <div className="ui-page-toolbar">
        <div className="ui-page-tabs" aria-label="Workflow categories">
          {categories.map((value) => (
            <button
              type="button"
              key={value}
              aria-pressed={category === value}
              onClick={() => setCategory(value)}
            >
              {value}
            </button>
          ))}
        </div>
      </div>

      <div className="grid gap-4 md:grid-cols-2">
        {visible.map((item) => {
          const installed = copies[item.id];
          return (
            <article
              key={item.id}
              // Guided setup links focus a template card by this id.
              id={`gallery-${item.id}`}
              tabIndex={-1}
              aria-labelledby={`gallery-${item.id}-name`}
              onContextMenu={menu.onContextMenu(item)}
              onKeyDown={(event) => menu.onMenuKey(item, event)}
              className="ui-page-card flex flex-col"
            >
              <p className="text-ui-meta text-ink-muted">{item.category}</p>
              <h2
                id={`gallery-${item.id}-name`}
                className="mt-1 text-ui-title font-semibold"
              >
                {item.name}
              </h2>
              <p className="mt-2 text-ui-label">{item.outcome}</p>
              <p className="mt-2 text-ui-label text-ink-muted">
                <span className="font-medium text-ink">Inputs · </span>
                {item.inputs}
              </p>
              <details className="mt-3 text-ui-label text-ink-muted">
                <summary className="cursor-pointer">Example</summary>
                <p className="mt-2">{item.description}</p>
              </details>
              <div className="mt-auto flex flex-wrap items-center justify-end gap-2 pt-4">
                {installed ? (
                  <>
                    <Button
                      size="sm"
                      disabled={using}
                      onClick={() => {
                        requestDesign(installed.id);
                        void router.navigate({ page: "pipeline" });
                      }}
                    >
                      Open in designer
                    </Button>
                    <Button
                      size="sm"
                      variant="primary"
                      disabled={using}
                      onClick={() => void chooseForReview(installed)}
                    >
                      Use for a new review
                    </Button>
                  </>
                ) : (
                  <Button
                    size="sm"
                    disabled={installing !== null || using}
                    onClick={() => void install(item)}
                  >
                    {installing === item.id ? "Adding…" : addLabel(item)}
                  </Button>
                )}
              </div>
            </article>
          );
        })}
      </div>
      <ContextMenu
        menu={menu}
        label={`Actions for ${target?.name ?? "this workflow"}`}
      >
        {target && (
          <MenuItem
            disabled={installing !== null}
            onSelect={() => void install(target)}
          >
            {addLabel(target)}
          </MenuItem>
        )}
      </ContextMenu>
    </div>
  );
}
