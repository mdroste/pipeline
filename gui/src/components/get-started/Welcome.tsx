import {
  CLAUDE_PLAN_EFFECT,
  CLAUDE_PLAN_STATEMENT,
} from "../../lib/claudePlanNotice";
import { Button, Checkbox, Dialog } from "../../ui";
import "./Welcome.css";

type Access = "allowed" | "likely" | "no";

const ACCESS_WORDS: Record<Access, string> = {
  allowed: "Allowed",
  likely: "Likely allowed",
  no: "Not allowed",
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

function AccessCell({ access }: { access: Access }) {
  return (
    <span className={`welcome-status welcome-status--${access}`}>
      <i aria-hidden="true" />
      {ACCESS_WORDS[access]}
    </span>
  );
}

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
      <table className="welcome-access">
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
                <AccessCell access={provider.plan} />
              </td>
              <td>
                <AccessCell access={provider.key} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>

      <div className="welcome-claude">
        <Checkbox
          label={CLAUDE_PLAN_STATEMENT}
          description={CLAUDE_PLAN_EFFECT}
          checked={planConfirmed === true}
          disabled={planConfirmed === undefined || planPending}
          onChange={onPlanChange}
        />
        {planError && (
          <p role="alert" className="welcome-error">
            Couldn’t save your answer: {planError}
          </p>
        )}
      </div>
    </Dialog>
  );
}
