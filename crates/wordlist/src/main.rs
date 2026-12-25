//! Developer tool: expands Hunspell dictionaries into the word list TM-80 embeds.
//!
//! Usage: wordlist OUTPUT.fst EXTRAS.txt NAME.dic [NAME.dic ...]
//! Each `NAME.dic` needs its `NAME.aff` beside it.

use std::collections::{BTreeSet, HashMap};
use std::{env, fs};

struct Rule {
    strip: String,
    add: String,
    condition: Vec<CharSet>,
}

/// One position of an affix condition: `.`, a letter, `[abc]` or `[^abc]`.
struct CharSet {
    chars: String,
    negated: bool,
}

impl CharSet {
    fn matches(&self, c: char) -> bool {
        self.chars.contains(c) != self.negated
    }
}

#[derive(Default)]
struct Affix {
    prefix: bool,
    cross: bool,
    rules: Vec<Rule>,
}

fn parse_condition(text: &str) -> Vec<CharSet> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '.' => CharSet { chars: String::new(), negated: true },
            '[' => {
                let set: String = chars.by_ref().take_while(|&c| c != ']').collect();
                match set.strip_prefix('^') {
                    Some(rest) => CharSet { chars: rest.into(), negated: true },
                    None => CharSet { chars: set, negated: false },
                }
            }
            c => CharSet { chars: c.into(), negated: false },
        });
    }
    out
}

fn parse_affixes(text: &str) -> HashMap<char, Affix> {
    let mut affixes: HashMap<char, Affix> = HashMap::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 || !matches!(f[0], "PFX" | "SFX") {
            continue;
        }
        let flag = f[1].chars().next().unwrap();
        if f.len() == 4 {
            affixes.insert(flag, Affix { prefix: f[0] == "PFX", cross: f[2] == "Y", rules: vec![] });
        } else {
            let part = |s: &str| if s == "0" { String::new() } else { s.to_string() };
            affixes.get_mut(&flag).expect("affix header").rules.push(Rule {
                strip: part(f[2]),
                add: part(f[3]),
                condition: parse_condition(f[4]),
            });
        }
    }
    affixes
}

fn apply(word: &str, affix: &Affix) -> Vec<String> {
    let mut out = Vec::new();
    for rule in &affix.rules {
        let chars: Vec<char> = word.chars().collect();
        let n = rule.condition.len();
        if chars.len() < n {
            continue;
        }
        let part = if affix.prefix { &chars[..n] } else { &chars[chars.len() - n..] };
        if !part.iter().zip(&rule.condition).all(|(&c, set)| set.matches(c)) {
            continue;
        }
        if affix.prefix {
            if let Some(rest) = word.strip_prefix(&rule.strip) {
                out.push(format!("{}{rest}", rule.add));
            }
        } else if let Some(rest) = word.strip_suffix(&rule.strip) {
            out.push(format!("{rest}{}", rule.add));
        }
    }
    out
}

fn expand(entry: &str, affixes: &HashMap<char, Affix>) -> Vec<String> {
    let entry = entry.split_whitespace().next().unwrap_or("");
    let (word, flags) = entry.split_once('/').unwrap_or((entry, ""));
    // "c" marks pieces that are only valid inside compounds such as "11th".
    if word.is_empty() || flags.contains('c') {
        return vec![];
    }
    let mut out = vec![word.to_string()];
    let used: Vec<&Affix> = flags.chars().filter_map(|f| affixes.get(&f)).collect();
    for suffix in used.iter().filter(|a| !a.prefix) {
        out.extend(apply(word, suffix));
    }
    for prefix in used.iter().filter(|a| a.prefix) {
        out.extend(apply(word, prefix));
        for suffix in used.iter().filter(|a| !a.prefix && a.cross && prefix.cross) {
            for suffixed in apply(word, suffix) {
                out.extend(apply(&suffixed, prefix));
            }
        }
    }
    out
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [output, extras, dictionaries @ ..] = args.as_slice() else {
        panic!("usage: wordlist OUTPUT.fst EXTRAS.txt NAME.dic [NAME.dic ...]");
    };
    let mut words: BTreeSet<String> =
        fs::read_to_string(extras).unwrap().split_whitespace().map(String::from).collect();
    for path in dictionaries {
        let affixes = parse_affixes(&fs::read_to_string(path.replace(".dic", ".aff")).unwrap());
        for line in fs::read_to_string(path).unwrap().lines().skip(1) {
            words.extend(expand(line, &affixes));
        }
    }
    words.retain(|w| !w.chars().any(|c| c.is_ascii_digit()));
    let set = fst::Set::from_iter(&words).unwrap();
    fs::write(output, set.as_fst().as_bytes()).unwrap();
    println!("{} words, {} bytes", words.len(), set.as_fst().as_bytes().len());
}

#[cfg(test)]
mod tests {
    use super::*;

    const AFF: &str = "PFX U Y 1\nPFX U 0 un .\nSFX D Y 3\nSFX D 0 d e\nSFX D y ied [^aeiou]y\nSFX D 0 ed [^ey]\n";

    #[test]
    fn expands_suffixes_prefixes_and_both() {
        let affixes = parse_affixes(AFF);
        assert_eq!(expand("tie/UD", &affixes), ["tie", "tied", "untie", "untied"]);
        assert_eq!(expand("try/D", &affixes), ["try", "tried"]);
        assert_eq!(expand("plain", &affixes), ["plain"]);
    }

    #[test]
    fn skips_compound_only_pieces() {
        assert!(expand("1th/tc", &parse_affixes(AFF)).is_empty());
    }
}
