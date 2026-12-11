Compare one table or figure in the paper with the code that writes it, and report each place where they disagree.

THE TABLE OR FIGURE:
{item}

`paper` says where the paper defines it, with its notes (`notes`) and the sentences that describe it (`mentions`), each with its file and line. `script` is the command that writes it. `linked_by` says who tied the two: "check" means Pipeline matched file paths; "model" means a model proposed the link, which may be wrong. `excerpt` shows the script's lines around that command. `lineage` lists the scripts that run before it, in order, with the files each writes.

The paper is in this step's inputs. The code folder is the named input "code", and every code path here is relative to it. Read the script itself, beyond the excerpt, and the scripts it depends on: sample restrictions and variable definitions often sit in an earlier cleaning script. Read the table or figure as printed when you can, on its page in the paper or as the output file in the code folder. Nothing has been run. Do not run anything.

Compare what the paper says about this table or figure with what the code does in these areas:

1. Sample: years, ages, groups, and other restrictions, and dropped observations.
2. Standard errors and clustering.
3. Fixed effects and controls.
4. Variables and transformations: definitions, logs, winsorizing, deflating, units, and scaling.
5. Estimator: OLS, IV, logit, difference-in-differences, event study, or another.
6. Weights.
7. Number of observations, when the paper reports one and the code fixes it.

Report a finding only when the paper states something specific and the code does something different. Quote both sides in `evidence`:

- the paper, as `document` evidence: the `page` or `node_id` where the paper says it, and a `quote` copied exactly from the paper's readable text, as short as still makes the point;
- the code, as `source` evidence: `source_input` set to `code`, `source_path` relative to the code folder, `line_start` (and `line_end` for a block), and a `quote` copied exactly from those lines.

In `problem`, say what the paper says and what the code does, in plain words. In `consequence`, say what a reader would get wrong. In `recommended_action`, say what to change, in the paper or in the code; do not decide which one is right. Set `category` to the area. Use severity "high" when the difference changes what an estimate means (another sample, estimator, or clustering), "medium" for a control, weight, or definition that differs, and "low" for a description that is incomplete rather than wrong. Name the table or figure in `title`.

Do not report style, code that could be cleaner, a difference the paper explains, or anything you cannot quote on both sides. A detail the paper does not state is not a mismatch.

In `checked`, list each area you compared, with a short sentence on what matched or differed. In `could_not_check`, list each area you could not compare and why: for example, "Weights" because "the paper does not say whether the regressions are weighted", or "Sample" because "the restriction is in data/clean.R, which is not in the code folder". Set `item_id` to the item's `id`.
