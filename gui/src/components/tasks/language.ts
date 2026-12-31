// Plain-language vocabulary for automation chains. Every engine step kind has
// one user-facing name and one sentence form; the outline editor, previews,
// and run detail all render from here so internal kind ids never reach copy.

import { plural } from "../../lib/format";
import type { Binding, Chain, Condition, Step } from "../../lib/taskTypes";
import { dateTimeLabel } from "../../lib/time";

export const STEP_KIND_LABELS: Record<Step["kind"], string> = {
  workspace: "Ask the assistant",
  review: "Run a review",
  snapshot: "Save a version",
  check: "Run a command",
  capturedCheck: "Run a saved analysis plan",
  literatureLookup: "Look up literature",
  paperSearch: "Search arXiv",
  digest: "Gather the week’s work",
  deliver: "Deliver a result",
  input: "Wait for me",
  delay: "Wait",
  until: "Wait until a time",
  if: "Only if…",
  repeat: "Repeat until…",
  while: "Repeat while…",
  parallel: "Side by side",
  forEach: "For each item",
  chain: "Group of steps",
};

/** Documented output fields a later step can bind to, per producing kind. */
export const OUTPUT_FIELDS: Partial<
  Record<Step["kind"], { pointer: string; label: string }[]>
> = {
  review: [
    { pointer: "/complete", label: "review finished" },
    { pointer: "/highPriorityCount", label: "high-priority findings" },
    { pointer: "/unknownPriorityCount", label: "unclassified findings" },
    { pointer: "/paperText", label: "reviewed paper text" },
    { pointer: "/report", label: "review report" },
    { pointer: "/reviewedArtifact", label: "reviewed file" },
    { pointer: "/runId", label: "review run id" },
  ],
  workspace: [{ pointer: "/answer", label: "assistant reply text" }],
  snapshot: [{ pointer: "", label: "saved file" }],
  input: [{ pointer: "", label: "answer" }],
  literatureLookup: [{ pointer: "", label: "lookup results" }],
  paperSearch: [{ pointer: "/works", label: "papers found" }],
  digest: [{ pointer: "/projects", label: "work across projects" }],
  check: [{ pointer: "", label: "command result" }],
  capturedCheck: [{ pointer: "", label: "analysis result" }],
};

/** Steps visible to a binding at `path` (all steps before it, at any level). */
export function stepsBefore(chain: Chain, targetId: string): Step[] {
  const out: Step[] = [];
  let found = false;
  const walk = (steps: Step[]) => {
    for (const step of steps) {
      if (step.id === targetId) {
        found = true;
        return;
      }
      out.push(step);
      for (const nested of childLists(step)) {
        walk(nested);
        if (found) return;
      }
      if (found) return;
    }
  };
  walk(chain.steps);
  return found ? out : out;
}

/** Every step of an automation, nested ones included, in reading order. */
export function flattenSteps(steps: Step[]): Step[] {
  return steps.flatMap((step) => [
    step,
    ...childLists(step).flatMap(flattenSteps),
  ]);
}

function childLists(step: Step): Step[][] {
  switch (step.kind) {
    case "if":
      return step.elseSteps?.length
        ? [step.thenSteps, step.elseSteps]
        : [step.thenSteps];
    case "repeat":
    case "while":
    case "forEach":
      return [step.steps];
    case "parallel":
      return step.branches;
    case "chain":
      return [step.chain.steps];
    default:
      return [];
  }
}

function findStep(steps: Step[], id: string): Step | null {
  for (const step of steps) {
    if (step.id === id) return step;
    for (const list of childLists(step)) {
      const nested = findStep(list, id);
      if (nested) return nested;
    }
  }
  return null;
}

function fieldLabel(steps: Step[], stepId: string, pointer?: string): string {
  const producer = findStep(steps, stepId);
  const label = producer?.label ?? stepId;
  if (!pointer) return `the result of “${label}”`;
  const known = producer
    ? OUTPUT_FIELDS[producer.kind]?.find((f) => f.pointer === pointer)
    : undefined;
  return known
    ? `the ${known.label} from “${label}”`
    : `“${label}” → ${pointer}`;
}

function describeBinding(chain: Chain, binding: Binding): string {
  switch (binding.kind) {
    case "literal": {
      const value = binding.value;
      if (value && typeof value === "object" && "path" in value)
        return String((value as { path: unknown }).path);
      return JSON.stringify(value);
    }
    case "output":
      return fieldLabel(chain.steps, binding.step, binding.pointer);
    case "input":
      return `the input “${binding.key}”`;
    case "firstAvailable":
      return binding.values
        .map((value) => describeBinding(chain, value))
        .join(", or else ");
  }
}

export function describeCondition(chain: Chain, condition: Condition): string {
  switch (condition.op) {
    case "equals": {
      const left = describeBinding(chain, condition.left);
      if (condition.right === true) return left;
      if (condition.right === false) return `${left} is false`;
      return `${left} is ${JSON.stringify(condition.right)}`;
    }
    case "lessThan":
      return `${describeBinding(chain, condition.left)} is below ${condition.right}`;
    case "exists":
      return `${describeBinding(chain, condition.value)} exists`;
    case "all":
      return condition.conditions
        .map((inner) => describeCondition(chain, inner))
        .join(", and ");
    case "any":
      return condition.conditions
        .map((inner) => describeCondition(chain, inner))
        .join(", or ");
    case "not":
      return `not (${describeCondition(chain, condition.condition)})`;
  }
}

