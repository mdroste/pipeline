//! What a check will cost, before anything is sent. LaTeX, Word, and text
//! files are read here just as the review will read them. A PDF is counted
//! from its own text layer, which is quick; the review may read it with the
//! Full Parser and count a little differently, so its limit has some room.

use super::receipt::{new_approval, Receipts, State};
use super::{cost, layout, text, MIN_WORDS};
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;

/// Room for a PDF's count to differ once it is read in full.
const ROOM: f64 = 1.15;
/// Words a page of a paper can hold, for a scan whose text can't be counted.
const WORDS_A_PAGE: usize = 700;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Amount {
    pub words: usize,
    pub cost: f64,
    /// The most the review will send under this price.
    pub max_words: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Earlier {
    pub run_id: String,
    pub checked_at: String,
    /// Sent, with the result still to be collected.
    pub unfinished: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Quote {
    /// Pays for one check.
    pub approval: String,
    /// Absent when Pipeline can't tell where the main text ends.
    pub main: Option<Amount>,
    pub whole: Amount,
    /// A scan: the price is the most it can be, not a count.
    pub up_to: bool,
    /// The most a review may cost, when Settings has a limit.
    pub limit: Option<f64>,
    /// The document, unchanged since, was already checked.
    pub earlier: Option<Earlier>,
    pub earlier_with_appendices: Option<Earlier>,
}

fn amount(words: usize, exact: bool) -> Amount {
    let max_words = if exact {
        words
    } else {
        (words as f64 * ROOM).ceil() as usize + 100
    };
    Amount {
        words,
        cost: cost(words),
        max_words,
    }
}

/// The amounts for a readable text.
fn count(source: &str, method: &str) -> (Option<Amount>, Amount) {
    let whole = text::select(source, method, true);
    let exact = method != layout::METHOD;
    let main = whole
        .bounded
        .then(|| amount(text::select(source, method, false).words(), exact));
    (main, amount(whole.words(), exact))
}

fn is_pdf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

/// The newest check of this file that is still in Review history, if the file
/// hasn't changed since.
fn earlier(receipts: &Receipts, path: &Path, appendices: bool) -> Option<Earlier> {
    let changed: chrono::DateTime<chrono::Utc> = newest_change(path)?.into();
    let selected = path.canonicalize().ok()?;
    receipts
        .all()
        .into_iter()
        .filter(|receipt| receipt.appendices == appendices)
        .filter(|receipt| matches!(receipt.state, State::Done | State::Sent))
        .find_map(|receipt| {
            let sent = chrono::DateTime::parse_from_rfc3339(&receipt.created).ok()?;
            if sent < changed {
                return None;
            }
            let manifest = crate::runs::load_manifest(&receipt.run).ok()?;
            let reviewed = Path::new(&manifest.input_path).canonicalize().ok()?;
            (reviewed == selected).then_some(Earlier {
                run_id: receipt.run,
                checked_at: receipt.created,
                unfinished: receipt.state == State::Sent,
            })
        })
}

/// When the document last changed. A LaTeX paper is as new as the newest source
/// file it is made of.
fn newest_change(path: &Path) -> Option<std::time::SystemTime> {
    use crate::pipeline::extract::{latex_files, select_main_tex};
    let tex = |path: &Path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("tex"))
    };
    let main = if path.is_dir() {
        select_main_tex(path).main()?
    } else {
        path.to_path_buf()
    };
    if !tex(&main) {
        return std::fs::metadata(&main).ok()?.modified().ok();
    }
    latex_files(&main)
        .ok()?
        .iter()
        .filter(|(file, _)| tex(file))
        .map(|(file, _)| std::fs::metadata(file).ok()?.modified().ok())
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .max()
}

/// The document's readable text, without a model and without the minutes the
/// Full Parser takes, and how it was read.
async fn read(path: &str) -> Result<(String, String), String> {
    let events: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let reading = crate::pipeline_config::ExtractionConfig {
        method: layout::METHOD.into(),
        ..Default::default()
    };
    let extraction = crate::pipeline::extract::extract(&events, path, &reading).await?;
    Ok((extraction.text, extraction.method))
}

