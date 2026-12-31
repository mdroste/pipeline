import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import type { StepConfig } from "../../lib/workflowTypes";
import { readsAttachments } from "../../lib/callsModel";
import AdvancedStepOptions from "./AdvancedStepOptions";
import ArtifactContextEditor from "./ArtifactContextEditor";
import { chooseOption, selectValue } from "../../test/selectHelpers";

function artifactFanOutStep(): StepConfig {
  return {
    id: "verify",
    label: "Verify",
    prompt: "Verify {item}",
    enabled: true,
    phase: "parallel",
    tools: [],
    agents: [],
    context: { include: [] },
    for_each: {
      glob: "",
      max: 20,
      artifact: { step: "synthesis", pointer: "/findings" },
    },
  };
}

describe("optional documents in step inputs", () => {
  function Inputs({ kind = "model" }: Pick<StepConfig, "kind">) {
    const [step, setStep] = useState({ ...artifactFanOutStep(), kind });
    return (
      <>
        <ArtifactContextEditor
          step={step}
          otherSteps={[]}
          defaultReportStepIds={[]}
          namedInputs={[]}
          inputMode="document"
          surveyEnabled
          onChange={(context) =>
            setStep((current) => ({ ...current, context }))
          }
        />
        <output>
          {[
            ...step.context.include.map((selector) => selector.kind),
            ...(readsAttachments(step) ? ["optional documents"] : []),
          ].join(", ") || "nothing"}
        </output>
      </>
    );
  }

  it("follows primary access, keeps overrides during edits and resets to Auto", async () => {
    const user = userEvent.setup();
    render(<Inputs />);
    const control = screen.getByRole("combobox", {
      name: "Optional documents",
    });
    const text = screen.getByLabelText("Readable text");
    expect(selectValue(control)).toBe("auto");
    const reads = screen.getByRole("status");
    expect(reads).toHaveTextContent(/^nothing$/);
    await user.click(text);
    expect(reads).toHaveTextContent(/^primary, optional documents$/);
    await chooseOption(user, control, "Never");
    await user.click(screen.getByLabelText("Document overview"));
    expect(selectValue(control)).toBe("never");
    expect(reads).toHaveTextContent(/^primary, survey$/);
    await chooseOption(user, control, "Always");
    await user.click(text);
    expect(reads).toHaveTextContent(/^survey, optional documents$/);
    await chooseOption(user, control, "Auto");
    expect(reads).toHaveTextContent(/^survey$/);
  });

  it("respects presets that promise to withhold other documents", async () => {
    const user = userEvent.setup();
    render(<Inputs />);
    const control = screen.getByRole("combobox", {
      name: "Optional documents",
    });
    await chooseOption(user, control, "Always");
    const reads = screen.getByRole("status");
    expect(reads).toHaveTextContent(/^optional documents$/);
    await user.click(screen.getByRole("button", { name: "Document only" }));
    expect(selectValue(control)).toBe("never");
    expect(screen.getByLabelText("Readable text")).toBeChecked();
    await chooseOption(user, control, "Always");
    await user.click(screen.getByRole("button", { name: "Nothing" }));
    expect(reads).toHaveTextContent(/^nothing$/);
  });

  it("does not offer the model setting to Pipeline checks", () => {
    render(<Inputs kind="analyzer" />);
    expect(
      screen.queryByLabelText("Optional documents"),
    ).not.toBeInTheDocument();
  });
});

describe("an earlier step's files in step inputs", () => {
  const change = async (part: "Report" | "Files") => {
    const onChange = vi.fn();
    render(
      <ArtifactContextEditor
        step={{
          ...artifactFanOutStep(),
          phase: "sequential",
          for_each: null,
          context: {
            include: [
              {
                kind: "step",
                step: "tables",
                parts: ["report", "files"],
                glob: "**/*.csv",
              },
            ],
          },
        }}
        otherSteps={[{ id: "tables", label: "Tables" }]}
        defaultReportStepIds={[]}
        namedInputs={[]}
        inputMode="document"
        surveyEnabled
        onChange={onChange}
      />,
    );
    await userEvent.setup().click(screen.getByRole("checkbox", { name: part }));
    return onChange.mock.lastCall![0].include;
  };

  it("drop their filter when they are no longer read", async () => {
    expect(await change("Files")).toStrictEqual([
      { kind: "step", step: "tables", parts: ["report"] },
    ]);
  });

  it("keep their filter without the report", async () => {
    expect(await change("Report")).toStrictEqual([
      { kind: "step", step: "tables", parts: ["files"], glob: "**/*.csv" },
    ]);
  });
});

