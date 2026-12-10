# Tie Tables and Figures to Code

Pipeline read the paper and the code folder without a model and tied each table and figure it could to the script that writes it. Fill the gaps: for each table and figure it could not tie, find that script. Pipeline keeps every link it made, whatever you propose, and the report marks each link you make as the model's.

WHAT PIPELINE FOUND:
{step:map#/orientation}

SCRIPTS IN THE CODE FOLDER:
{step:map#/code_index}

The full map, with each table's notes and output files, is the map step's report in this step's inputs. The code folder is the named input "code"; read its scripts directly. Nothing has been run. Do not run anything.

1. Read the paper. When `paper.source` is "none", Pipeline could not read the paper's tables and figures: list every table and figure in the paper yourself, main text and appendix, with its number and caption as printed. When it is "code_folder", Pipeline listed them from a paper source in the code folder, which may be another version: check that list against the paper given, and add any table or figure it misses.
2. For each table or figure in `not_tied`, and each one you listed, search the scripts for the command that writes it: an export command (such as `esttab`, `outreg2`, `graph export`, `ggsave`, `savefig`, or `to_latex`) whose output file, title, or variables match. Use `reads` and `writes` in the scripts list to follow the files. Read the script before you name it.
3. For a table typed into the paper (status "typed"), name a script only when one clearly computes the numbers it shows.

Return one entry in `links` for each table or figure you looked for, including those you could not tie:

- `item_id`: the id from Pipeline's list, or empty for one you listed yourself;
- `kind`: "table" or "figure"; `number`: as printed, such as "2" or "A1"; `caption`; `appendix`: true for an appendix table or figure;
- `script`: the script's path relative to the code folder, exactly as the scripts list shows it, or empty when you found none;
- `line`: the line of the command that writes the output, or 0 when `script` is empty;
- `output_file`: the file that command writes, or empty;
- `reason`: one sentence on why this script writes this table or figure, quoting the command; or, when `script` is empty, what you searched and why nothing matched.

Name a script only when you have read the command that writes the output. An empty `script` is better than a guess: the comparison step relies on this link. Leave out the tables and figures in `tied`.