/// Refuses a document the review couldn't read in order either. With the Full
/// Parser installed it can, and the words counted here are the same.
fn in_order(source: &str, method: &str) -> Result<(), String> {
    let parser = crate::settings::resolve_pdf_extractor("local") != layout::METHOD;
    if !parser && super::mixes_columns(source, method) {
        return Err(super::two_columns());
    }
    Ok(())
}

/// The text a check of this document would send, for the researcher to read
/// first. Contacts nobody.
#[tauri::command]
pub(crate) async fn pangram_text(path: String, appendices: bool) -> Result<String, String> {
    let (source, method) = read(&path).await?;
    in_order(&source, &method)?;
    tokio::task::spawn_blocking(move || text::select(&source, &method, appendices).text)
        .await
        .map_err(|_| "Couldn’t read this document.".into())
}

/// Counts and prices the prose of a document, reading it on this computer.
#[tauri::command]
pub(crate) async fn pangram_quote(path: String) -> Result<Quote, String> {
    let file = std::path::PathBuf::from(&path);
    let counted = match read(&path).await {
        Ok((source, method)) => {
            in_order(&source, &method)?;
            Ok(tokio::task::spawn_blocking(move || count(&source, &method))
                .await
                .map_err(|_| "Couldn’t count the words in this document.")?)
        }
        Err(error) => Err(error),
    };
    let few = |words: usize| {
        format!("Pangram needs at least {MIN_WORDS} words, and Pipeline found {words} in this document.")
    };
    let (main, whole, up_to) = match counted {
        Ok((main, whole)) if whole.words >= MIN_WORDS => (main, whole, false),
        // A scan has no text of its own to count, only pages.
        counted if is_pdf(&file) => {
            let pdf = file.clone();
            let pages =
                tokio::task::spawn_blocking(move || crate::pipeline::extract::pdf_page_count(&pdf))
                    .await
                    .ok()
                    .flatten();
            match (pages, counted) {
                (Some(pages), _) => (None, scan(pages), true),
                (None, Ok((_, whole))) => return Err(few(whole.words)),
                (None, Err(error)) => return Err(error),
            }
        }
        Ok((_, whole)) => return Err(few(whole.words)),
        Err(error) => return Err(error),
    };
    let main = main.filter(|main| main.words >= MIN_WORDS);
    let receipts = Receipts::on_this_computer()?;
    let (earlier_main, earlier_whole) = tokio::task::spawn_blocking(move || {
        (
            earlier(&receipts, &file, false),
            earlier(&receipts, &file, true),
        )
    })
    .await
    .unwrap_or_default();
    Ok(Quote {
        approval: new_approval()?,
        main,
        whole,
        up_to,
        limit: super::spending_limit(),
        earlier: earlier_main,
        earlier_with_appendices: earlier_whole,
    })
}

