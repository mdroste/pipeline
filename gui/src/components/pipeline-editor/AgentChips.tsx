import { memo } from "react";
import { PROVIDER_LABELS, PROVIDERS } from "../../lib/providers";
import Tag from "../../ui/Tag";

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
      <p className="ui-field-label mb-1.5">
        {multi ? "Models" : "Model"}
        {!agents.length && (
          <span className="ml-1.5 font-normal text-ink-muted">
            Uses {inherited ?? "Settings"}
          </span>
        )}
      </p>
      <div
        role="group"
        aria-label={multi ? "Models" : "Model"}
        className="flex flex-wrap gap-2"
      >
        {PROVIDERS.map((provider) => {
          const active = agents.includes(provider);
          return (
            <Tag
              key={provider}
              pressed={active}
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
            >
              {PROVIDER_LABELS[provider]}
            </Tag>
          );
        })}
      </div>
    </div>
  );
}

export default memo(AgentChips);