describe("AdvancedStepOptions artifact fan-out", () => {
  const renderOptions = (step: StepConfig) => {
    const onChange = vi.fn();
    render(
      <AdvancedStepOptions
        step={step}
        otherSteps={[{ id: "synthesis", label: "Synthesis" }]}
        conditionStepIds={[]}
        onChange={onChange}
      />,
    );
    return onChange;
  };

  it("offers no fan-out to a sequential step, and says why", () => {
    renderOptions({
      ...artifactFanOutStep(),
      phase: "sequential",
      for_each: null,
    });
    expect(
      screen.getByRole("checkbox", { name: "Run once for each item" }),
    ).toBeDisabled();
    expect(
      screen.getByText(
        "Only a step that runs independently can repeat for each item.",
      ),
    ).toBeVisible();
  });

  it("lets an imported sequential step turn its fan-out off", () => {
    const onChange = renderOptions({
      ...artifactFanOutStep(),
      phase: "sequential",
    });
    fireEvent.click(
      screen.getByRole("checkbox", { name: "Run once for each item" }),
    );
    expect(onChange).toHaveBeenLastCalledWith({ for_each: null });
  });

  it("keeps fan-out available to a parallel step", () => {
    renderOptions({ ...artifactFanOutStep(), for_each: null });
    expect(
      screen.getByRole("checkbox", { name: "Run once for each item" }),
    ).toBeEnabled();
    expect(
      screen.queryByText(/Only a step that runs independently/),
    ).not.toBeInTheDocument();
  });

  it("preserves the artifact source when editing its pointer and cap", () => {
    const onChange = vi.fn();
    render(
      <AdvancedStepOptions
        step={artifactFanOutStep()}
        otherSteps={[{ id: "synthesis", label: "Synthesis" }]}
        conditionStepIds={[]}
        onChange={onChange}
      />,
    );

    expect(selectValue(screen.getByLabelText("Fan-out source type"))).toBe(
      "artifact",
    );
    fireEvent.change(screen.getByLabelText("Fan-out JSON pointer"), {
      target: { value: "/findings/0/evidence" },
    });
    expect(onChange).toHaveBeenLastCalledWith({
      for_each: {
        glob: "",
        max: 20,
        artifact: { step: "synthesis", pointer: "/findings/0/evidence" },
      },
    });

    fireEvent.change(screen.getByLabelText("Max items"), {
      target: { value: "7" },
    });
    fireEvent.blur(screen.getByLabelText("Max items"));
    expect(onChange).toHaveBeenLastCalledWith({
      for_each: {
        glob: "",
        max: 7,
        artifact: { step: "synthesis", pointer: "/findings" },
      },
    });
  });
});

describe("AdvancedStepOptions run conditions", () => {
  it("chooses a condition and its source step from the lists", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    const { rerender } = render(
      <AdvancedStepOptions
        step={{ ...artifactFanOutStep(), for_each: null }}
        otherSteps={[{ id: "synthesis", label: "Synthesis" }]}
        conditionStepIds={["synthesis"]}
        onChange={onChange}
      />,
    );
    const condition = screen.getByRole("combobox", { name: "Run condition" });
    expect(selectValue(condition)).toBe("none");
    await chooseOption(user, condition, "An earlier step’s report matches");
    expect(onChange).toHaveBeenLastCalledWith({
      run_if: { kind: "output_matches", step: "synthesis", pattern: "" },
    });
    rerender(
      <AdvancedStepOptions
        step={{
          ...artifactFanOutStep(),
          for_each: null,
          run_if: { kind: "output_matches", step: "gone", pattern: "" },
        }}
        otherSteps={[{ id: "synthesis", label: "Synthesis" }]}
        conditionStepIds={["synthesis"]}
        onChange={onChange}
      />,
    );
    await chooseOption(
      user,
      screen.getByRole("combobox", { name: "Condition source step" }),
      "Synthesis",
    );
    expect(onChange).toHaveBeenLastCalledWith({
      run_if: { kind: "output_matches", step: "synthesis", pattern: "" },
    });
  });
});