fn scan(pages: u32) -> Amount {
    let words = pages.max(1) as usize * WORDS_A_PAGE;
    Amount {
        words,
        cost: cost(words),
        max_words: words,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_started_block_of_a_hundred_words_is_billed() {
        assert_eq!(cost(100), 0.05);
        assert!((cost(101) - 0.10).abs() < 1e-9);
        assert!((cost(11_420) - 5.75).abs() < 1e-9);
    }

    #[test]
    fn a_pdf_count_has_room_and_a_source_count_does_not() {
        let exact = amount(1_000, true);
        assert_eq!((exact.words, exact.max_words), (1_000, 1_000));
        let read_later = amount(1_000, false);
        assert_eq!(read_later.words, 1_000);
        assert_eq!(read_later.max_words, 1_250);
        assert_eq!(exact.cost, read_later.cost);
    }

    #[test]
    fn both_amounts_come_from_the_same_text() {
        let paper = format!(
            "# 1 Introduction\n\n{}\n\n# 2 Conclusion\n\n{}\n\n# References\n\nCard, D. 1994. Wages. AER.\n\n# A Appendix\n\n{}\n",
            "The line cut the trip to the port for women in the hills. ".repeat(20),
            "It mattered because it reached the harbor and little else there. ".repeat(4),
            "We matched every address in the survey to the nearest station. ".repeat(10),
        );
        let (main, whole) = count(&paper, "latex");
        let main = main.unwrap();
        assert!(
            main.words >= 280 && whole.words == main.words + 110,
            "{main:?} {whole:?}"
        );
        let (main, _) = count(
            "A short memo that never says where it ends, about buses.",
            "text",
        );
        assert_eq!(main, None);
    }

    #[tokio::test]
    async fn a_latex_file_is_read_and_counted_as_the_review_will() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("paper.tex");
        let sentence = "The line cut the trip to the port for women in the hills. ";
        std::fs::write(
            &file,
            format!(
                "\\documentclass{{article}}\n\\begin{{document}}\n\\section{{Introduction}}\n{}\\citep{{card1994}} It rose by $\\beta$.\n\n\\begin{{table}}\n\\caption{{Sample}}\n\\begin{{tabular}}{{ll}}\nHarbor & 1,204 \\\\\n\\end{{tabular}}\n\\end{{table}}\n\n\\section{{Conclusion}}\n{}\n\\bibliography{{refs}}\n\\end{{document}}\n",
                sentence.repeat(6),
                sentence.repeat(2),
            ),
        )
        .unwrap();
        let (source, method) = read(file.to_str().unwrap()).await.unwrap();
        assert_ne!(method, layout::METHOD);
        let (main, whole) = count(&source, &method);
        let main = main.expect("the bibliography ends the main text");
        // Eight sentences of thirteen words and one of four.
        assert_eq!((main.words, whole.words), (108, 108));
        assert_eq!(main.max_words, 108);
        let sent = pangram_text(file.to_string_lossy().into_owned(), false)
            .await
            .unwrap();
        assert!(sent.contains("in the hills. It rose by β."), "{sent}");
        for left in ["Harbor", "card1994", "tabular", "Sample", "documentclass"] {
            assert!(!sent.contains(left), "{left}: {sent}");
        }
    }

    #[test]
    fn an_earlier_check_counts_only_while_the_file_is_unchanged() {
        let folder = tempfile::tempdir().unwrap();
        let receipts = Receipts::at(&folder.path().join("checks"));
        let file = folder.path().join("paper.tex");
        std::fs::write(&file, "text").unwrap();
        // No receipt, and a receipt whose review is gone, both mean no.
        assert_eq!(earlier(&receipts, &file, false), None);
        receipts
            .save(&super::super::receipt::Receipt {
                approval: new_approval().unwrap(),
                state: State::Done,
                task: "t".into(),
                text: "h".into(),
                words: 100,
                appendices: false,
                run: "missing-run".into(),
                created: chrono::Utc::now().to_rfc3339(),
            })
            .unwrap();
        assert_eq!(earlier(&receipts, &file, false), None);
        assert!(newest_change(&file).is_some());
    }

    #[test]
    fn a_latex_paper_is_as_new_as_its_newest_section() {
        let folder = tempfile::tempdir().unwrap();
        let main = folder.path().join("main.tex");
        std::fs::create_dir(folder.path().join("sections")).unwrap();
        std::fs::write(
            &main,
            "\\documentclass{article}\n\\begin{document}\n\\input{sections/intro}\n\\end{document}\n",
        )
        .unwrap();
        let section = folder.path().join("sections/intro.tex");
        std::fs::write(&section, "Buses run late.").unwrap();
        std::fs::write(folder.path().join("notes.tex"), "Not in the paper.").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        let touch = |path: &Path, time| {
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };
        touch(&folder.path().join("notes.tex"), later);
        assert!(newest_change(&main).unwrap() < later);
        touch(&section, later);
        assert_eq!(newest_change(&main), newest_change(folder.path()));
        assert!(newest_change(&main).unwrap() >= later - std::time::Duration::from_secs(2));
    }
}
