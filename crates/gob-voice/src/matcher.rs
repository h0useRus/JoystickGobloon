//! Which phrase a recognized text means. The recognizer writes down whatever it hears; this picks
//! the closest phrase of the profile by letters (so "lights of" still finds "lights on" or "lights
//! off", and a different word ending still finds its phrase) and says how sure that is: close to
//! one phrase and clearly further from the phrases of other commands.

/// The result of one utterance.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    /// Index into the phrases; `None` = nothing heard or no phrases.
    pub phrase: Option<usize>,
    /// What was heard, empty for silence.
    pub text: String,
    /// How sure the match is, 0.0..=1.0 (see [`best`]).
    pub confidence: f32,
}

/// What `text` (the recognizer's, in `language`) means among `phrases`: (command, phrase).
pub fn hear(text: &str, phrases: &[(u32, String)], language: &str) -> Heard {
    let found = best(text, phrases, language);
    Heard {
        phrase: found.map(|f| f.0),
        text: text.to_string(),
        confidence: found.map_or(0.0, |f| f.1),
    }
}

/// The phrase `text` means: its index in `phrases` (command, phrase) and a confidence
/// 0.0..=1.0; `None` when there is no text or no phrase. Only phrases of other commands count as
/// rivals: a command's own phrases, or the same phrase twice, do not make it less sure.
pub fn best(text: &str, phrases: &[(u32, String)], language: &str) -> Option<(usize, f32)> {
    let heard = normalize(text, language);
    if heard.is_empty() {
        return None;
    }
    let mut scores: Vec<(usize, u32, f32)> = phrases
        .iter()
        .enumerate()
        .map(|(i, (command, p))| (i, *command, score(&heard, &normalize(p, language))))
        .collect();
    scores.sort_by(|a, b| b.2.total_cmp(&a.2));
    let &(index, command, top) = scores.first()?;
    let runner_up = scores.iter().find(|s| s.1 != command).map_or(0.0, |s| s.2);
    Some((index, top * clarity(top - runner_up)))
}

/// The `count` phrases most like `text`, closest first.
pub(crate) fn closest(text: &str, phrases: &[String], count: usize, language: &str) -> Vec<String> {
    let heard = normalize(text, language);
    let mut scores: Vec<(f32, &String)> = phrases
        .iter()
        .map(|p| (similarity(&heard, &normalize(p, language)), p))
        .collect();
    scores.sort_by(|a, b| b.0.total_cmp(&a.0));
    scores
        .into_iter()
        .take(count)
        .map(|(_, p)| p.clone())
        .collect()
}

/// How well `heard` matches `phrase`: their similarity, stricter for a short phrase. One wrong
/// letter of a four-letter word ("five" for "fire") is too far to be sure, while a long phrase
/// keeps its plain similarity (so a different word ending still passes).
fn score(heard: &str, phrase: &str) -> f32 {
    let length = phrase.chars().count().max(1) as f32;
    let strictness = (SHORT / length).clamp(1.0, 3.0);
    similarity(heard, phrase).powf(strictness)
}

/// Phrases shorter than this many characters are scored more strictly (see [`score`]).
const SHORT: f32 = 12.0;

/// How far ahead of the next phrase the best one must be to keep its whole score: a smaller lead
/// lowers it, down to half for a tie (two phrases heard equally well).
const CLEAR_LEAD: f32 = 0.2;

fn clarity(lead: f32) -> f32 {
    (0.5 + lead / CLEAR_LEAD * 0.5).clamp(0.5, 1.0)
}

