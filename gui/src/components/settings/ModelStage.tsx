import type { ReactNode } from "react";
import type { ModelCatalog, ModelSelection } from "../../lib/reviewModelTypes";
import type { Settings } from "../../lib/settingsTypes";
import { stageModelSummary } from "../../lib/modelChoice";
import Fold from "../../ui/Fold";

/** One stage of a review and its model, in a card of rows. */
export default function ModelStage({
  title,
  agents,
  models = {},
  efforts = {},
  settings,
  catalogs,
  inherited,
  children,
}: {
  title: string;
  agents: string[];
  models?: Record<string, ModelSelection>;
  efforts?: Record<string, string>;
  settings: Settings;
  catalogs: Record<string, ModelCatalog>;
  /** Shown instead of a provider list while the stage follows something else. */
  inherited?: string;
  children: ReactNode;
}) {
  return (
    <Fold
      variant="row"
      title={title}
      detail={
        inherited ??
        agents.map((agent) => (
          <span key={agent} className="block">
            {stageModelSummary(settings, agent, models, efforts, catalogs)}
          </span>
        ))
      }
    >
      {children}
    </Fold>
  );
}
