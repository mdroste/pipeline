# Check Each Finding Against the Paper and the Code

Check every combined finding against the paper and the code folder before it is reported. The code folder is the named input "code"; each `source_path` is relative to it. Set `source_input` to `code` on source evidence.

COMBINED FINDINGS:
{step:combine}

For each finding:

1. Find the paper's quote where its evidence points. Confirm it is there, word for word, and says what the finding claims. Read the surrounding text, the table's notes, and the footnotes: the paper may state the detail elsewhere.
2. Open the code file at `source_path`. Confirm the quoted lines are there and do what the finding says. Check whether a later line or another script changes it: a restriction undone later, an option set in a wrapper program or a global macro, or another specification that writes this table.
3. Confirm both sides concern the same table or figure and the same specification.

Keep a finding only when both quotes are exact and the mismatch holds. Repair a quote, line, or page when the mismatch still holds; otherwise drop the finding. Do not add findings. Return findings in their original relative order with contiguous ranks, exact stable IDs, `schema_version: 2`, the exact taxonomy, and verification fields left `unverified`.

Return `validation_dispositions` with exactly one entry per input finding, in input order: the exact `finding_id`, a specific `reason`, and one of `retained`, `revised`, `merged_into`, `rejected_false_positive`, `unverified_missing_evidence`, or `deferred_manual_review`. For `merged_into`, name a different surviving ID. Use `deferred_manual_review` only when deciding needs the authors, for example when the paper and the code each describe a defensible choice. Pipeline computes hashes; do not invent them. When there are no findings, return empty `findings` and `validation_dispositions` lists. Return only the supplied schema artifact.