describe("AdvancedStepOptions typed values", () => {
  function Harness({
    initial,
    onChange,
  }: {
    initial: StepConfig;
    onChange: (step: StepConfig) => void;
  }) {
    const [step, setStep] = useState(initial);
    return (
      <AdvancedStepOptions
        step={step}
        otherSteps={[]}
        conditionStepIds={[]}
        onChange={(patch) => {
          const next = { ...step, ...patch };
          setStep(next);
          onChange(next);
        }}
      />
    );
  }
  const surveyStep = (equals?: unknown): StepConfig => ({
    ...artifactFanOutStep(),
    for_each: null,
    run_if: { kind: "survey_path", pointer: "/score", equals },
  });
  const typeInto = async (label: string, text: string, initial: StepConfig) => {
    const user = userEvent.setup();
    const changed = vi.fn();
    render(<Harness initial={initial} onChange={changed} />);
    const field = screen.getByLabelText(label);
    await user.clear(field);
    await user.type(field, text);
    expect(field).toHaveValue(
      field.getAttribute("type") === "number" ? Number(text) : text,
    );
    await user.tab();
    return { changed, field };
  };

  it("commits a typed decimal whole", async () => {
    const { changed } = await typeInto(
      "Survey value to equal",
      "1.05",
      surveyStep(),
    );
    expect(changed).toHaveBeenCalledTimes(1);
    expect(changed.mock.lastCall![0].run_if.equals).toBe(1.05);
  });

  it("keeps a number-like string a string", async () => {
    const { changed, field } = await typeInto(
      "Survey value to equal",
      '"5"',
      surveyStep(),
    );
    expect(changed.mock.lastCall![0].run_if.equals).toBe("5");
    expect(field).toHaveValue('"5"');
  });

  it("treats null as no value, which is all the condition can hold", async () => {
    const { changed, field } = await typeInto(
      "Survey value to equal",
      "null",
      surveyStep(1),
    );
    const condition = changed.mock.lastCall![0].run_if;
    expect(condition).not.toHaveProperty("equals");
    expect(condition.exists).toBe(true);
    expect(field).toHaveValue("");
  });

  it.each(["Survey value to equal", "Survey array value to contain"])(
    "goes back to an absent pointer when “%s” is cleared",
    async (label) => {
      const absent = surveyStep();
      absent.run_if = {
        kind: "survey_path",
        pointer: "/score",
        exists: false,
      };
      const { changed, field } = await typeInto(label, "1", absent);
      const user = userEvent.setup();
      const last = () => changed.mock.lastCall![0].run_if;
      // A value has to be there to equal something.
      expect(last()).not.toHaveProperty("exists");
      expect(
        screen.getByText(/require only that the pointer is absent\./),
      ).toBeVisible();
      await user.clear(field);
      await user.tab();
      expect(last()).toEqual(absent.run_if);
    },
  );

  it("says that a blank condition needs the pointer to exist", async () => {
    const { changed, field } = await typeInto(
      "Survey value to equal",
      "1",
      surveyStep(),
    );
    const hint = /require only that the pointer exists\./;
    expect(screen.getByText(hint)).toBeVisible();
    const user = userEvent.setup();
    await user.clear(field);
    await user.tab();
    expect(changed.mock.lastCall![0].run_if.exists).toBe(true);
    expect(screen.getByText(hint)).toBeVisible();
  });

  it("retypes the maximum without snapping to 1", async () => {
    const { changed } = await typeInto("Max files", "50", {
      ...artifactFanOutStep(),
      for_each: { glob: "*", max: 20 },
    });
    expect(changed).toHaveBeenCalledTimes(1);
    expect(changed.mock.lastCall![0].for_each.max).toBe(50);
  });

  it("restores the maximum when the field is left empty", async () => {
    const user = userEvent.setup();
    const changed = vi.fn();
    render(
      <Harness
        initial={{
          ...artifactFanOutStep(),
          for_each: { glob: "*", max: 20 },
        }}
        onChange={changed}
      />,
    );
    const field = screen.getByLabelText("Max files");
    await user.clear(field);
    await user.tab();
    expect(changed).not.toHaveBeenCalled();
    expect(field).toHaveValue(20);
  });
});

