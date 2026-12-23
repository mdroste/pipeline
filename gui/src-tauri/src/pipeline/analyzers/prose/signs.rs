//! Signs that prose may have been written by a language model: constructions
//! that such prose uses far more than published papers do. One sign says
//! nothing, since people write every one of them. Two in a sentence, or one
//! used all through a document, is worth an editor's judgment.
//!
//! The signs change as models do, so each belongs here only while it separates
//! the two kinds of prose. Measure a new one on both before adding it. The
//! last two come from studies of earlier models.
use std::sync::LazyLock;

pub(super) struct Sign {
    /// What an editor is told the sentence has.
    pub name: &'static str,
    /// Its rate in economics papers from before such models, in sentences per
    /// 1,000 words: the median paper, and the most in all but one of eleven.
    pub published: (f64, f64),
    regex: LazyLock<regex::Regex>,
    /// Words that make a match ordinary when they are its first group.
    except: &'static [&'static str],
}

macro_rules! sign {
    ($name:literal, $published:expr, $except:expr, $regex:literal) => {
        Sign {
            name: $name,
            published: $published,
            regex: LazyLock::new(|| regex::Regex::new($regex).expect("valid sign pattern")),
            except: $except,
        }
    };
}

pub(super) static SIGNS: [Sign; 15] = [
    sign!(
        "“X, not Y”",
        (0.3, 0.5),
        &[
            "only",
            "yet",
            "until",
            "surprising",
            "surprisingly",
            "necessarily",
            "all",
            "every",
            "always",
            "so"
        ],
        r"(?i)(?:[,;:—–]|\s-)\s?(?:(?:and|but|or) )?not ([a-z]+)\b|\bnot only\b|\b(?:is|are|was|were|do|does|did) not [^.;:]{3,80}[;:] (?:it|they|instead|rather)\b"
    ),
    sign!(
        "“rather than”",
        (0.3, 0.7),
        &[],
        r"(?i)\b(?:rather than|as opposed to)\b"
    ),
    sign!(
        "an instruction on how to read something",
        (0.1, 0.3),
        &[],
        r"(?i)\bcaveats?\b|\b(?:should|must|can|cannot) (?:(?:not|therefore|thus|also|only) )*be (?:read|interpreted|viewed|treated|understood|taken|confused|construed)\b|\bnot the same (?:\w+ )?objects?\b|\bwhen (?:I|we|it is|they are) interpret\w*|\beither way\b|\btakes? (?:a|no) stand\b|\b(?:is|are) not (?:intended|meant) to\b"
    ),
    sign!(
        "a denial",
        (0.3, 0.5),
        &[],
        r"(?i)\b(?:I|we) (?:do|make) (?:not|no) \w+|\bdo(?:es)? not (?:by itself|themselves|itself|separately|directly|necessarily|rely|require|identify|distinguish|establish|isolate|depend|appear)\b|\b(?:by itself|on (?:its|their) own)\b|\bcannot (?:separate|distinguish|identify|rule out|be separated|be distinguished)\b"
    ),
    sign!(
        "a count or an announcement",
        (0.3, 0.5),
        &[],
        r"(?i)\b(?:two|three|four|five|several|a few) (?:\w+ ){0,2}(?:reasons|features|properties|results|remarks|lessons|implications|observations|facts|points|purposes|respects|measurements|checks|sources|differences|advantages|patterns|pieces of)\b|\b(?:are in order|deserves? emphasis|(?:is|are) worth (?:noting|emphasizing|stressing)|opposite implications|this leads to|this gives rise to)\b|^(?:Importantly|Notably|Crucially|Critically|Remarkably|Strikingly),"
    ),
    sign!(
        "a remark about the text",
        (0.2, 0.9),
        &[],
        r"(?i)\bmakes? (?:the role|clear|explicit|precise|transparent)\b|\bclarif(?:y|ies) (?:the|how|why|what)\b|\bin (?:what|this|the) sense\b|\b(?:states|says) that\b|\bthis is (?:why|how|what)\b|\bis what (?:makes|allows|lets)\b|\bwhat (?:remains|matters|differs) (?:is|are)\b|, that is, |\bin other words\b|\bput differently\b"
    ),
    sign!(
        "a semicolon joining sentences",
        (0.2, 2.3),
        &["and", "or", "see"],
        r"; ?([a-z]+)"
    ),
    sign!(
        "a colon before the point",
        (0.8, 1.2),
        &[],
        r"[a-z)X]: ([a-z]+)"
    ),
    sign!(
        "an abstract part (object, block, counterpart)",
        (0.1, 0.6),
        &[],
        r"(?i)\b(?:objects?|blocks?|footprints?|divisors?|counterparts?|wedges?|machinery|crosswalk|primitives?|loadings?|bookkeeping|margins?|ingredients?|scaffold\w*)\b"
    ),
    sign!(
        "an abstract verb (governs, embeds, absorbs)",
        (0.5, 1.5),
        &[],
        r"(?i)\b(?:governs?|governed|embed\w*|delivers?|disciplin(?:e|es|ed|ing)|absorb\w*|pins? down|loads? on|maps? (?:in)?to|collects|carr(?:y|ies)|anchors?|recovers?|isolates?|nets? out|feeds? (?:in)?to|operates? through|speaks? to|shuts? down|load-bearing)\b"
    ),
    sign!(
        "“reading” for an interpretation",
        (0.0, 0.1),
        &[],
        r"(?i)\bread(?:ing|ings)? (?:\S+ ){0,4}(?:as|through)\b|\b(?:this|that|second|first|one|my|our|two) readings?\b"
    ),
    sign!(
        "“only through” or “enters”",
        (0.0, 0.1),
        &[],
        r"(?i)\bonly through\b|\bthrough only\b|\benters? (?:the|only|into|both|through|as|twice)\b|\bdo(?:es)? not enter\b"
    ),
    sign!(
        "emphasis on exactness",
        (0.5, 1.2),
        &[],
        r"(?i)\b(?:exactly|precisely|entirely|solely|in (?:its|their) own right|whatever (?:the|one|its)|whether or not|regardless of|at all|itself|themselves|alone)\b"
    ),
    sign!(
        "a stock phrase",
        (0.3, 0.7),
        &[],
        r"(?i)\b(?:delv(?:e|es|ing)|tapestry|seamless(?:ly)?|holistic(?:ally)?|pivotal|multifaceted|testament to|underscor(?:e|es|ed|ing)|shed(?:s|ding)? (?:new )?light|pav(?:e|es|ed|ing) the way|unlock(?:s|ed|ing)?|harness(?:es|ed|ing)?|play(?:s|ed)? an? \w+ role|a wide (?:range|array|variety) of|unified (?:framework|assessment|treatment|account)|comprehensive (?:assessment|account|analysis|framework)|strikingly|unprecedented|groundbreaking|novel (?:insight|framework|approach|lens)|important implications|far-reaching)\b"
    ),
    sign!(
        "a trailing comment",
        (0.0, 0.3),
        &[],
        r", (?:thereby |thus )?(?:making|highlighting|underscoring|emphasizing|reinforcing|ensuring|enabling|demonstrating|illustrating|showcasing|contributing to|raising (?:the )?questions?)\b[^.;]{8,}[.]$"
    ),
];

