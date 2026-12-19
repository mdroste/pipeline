import { memo } from "react";
import { PROVIDER_LABELS, PROVIDERS } from "../../lib/providers";
import Button from "../../ui/Button";

function AgentChips({
  agents,
  multi,
  inherited,
  onChange,
}: {
  agents: string[];
  multi?: boolean;
  /** What an empty choice runs, as in "Settings → Parallel review: Claude". */
  inherited?: string;
  onChange: (agents: string[]) => void;
}) {
  return (
    <div>
      <label className="block text-ui-label font-medium text-ink-muted mb-1.5">
        LLM Agents
        <span className="font-normal text-ink-muted ml-1">
          (empty = {inherited ?? "Settings"}
          {multi ? "; select multiple to run in parallel" : ""})
        </span>
      </label>
      <div
        role="group"
        aria-label={multi ? "LLM agents (multiple allowed)" : "LLM agent"}
        className="flex gap-2"
      >
        {PROVIDERS.map((provider) => {
          const active = agents.includes(provider);
          return (
            <Button
              key={provider}
              size="sm"
              aria-pressed={active}
              onClick={() => {
                if (multi) {
                  onChange(
                    active
                      ? agents.filter((a) => a !== provider)
                      : [...agents, provider],
                  );
                } else {
                  onChange(active ? [] : [provider]);
                }
              }}
              className={`rounded-full transition-colors ${
                active
                  ? "border-selection-indicator bg-selection-soft text-ink"
                  : "bg-raised text-ink-muted hover:border-ink-muted"
              }`}
            >
              {PROVIDER_LABELS[provider]}
            </Button>
          );
        })}
      </div>
    </div>
  );
}

// --- Prompt dialog ---

export default memo(AgentChips);