const firstLine = (text: string, max = 70) => {
  const line = text.trim().split("\n")[0] ?? "";
  return line.length > max ? `${line.slice(0, max - 1)}…` : line;
};

/** One sentence per outline row: what this step does, in user language. */
export function describeStep(
  chain: Chain,
  step: Step,
  profileName?: (id: string) => string,
): string {
  switch (step.kind) {
    case "workspace":
      return step.prompt.trim()
        ? `Ask: “${firstLine(step.prompt)}”`
        : "Ask the assistant";
    case "snapshot":
      return `Save ${describeBinding(chain, step.input)} as ${step.filename}${
        step.requireChange ? " (only if it changed)" : ""
      }`;
    case "review":
      return `Review ${describeBinding(chain, step.input)} with ${
        profileName?.(step.profileId) ?? step.profileId
      }`;
    case "check":
      return step.profileId
        ? "Run this command and record whether it passed"
        : "Choose a command";
    case "capturedCheck":
      return `Run saved analysis plan ${step.planId}`;
    case "literatureLookup":
      return `Search literature for “${firstLine(step.query)}”`;
    case "paperSearch":
      return `Search arXiv for “${firstLine(step.query)}” from the last ${step.days ?? 7} days`;
    case "digest":
      return `Gather the last ${step.days ?? 7} days of work across projects`;
    case "deliver":
      return `Deliver ${describeBinding(chain, step.input)}`;
    case "delay":
      return step.seconds % 3600 === 0
        ? `Wait ${plural(step.seconds / 3600, "hour")}`
        : `Wait ${plural(Math.round(step.seconds / 60), "minute")}`;
    case "until":
      return `Wait until ${dateTimeLabel(new Date(step.at * 1000))}`;
    case "input":
      return `Pause and ask me: “${firstLine(step.prompt)}”`;
    case "if":
      return `Only if ${describeCondition(chain, step.condition)}`;
    case "repeat":
      return `Repeat up to ${plural(step.maxIterations, "time")} until ${describeCondition(chain, step.until)}`;
    case "while":
      return `Repeat while ${describeCondition(chain, step.condition)} (up to ${step.maxIterations})`;
    case "parallel":
      return `Do these ${step.branches.length} branches side by side`;
    case "forEach":
      return `For each item in ${describeBinding(chain, step.input)} (up to ${step.maxItems})`;
    case "chain":
      return `Group: ${step.chain.name}`;
  }
}

let counter = 0;
function newStepId(kind: string, existing: Set<string>): string {
  let id = "";
  do {
    counter += 1;
    id = `${kind}${counter}`;
  } while (existing.has(id));
  return id;
}

export function allStepIds(
  steps: Step[],
  into = new Set<string>(),
): Set<string> {
  for (const step of steps) {
    into.add(step.id);
    for (const list of childLists(step)) allStepIds(list, into);
  }
  return into;
}

/** A fresh step of the given kind with sensible defaults. */
export function blankStep(kind: Step["kind"], existing: Set<string>): Step {
  const id = newStepId(kind, existing);
  const base = { id, label: STEP_KIND_LABELS[kind] };
  switch (kind) {
    case "workspace":
      return { ...base, kind, prompt: "" };
    case "snapshot":
      return {
        ...base,
        kind,
        input: { kind: "literal", value: { path: "" } },
        filename: "output.md",
      };
    case "review":
      return {
        ...base,
        kind,
        input: { kind: "literal", value: { path: "" } },
        profileId: "",
        interpretation: "document",
      };
    case "check":
      return { ...base, kind, profileId: "" };
    case "capturedCheck":
      return { ...base, kind, planId: "" };
    case "literatureLookup":
      return { ...base, kind, query: "" };
    case "paperSearch":
      return { ...base, kind, query: "", days: 7 };
    case "digest":
      return { ...base, kind, days: 7 };
    case "deliver":
      return { ...base, kind, input: { kind: "literal", value: { path: "" } } };
    case "delay":
      return { ...base, kind, seconds: 3600 };
    case "until":
      return { ...base, kind, at: Math.floor(Date.now() / 1000) + 3600 };
    case "input":
      return { ...base, kind, prompt: "" };
    case "if":
      return {
        ...base,
        kind,
        condition: { op: "exists", value: { kind: "input", key: "value" } },
        thenSteps: [],
      };
    case "repeat":
      return {
        ...base,
        kind,
        maxIterations: 3,
        until: { op: "exists", value: { kind: "input", key: "value" } },
        steps: [],
      };
    case "while":
      return {
        ...base,
        kind,
        maxIterations: 3,
        condition: { op: "exists", value: { kind: "input", key: "value" } },
        steps: [],
      };
    case "parallel":
      return { ...base, kind, branches: [[], []] };
    case "forEach":
      return {
        ...base,
        kind,
        input: { kind: "input", key: "items" },
        maxItems: 8,
        steps: [],
      };
    case "chain":
      return {
        ...base,
        kind,
        chain: {
          schemaVersion: 1,
          name: "Group",
          description: "",
          steps: [],
          limits: {
            maxActions: 64,
            deadlineHours: 168,
            actionTimeoutSecs: 7200,
          },
        },
      };
  }
}