/// Lower case letters, words split by single spaces, punctuation dropped; numbers up to 20 in the
/// words of `language`: the recognizer writes "2" or "two" as it likes, and so does the user.
pub fn normalize(text: &str, language: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let numbers = numbers(language);
    // Chinese has no spaces: a number stays joined to the characters around it.
    let joined = language.starts_with("zh");
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let mut rest = word;
        let mut first = true;
        while let Some(c) = rest.chars().next() {
            let digits = c.is_ascii_digit();
            let end = rest
                .find(|c: char| c.is_ascii_digit() != digits)
                .unwrap_or(rest.len());
            let (part, after) = rest.split_at(end);
            rest = after;
            if !out.is_empty() && (first || !joined) {
                out.push(' ');
            }
            first = false;
            let number = part.parse::<usize>().ok().and_then(|n| numbers.get(n));
            match number {
                Some(n) if digits => out.push_str(n),
                _ => out.extend(part.chars().flat_map(char::to_lowercase)),
            }
        }
    }
    out
}

/// 0 to 20 in the words of `language`; none for a language without voice commands.
fn numbers(language: &str) -> &'static [&'static str] {
    match language.get(..2).unwrap_or_default() {
        "en" => &[
            "zero",
            "one",
            "two",
            "three",
            "four",
            "five",
            "six",
            "seven",
            "eight",
            "nine",
            "ten",
            "eleven",
            "twelve",
            "thirteen",
            "fourteen",
            "fifteen",
            "sixteen",
            "seventeen",
            "eighteen",
            "nineteen",
            "twenty",
        ],
        "de" => &[
            "null",
            "eins",
            "zwei",
            "drei",
            "vier",
            "fünf",
            "sechs",
            "sieben",
            "acht",
            "neun",
            "zehn",
            "elf",
            "zwölf",
            "dreizehn",
            "vierzehn",
            "fünfzehn",
            "sechzehn",
            "siebzehn",
            "achtzehn",
            "neunzehn",
            "zwanzig",
        ],
        "es" => &[
            "cero",
            "uno",
            "dos",
            "tres",
            "cuatro",
            "cinco",
            "seis",
            "siete",
            "ocho",
            "nueve",
            "diez",
            "once",
            "doce",
            "trece",
            "catorce",
            "quince",
            "dieciséis",
            "diecisiete",
            "dieciocho",
            "diecinueve",
            "veinte",
        ],
        "fr" => &[
            "zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf", "dix",
            "onze", "douze", "treize", "quatorze", "quinze", "seize", "dix sept", "dix huit",
            "dix neuf", "vingt",
        ],
        "ko" => &[
            "영", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구", "십", "십일", "십이",
            "십삼", "십사", "십오", "십육", "십칠", "십팔", "십구", "이십",
        ],
        "ru" => &[
            "ноль",
            "один",
            "два",
            "три",
            "четыре",
            "пять",
            "шесть",
            "семь",
            "восемь",
            "девять",
            "десять",
            "одиннадцать",
            "двенадцать",
            "тринадцать",
            "четырнадцать",
            "пятнадцать",
            "шестнадцать",
            "семнадцать",
            "восемнадцать",
            "девятнадцать",
            "двадцать",
        ],
        "zh" => &[
            "零", "一", "二", "三", "四", "五", "六", "七", "八", "九", "十", "十一", "十二",
            "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十",
        ],
        _ => &[],
    }
}

/// 1.0 for the same text, 0.0 for nothing in common: edit distance over characters, relative to
/// the longer one.
fn similarity(a: &str, b: &str) -> f32 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.0;
    }
    1.0 - distance(&a, &b) as f32 / longest as f32
}