/// `text` with formulas and dated citations out of the way: their marks are
/// not the author's punctuation.
fn plain(text: &str) -> String {
    static FORMULA: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\$[^$]*\$").expect("valid formula pattern"));
    static CITATION: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\s?[(\[][^()\[\]]*(?:(?:19|20)\d\d|\?)[^()\[\]]*[)\]]")
            .expect("valid citation pattern")
    });
    CITATION
        .replace_all(&FORMULA.replace_all(text, "X"), "")
        .into_owned()
}

/// The signs `sentence` has, as indexes into [`SIGNS`].
pub(super) fn find(sentence: &str) -> Vec<usize> {
    let text = plain(sentence);
    SIGNS
        .iter()
        .enumerate()
        .filter(|(_, sign)| {
            sign.regex.captures_iter(&text).any(|found| {
                found.get(1).is_none_or(|word| {
                    !sign.except.contains(&word.as_str().to_lowercase().as_str())
                })
            })
        })
        .map(|(index, _)| index)
        .collect()
}

/// How many signs `sentence` has.
pub(crate) fn count(sentence: &str) -> usize {
    find(sentence).len()
}

/// The constructions a rewrite most often slips in. The other signs are too
/// common in good replacements to hold against one.
const SLIPS: [&str; 6] = [
    "“X, not Y”",
    "“rather than”",
    "a semicolon joining sentences",
    "“reading” for an interpretation",
    "a stock phrase",
    "a trailing comment",
];

/// A slip that `new` has and `original` doesn't.
pub(crate) fn added_slip(original: &str, new: &str) -> Option<&'static str> {
    let before = find(original);
    find(new)
        .into_iter()
        .filter(|index| !before.contains(index))
        .map(|index| SIGNS[index].name)
        .find(|name| SLIPS.contains(name))
}