describe("AdvancedStepOptions for a pipeline check", () => {
  const check = (patch: Partial<StepConfig> = {}): StepConfig => ({
    ...artifactFanOutStep(),
    kind: "analyzer",
    analyzer: { id: "reference_audit", version: 1 },
    prompt: "",
    for_each: null,
    ...patch,
  });
  const renderCheck = (step: StepConfig) =>
    render(
      <AdvancedStepOptions
        step={step}
        otherSteps={[{ id: "synthesis", label: "Synthesis" }]}
        conditionStepIds={[]}
        modelFields={false}
        onChange={vi.fn()}
      />,
    );

  it("offers only ordering and run conditions", () => {
    renderCheck(check());
    expect(
      screen.queryByLabelText("Standing instructions"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("checkbox", { name: "Run once for each item" }),
    ).not.toBeInTheDocument();
    expect(screen.getByText("Wait for (order only)")).toBeVisible();
    expect(screen.getByLabelText("Run condition")).toBeVisible();
  });

  it("keeps a stray value visible so it can be cleared", () => {
    renderCheck(
      check({ system_prompt: "Be strict", for_each: { glob: "*", max: 2 } }),
    );
    expect(screen.getByLabelText("Standing instructions")).toHaveValue(
      "Be strict",
    );
    expect(
      screen.getByRole("checkbox", { name: "Run once for each item" }),
    ).toBeChecked();
  });
});

describe("AdvancedStepOptions in Basic", () => {
  const renderBasic = (patch: Partial<StepConfig> = {}) => {
    function Harness() {
      const [step, setStep] = useState<StepConfig>({
        ...artifactFanOutStep(),
        for_each: null,
        ...patch,
      });
      return (
        <AdvancedStepOptions
          step={step}
          otherSteps={[{ id: "synthesis", label: "Synthesis" }]}
          conditionStepIds={["synthesis"]}
          advanced={false}
          onChange={(change) =>
            setStep((current) => ({ ...current, ...change }))
          }
        />
      );
    }
    render(<Harness />);
  };
  const repeat = () =>
    screen.queryByRole("checkbox", { name: "Run once for each item" });

  it("leaves out what the step does not use", () => {
    renderBasic();
    expect(screen.getByLabelText("Run condition")).toBeVisible();
    expect(
      screen.queryByLabelText("Standing instructions"),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("Wait for (order only)")).not.toBeInTheDocument();
    expect(repeat()).not.toBeInTheDocument();
  });

  it("shows every setting that is not its default", async () => {
    const user = userEvent.setup();
    renderBasic({
      system_prompt: "Be strict",
      after: ["synthesis"],
      for_each: { glob: "*", max: 2 },
    });
    expect(screen.getByLabelText("Standing instructions")).toHaveValue(
      "Be strict",
    );
    expect(screen.getByText("Wait for (order only)")).toBeVisible();
    expect(repeat()).toBeChecked();
    // Clearing one does not take its control away from under the pointer.
    await user.click(repeat()!);
    expect(repeat()).not.toBeChecked();
    await user.clear(screen.getByLabelText("Standing instructions"));
    expect(screen.getByLabelText("Standing instructions")).toHaveValue("");
  });
});