const INPUT_REFERENCE = /\{\{input:([a-zA-Z0-9_-]+)(?:#[^}]*)?\}\}/g;

/** The names an existence test supplies wherever it came out as `truth`. */
function supplied(condition: Condition, truth: boolean): string[] {
  switch (condition.op) {
    case "exists":
      return truth && condition.value.kind === "input"
        ? [condition.value.key]
        : [];
    case "not":
      return supplied(condition.condition, !truth);
    case "all":
    case "any": {
      const each = condition.conditions.map((part) => supplied(part, truth));
      // Where every part holds, each part's names do; otherwise only the
      // names all of them share.
      if ((condition.op === "all") === truth) return each.flat();
      return each.length
        ? each.reduce((shared, names) =>
            shared.filter((name) => names.includes(name)),
          )
        : [];
    }
    default:
      return [];
  }
}

/** The names a step can read without anyone naming them, where it stands:
 *  `given` come from the timing or an enclosing For each item, and `tested`
 *  adds the ones an existence test supplies in this branch. */
interface InputScope {
  given: ReadonlySet<string>;
  tested: ReadonlySet<string>;
}

/** Walks the steps as `required_inputs` in orchestration/definition.rs does:
 *  a test supplies a name only in the branch it guards, and `item` and `index`
 *  belong to their own For each item. The cases in
 *  orchestration/fixtures/named-inputs.json run through both. */
function inputUse(steps: Step[], given: string[]) {
  const mentioned = new Set<string>();
  const required = new Set<string>();
  const within = (scope: InputScope, tested: string[]): InputScope => ({
    given: scope.given,
    tested: new Set([...scope.tested, ...tested]),
  });
  const read = (name: string, scope: InputScope, optional: boolean) => {
    if (scope.given.has(name)) return;
    mentioned.add(name);
    if (!optional && !scope.tested.has(name)) required.add(name);
  };
  const binding = (value: Binding, scope: InputScope, optional = false) => {
    if (value.kind === "input") read(value.key, scope, optional);
    // Whichever alternative has a value is used, so none of them is required.
    else if (value.kind === "firstAvailable")
      for (const one of value.values) binding(one, scope, true);
  };
  const condition = (value: Condition, scope: InputScope) => {
    switch (value.op) {
      case "equals":
      case "lessThan":
        binding(value.left, scope);
        break;
      case "exists":
        binding(value.value, scope, true);
        break;
      case "not":
        condition(value.condition, scope);
        break;
      case "all":
      case "any": {
        // A test beside a comparison decides the whole condition when its
        // name is missing, so the comparison never reads that name.
        const inside = within(scope, supplied(value, value.op === "all"));
        for (const part of value.conditions) condition(part, inside);
      }
    }
  };
  const walk = (list: Step[], scope: InputScope) => {
    for (const step of list)
      switch (step.kind) {
        case "workspace":
          for (const match of step.prompt.matchAll(INPUT_REFERENCE))
            read(match[1], scope, false);
          break;
        case "review":
        case "snapshot":
        case "deliver":
          binding(step.input, scope);
          break;
        case "forEach":
          binding(step.input, scope);
          walk(step.steps, {
            given: new Set([...scope.given, "item", "index"]),
            tested: scope.tested,
          });
          break;
        case "if":
          condition(step.condition, scope);
          walk(step.thenSteps, within(scope, supplied(step.condition, true)));
          walk(
            step.elseSteps ?? [],
            within(scope, supplied(step.condition, false)),
          );
          break;
        case "while":
          condition(step.condition, scope);
          walk(step.steps, within(scope, supplied(step.condition, true)));
          break;
        case "repeat":
          walk(step.steps, scope);
          condition(step.until, scope);
          break;
        case "parallel":
          for (const branch of step.branches) walk(branch, scope);
          break;
        case "chain":
          walk(step.chain.steps, scope);
          break;
      }
  };
  walk(steps, { given: new Set(given), tested: new Set() });
  return { mentioned, required };
}

/** Every named input the steps mention, so each can be given a value. `event`
 *  comes from the timing of an automation that starts when something happens. */
export function namedInputs(steps: Step[], given: string[] = []): string[] {
  return [...inputUse(steps, given).mentioned].sort();
}

/** The named inputs a step can't run without. One that is read only under a
 *  test for it, or beside a fallback, may be left out. */
export function requiredInputs(steps: Step[], given: string[] = []): string[] {
  return [...inputUse(steps, given).required].sort();
}

/** Named inputs are a JSON object of values the steps refer to by name. */
export function namedInputsValid(text: string) {
  try {
    const parsed: unknown = JSON.parse(text);
    return !!parsed && typeof parsed === "object" && !Array.isArray(parsed);
  } catch {
    return false;
  }
}