/// Levenshtein distance, one row at a time.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if ca == cb {
                diagonal
            } else {
                1 + diagonal.min(above).min(row[j])
            };
            diagonal = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each phrase a command of its own.
    fn phrases(list: &[&str]) -> Vec<(u32, String)> {
        list.iter()
            .enumerate()
            .map(|(i, s)| (i as u32, s.to_string()))
            .collect()
    }

    #[test]
    fn normalizes_case_and_punctuation() {
        assert_eq!(normalize("  Lights, ON! ", "en"), "lights on");
        assert_eq!(normalize("Фары — включить.", "en"), "фары включить");
        assert_eq!(normalize("打开地图。", "en"), "打开地图");
        assert_eq!(normalize("...", "en"), "");
    }

    #[test]
    fn exact_text_is_sure() {
        let p = phrases(&["landing gear", "lights on", "lights off"]);
        let (i, c) = best("Landing gear.", &p, "en").unwrap();
        assert_eq!(i, 0);
        assert!(c > 0.95, "{c}");
    }

    #[test]
    fn a_slip_still_finds_the_phrase() {
        let p = phrases(&["landing gear", "request landing", "eject"]);
        let (i, c) = best("landing gears", &p, "en").unwrap();
        assert_eq!(i, 0);
        assert!(c > 0.8, "{c}");
        // Another word ending.
        let p = phrases(&["фары включить", "открыть карту"]);
        let (i, c) = best("фары включи", &p, "en").unwrap();
        assert_eq!(i, 0);
        assert!(c > 0.8, "{c}");
    }

    #[test]
    fn halfway_between_two_phrases_is_unsure() {
        let p = phrases(&["lights on", "lights off"]);
        let (_, c) = best("lights of", &p, "en").unwrap();
        assert!(c < 0.5, "{c}");
    }

    #[test]
    fn unrelated_speech_is_unsure() {
        let p = phrases(&["landing gear", "flaps down", "eject"]);
        let (_, c) = best("what time is it", &p, "en").unwrap();
        assert!(c < 0.5, "{c}");
    }

    #[test]
    fn nothing_heard_or_no_phrases() {
        assert_eq!(best("", &phrases(&["eject"]), "en"), None);
        assert_eq!(best("eject", &[], "en"), None);
    }

    #[test]
    fn phrases_of_one_command_are_no_rivals() {
        let p = vec![
            (1, "lights on".to_string()),
            (1, "light on".to_string()),
            (2, "gear down".to_string()),
        ];
        let (i, c) = best("lights on", &p, "en").unwrap();
        assert_eq!(i, 0);
        assert!(c > 0.95, "{c}");
        // The same phrase in two commands is a tie.
        let p = vec![(1, "eject".to_string()), (2, "eject".to_string())];
        assert!(best("eject", &p, "en").unwrap().1 <= 0.5);
    }

    #[test]
    fn one_letter_off_a_short_word_is_unsure() {
        let p = phrases(&["fire"]);
        let (_, c) = best("five", &p, "en").unwrap();
        assert!(c < 0.5, "{c}");
        assert!(best("fire", &p, "en").unwrap().1 > 0.95);
    }

    #[test]
    fn closest_phrases_come_first() {
        let p = ["eject", "gear down", "gear up"].map(String::from);
        assert_eq!(closest("Gear dawn.", &p, 2, "en"), ["gear down", "gear up"]);
    }

    #[test]
    fn numbers_match_in_digits_and_in_words() {
        assert_eq!(normalize("Flaps 2.", "en"), "flaps two");
        assert_eq!(normalize("F5", "en"), "f five");
        assert_eq!(normalize("Kanal 12", "de"), "kanal zwölf");
        assert_eq!(normalize("频道2", "zh"), "频道二");
        assert_eq!(normalize("heading 270", "en"), "heading 270");
        for lang in ["en", "de", "es", "fr", "ko", "ru", "zh"] {
            assert_eq!(numbers(lang).len(), 21, "{lang}");
        }
        let p = phrases(&["canal uno", "canal dos", "canal 3"]);
        for (text, i) in [("Canal 1.", 0), ("Canal 2.", 1), ("Canal tres.", 2)] {
            let (found, c) = best(text, &p, "es").unwrap();
            assert_eq!(found, i, "{text}");
            assert!(c > 0.95, "{text}: {c}");
        }
    }

    #[test]
    fn characters_without_spaces() {
        let p = phrases(&["打开地图", "放下起落架"]);
        assert_eq!(best("打开地图", &p, "en").map(|r| r.0), Some(0));
    }
}
