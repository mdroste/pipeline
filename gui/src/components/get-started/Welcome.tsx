import {
  CLAUDE_PLAN_EFFECT,
  CLAUDE_PLAN_STATEMENT,
} from "../../lib/claudePlanNotice";
import { Badge, Button, Checkbox, Dialog, Notice, Well } from "../../ui";
import type { StatusTone } from "../../ui/Badge";
import "./Welcome.css";

type Access = "allowed" | "likely" | "no";

const ACCESS: Record<Access, { kind: StatusTone; label: string }> = {
  allowed: { kind: "ok", label: "Allowed" },
  likely: { kind: "attention", label: "Likely allowed" },
  no: { kind: "idle", label: "Not allowed" },
};

/**
 * How each provider's published terms treat an app like Pipeline, by the way
 * a researcher pays: their own plan, or an API key. Reviewed against the
 * providers' pages in December 2026; update WELCOME_TERMS_READ with it.
 */
const PROVIDERS: { name: string; plan: Access; key: Access }[] = [
  { name: "ChatGPT", plan: "allowed", key: "allowed" },
  { name: "Claude", plan: "likely", key: "allowed" },
  { name: "Gemini", plan: "no", key: "allowed" },
];

export const WELCOME_TERMS_READ = "December 2026";

/**
 * The first thing a new researcher sees: what Pipeline needs (a model), which
 * ways of connecting one each provider allows, and the one confirmation a
 * Claude plan needs. Continuing opens the Get started guide. The confirmation
 * is optional here and saved as soon as it changes.
 */
export default function Welcome({
  planConfirmed,
  planPending = false,
  planError = null,
  onPlanChange,
  onContinue,
  onClose,
}: {
  /** undefined while the saved answer is loading. */
  planConfirmed: boolean | undefined;
  planPending?: boolean;
  planError?: string | null;
  onPlanChange: (confirmed: boolean) => void;
  onContinue: () => void;
  onClose: () => void;
}) {
  return (
    <Dialog
      open
      onClose={onClose}
      size="sm"
      title="Welcome to Pipeline"
      description="Pipeline works through an AI model that you connect. Each provider decides how an app like this one may use it."
      closeButton
      inertBackground
      footer={
        <>
          <p className="welcome-source">
            Pipeline’s reading of each provider’s terms, {WELCOME_TERMS_READ}.
          </p>
          <Button variant="primary" data-autofocus onClick={onContinue}>
            Get started
          </Button>
        </>
      }
    >
      <table className="ui-table welcome-access">
        <thead>
          <tr>
            <th scope="col">
              <span className="sr-only">Provider</span>
            </th>
            <th scope="col">Your plan</th>
            <th scope="col">API key</th>
          </tr>
        </thead>
        <tbody>
          {PROVIDERS.map((provider) => (
            <tr key={provider.name}>
              <th scope="row">{provider.name}</th>
              <td>
                <Badge showLabel {...ACCESS[provider.plan]} />
              </td>
              <td>
                <Badge showLabel {...ACCESS[provider.key]} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>

      <Well className="mt-3">
        <Checkbox
          label={CLAUDE_PLAN_STATEMENT}
          description={CLAUDE_PLAN_EFFECT}
          checked={planConfirmed === true}
          disabled={planConfirmed === undefined || planPending}
          onChange={onPlanChange}
        />
        {planError && (
          <Notice tone="error" variant="inline" role="alert" className="mt-2">
            Couldn’t save your answer. {planError}
          </Notice>
        )}
      </Well>
    </Dialog>
  );
}
