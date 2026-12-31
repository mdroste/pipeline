import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { modelColumns } from "./modelColumns";
import {
  addModel,
  changeModel,
  gridModels,
  modelsFor,
  removeModel,
  shownStages,
  toggleStage,
  toggleStep,
  type GridStage,
} from "../../lib/modelGrid";
import { fitThinking } from "../../lib/reviewThinking";
import { effortLabel } from "../../lib/thinkingLevels";
import { preparationNote } from "../../lib/stageLabels";
import type {
  ReviewModelChoice,
  RosterEntry,
  RunModelOverrides,
} from "../../lib/reviewModelTypes";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import Tooltip from "../../ui/Tooltip";
import ReviewModelPicker, { type ModelSource } from "./ReviewModelPicker";
import "./model-grid.css";

/** The most models New review adds by hand; a workflow can bring more. */
const MAX_MODELS = 3;

/** A review's models. One model is a single picker. With more, a grid shows
 *  which of them runs each stage, and a stage opens to its steps. */
export default function ReviewModels({
  heading,
  value,
  stages,
  source,
  roster,
  disabled = false,
  notice,
  onChange,
}: {
  /** The card's heading. It names the picker when there is one model. */
  heading: ReactNode;
  value: RunModelOverrides;
  stages: GridStage[];
  source: ModelSource;
  /** What each call would run on, from the backend. */
  roster: RosterEntry[] | null;
  disabled?: boolean;
  /** Shown above Add a model, or above the grid. */
  notice?: ReactNode;
  onChange: (value: RunModelOverrides) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState<Record<string, boolean>>({});
  // Adding or removing a model swaps controls, so focus is placed again.
  const focus = useRef<number | "add" | null>(null);
  const columns = gridModels(value);
  useLayoutEffect(() => {
    if (focus.current === null) return;
    const find = (selector: string) =>
      root.current?.querySelector<HTMLElement>(selector);
    (focus.current === "add"
      ? (find("[data-add-model]") ?? find('[data-model-column="0"]'))
      : find(`[data-model-column="${focus.current}"]`)
    )?.focus();
    focus.current = null;
  }, [columns.length]);

  const { settings, catalogs } = source;
  const names = modelColumns(value, settings, catalogs);
  const fit = (choice: ReviewModelChoice, review: ReviewModelChoice | null) =>
    fitThinking(choice, review, catalogs[choice.provider]);
  const change = (column: number, choice: ReviewModelChoice) => {
    if (column > 0) {
      onChange(changeModel(value, stages, column, fit(choice, columns[0])));
      return;
    }
    const review = fit(choice, null);
    const next = changeModel(value, stages, 0, review);
    onChange({
      ...next,
      ...(next.added_models
        ? { added_models: next.added_models.map((item) => fit(item, review)) }
        : {}),
    });
  };
  const picker = (column: number, variant: "field" | "column") => (
    <ReviewModelPicker
      value={columns[column]}
      review={column ? columns[0] : null}
      source={source}
      label={column ? `Model ${column + 1}` : "Model"}
      columnDetail={names[column].detail}
      variant={variant}
      column={column}
      disabled={disabled}
      onChange={(choice) => change(column, choice)}
    />
  );
  const add = columns.length < MAX_MODELS && (
    <ReviewModelPicker
      value={null}
      source={source}
      label="Add a model"
      disabled={disabled}
      onChange={(choice) => {
        focus.current = columns.length;
        onChange(addModel(value, stages, fit(choice, columns[0])));
      }}
    >
      <Icon size="sm" name="plus" /> Add a model
    </ReviewModelPicker>
  );

  if (columns.length === 1)
    return (
      <div ref={root} data-review-tour="models">
        <div className="review-model-single">
          {heading}
          {picker(0, "field")}
        </div>
        {notice}
        {add}
      </div>
    );

  // Planning can run at a lower thinking level than its model's column says.
  const planning = roster?.find((entry) => entry.stage === "orientation");
  const lowered = (stage: GridStage, column: number) =>
    stage.id === "plan" &&
    planning?.note &&
    planning.effort &&
    planning.provider === columns[column].provider &&
    planning.effort !== columns[column].effort
      ? planning
      : null;
  const cell = (
    key: string,
    label: string,
    count: number,
    total: number,
    column: number,
    toggle: () => void,
    run: ReturnType<typeof lowered> = null,
  ) => (
    <td key={key}>
      <Tooltip label={run?.note ? preparationNote(run.note) : null}>
        <button
          type="button"
          aria-label={`${label}: ${names[column].label}`}
          aria-pressed={count === total ? true : count ? "mixed" : false}
          disabled={disabled}
          onClick={toggle}
        >
          {count === 0 ? (
            <span className="review-grid-off" />
          ) : count < total ? (
            <span className="review-grid-some">
              {count} of {total}
            </span>
          ) : run ? (
            effortLabel(run.effort)
          ) : (
            <Icon size="md" name="check" />
          )}
        </button>
      </Tooltip>
    </td>
  );

  return (
    <div ref={root} data-review-tour="models">
      {heading}
      {notice}
      <div className="review-grid-scroll">
        <table className="review-grid" aria-label="Models by stage">
          <thead>
            <tr>
              <th scope="col">Stage</th>
              {columns.map((_, column) => (
                <th key={column} scope="col">
                  <span className="review-grid-head">
                    {picker(column, "column")}
                    {column > 0 && (
                      <IconButton
                        size="sm"
                        className="review-grid-remove"
                        label={`Remove ${names[column].label}`}
                        disabled={disabled}
                        onClick={() => {
                          focus.current = "add";
                          onChange(removeModel(value, stages, column));
                        }}
                      >
                        <Icon name="close" />
                      </IconButton>
                    )}
                  </span>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {shownStages(stages).flatMap((stage) => {
              const opens = stage.steps.length > 1;
              const expanded = opens && !!open[stage.id];
              const runs = stage.steps.map((step) => ({
                step,
                models: modelsFor(value, stage, step),
              }));
              return [
                <tr key={stage.id}>
                  <th scope="row" data-opens={opens || undefined}>
                    {opens ? (
                      <button
                        type="button"
                        aria-expanded={expanded}
                        onClick={() =>
                          setOpen((now) => ({
                            ...now,
                            [stage.id]: !now[stage.id],
                          }))
                        }
                      >
                        <Icon size="sm" name="chevron-right" />
                        {stage.label}
                      </button>
                    ) : (
                      stage.label
                    )}
                  </th>
                  {columns.map((_, column) =>
                    cell(
                      `${stage.id}-${column}`,
                      stage.label,
                      runs.filter(({ models }) => models.includes(column))
                        .length,
                      runs.length,
                      column,
                      () =>
                        onChange(toggleStage(value, stages, stage.id, column)),
                      lowered(stage, column),
                    ),
                  )}
                </tr>,
                ...(expanded
                  ? runs.map(({ step, models }) => (
                      <tr key={step.id} data-step="">
                        <th scope="row">{step.label}</th>
                        {columns.map((_, column) =>
                          cell(
                            `${step.id}-${column}`,
                            step.label,
                            models.includes(column) ? 1 : 0,
                            1,
                            column,
                            () =>
                              onChange(
                                toggleStep(value, stages, step.id, column),
                              ),
                          ),
                        )}
                      </tr>
                    ))
                  : []),
              ];
            })}
          </tbody>
        </table>
      </div>
      {add}
    </div>
  );
}
