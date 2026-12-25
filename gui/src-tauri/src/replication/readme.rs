//! What a data editor looks for in the README of a replication package.
use super::{extension, file_name, Check, Inventory};

struct ReadmeSection {
    label: &'static str,
    keywords: &'static [&'static str],
}

const README_SECTIONS: &[ReadmeSection] = &[
    ReadmeSection {
        label: "Data availability and provenance",
        keywords: &[
            "data availability",
            "provenance",
            "data sources",
            "availability of data",
        ],
    },
    ReadmeSection {
        label: "Rights and licenses for data",
        keywords: &[
            "rights",
            "license",
            "licensed",
            "licence",
            "permission",
            "terms of use",
        ],
    },
    ReadmeSection {
        label: "Computational requirements (software and versions)",
        keywords: &[
            "computational requirements",
            "software requirements",
            "software",
            "stata version",
            "r version",
            "python version",
        ],
    },
    ReadmeSection {
        label: "Memory, runtime, and storage",
        keywords: &[
            "runtime",
            "run time",
            "running time",
            "hours",
            "memory",
            "storage",
            "ram",
            "approximate time",
        ],
    },
    ReadmeSection {
        label: "Controlled randomness (seeds)",
        keywords: &["seed", "random", "randomness"],
    },
    ReadmeSection {
        label: "Description of programs",
        keywords: &[
            "description of programs",
            "programs",
            "code description",
            "description of code",
            "scripts",
        ],
    },
    ReadmeSection {
        label: "Instructions to replicators",
        keywords: &[
            "instructions",
            "to replicate",
            "replicators",
            "how to run",
            "run the",
        ],
    },
    ReadmeSection {
        label: "List of tables, figures, and programs",
        keywords: &[
            "list of tables",
            "tables and figures",
            "table 1",
            "figure 1",
            "exhibits",
        ],
    },
    ReadmeSection {
        label: "Data citations / references",
        keywords: &["references", "citation", "cite"],
    },
];

/// Whether lower-case text holds a phrase as whole words, so that `ram` is not
/// found in "program". A final `s` is optional.
pub(super) fn mentions(text: &str, phrase: &str) -> bool {
    let is_word = |character: char| character.is_alphanumeric();
    text.match_indices(phrase).any(|(start, _)| {
        let end = start + phrase.len();
        let after = text[end..]
            .strip_prefix('s')
            .filter(|_| !phrase.ends_with('s'))
            .unwrap_or(&text[end..]);
        !text[..start].chars().next_back().is_some_and(is_word)
            && !after.chars().next().is_some_and(is_word)
    })
}

pub(super) fn readme_checks(inventory: &Inventory, checks: &mut Vec<Check>) {
    let readmes: Vec<&String> = inventory
        .files
        .iter()
        .map(|(path, _)| path)
        .filter(|path| !path.contains('/') && file_name(path).starts_with("readme"))
        .collect();
    let Some(readme) = readmes
        .iter()
        .find(|path| {
            matches!(
                extension(path).as_str(),
                "md" | "txt" | "markdown" | "tex" | ""
            )
        })
        .or_else(|| readmes.first())
    else {
        checks.push(Check {
            id: "readme_present",
            label: "README at the top level",
            problem: "No README at the top level",
            status: "fail",
            detail: "No README was found at the top of the package. Data editors require one, following the Social Science Data Editors template.".into(),
            locations: Vec::new(),
        });
        return;
    };
    let ext = extension(readme);
    checks.push(Check {
        id: "readme_present",
        label: "README at the top level",
        problem: "No README at the top level",
        status: "pass",
        detail: format!("Found {readme}. The AEA asks for a PDF README in the deposit; keep an editable copy as well."),
        locations: Vec::new(),
    });
    if !matches!(ext.as_str(), "md" | "txt" | "markdown" | "tex" | "") {
        checks.push(Check {
            id: "readme_sections",
            label: "README sections",
            problem: "The README may be missing required sections",
            status: "info",
            detail: format!("The README is a .{ext} file, which this check does not read. Compare it with the template sections manually."),
            locations: Vec::new(),
        });
        return;
    }
    let text = std::fs::read(inventory.root.join(readme))
        .map(|bytes| String::from_utf8_lossy(&bytes).to_lowercase())
        .unwrap_or_default();
    let missing: Vec<&str> = README_SECTIONS
        .iter()
        .filter(|section| {
            !section
                .keywords
                .iter()
                .any(|keyword| mentions(&text, keyword))
        })
        .map(|section| section.label)
        .collect();
    checks.push(Check {
        id: "readme_sections",
        label: "README sections",
        problem: "The README may be missing required sections",
        status: if missing.is_empty() { "pass" } else if missing.len() <= 2 { "warn" } else { "fail" },
        detail: if missing.is_empty() {
            "The README mentions every section of the template.".into()
        } else {
            format!("The README does not appear to cover: {}. Wording varies, so confirm by reading it.", missing.join("; "))
        },
        locations: Vec::new(),
    });
}
