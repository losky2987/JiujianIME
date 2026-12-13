use crate::dictionary_format::MAX_WORD_SYLLABLES;
use crate::syllables::Syllables;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

const HEADER: &str = "JiujianIME user lexicon v1";
const MAX_RECORDS: usize = 4096;
const MAX_WEIGHT: u32 = 4096;
const MAX_TEXT: usize = 32;

pub const KEY: &str = "engine.learning.v1";
pub const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Word(String, String),
    Transition(String, String),
}

#[derive(Clone, Copy)]
struct Stat {
    weight: u32,
    day: u32,
}

impl Stat {
    fn at(self, day: u32) -> u32 {
        let age = day.saturating_sub(self.day);
        let weight = self.weight.checked_shr(age / 30).unwrap_or(0);
        weight - weight * (age % 30) / 60
    }

    fn score(self, day: u32) -> i32 {
        // A stepped logarithmic score keeps repeated selections useful but bounded.
        self.at(day)
            .checked_ilog2()
            .map_or(0, |log| 7 + log as i32 * 3)
    }
}

#[derive(Default)]
pub struct Learning {
    entries: BTreeMap<Key, Stat>,
}

impl Learning {
    pub fn parse(text: &str, day: u32) -> Option<Self> {
        if text.len() > MAX_BYTES {
            return None;
        }
        let mut lines = text.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let mut result = Self::default();
        for (index, line) in lines.enumerate() {
            if index >= MAX_RECORDS {
                return None;
            }
            let [kind, first, second, weight, timestamp]: [&str; 5] =
                line.splitn(6, '\t').collect::<Vec<_>>().try_into().ok()?;
            if !valid_word(second) {
                return None;
            }
            let key = match kind {
                "w" if valid_pinyin(first, second) => Key::Word(first.into(), second.into()),
                "b" if valid_word(first) => Key::Transition(first.into(), second.into()),
                _ => return None,
            };
            let stat = Stat {
                weight: weight.parse().ok()?,
                day: timestamp.parse::<u32>().ok()?.min(day),
            };
            if !(1..=MAX_WEIGHT).contains(&stat.weight)
                || result.entries.insert(key, stat).is_some()
            {
                return None;
            }
        }
        result.prune(day);
        Some(result)
    }

    pub fn serialize(&self) -> String {
        let mut result = format!("{HEADER}\n");
        for (key, stat) in &self.entries {
            let (kind, first, second) = match key {
                Key::Word(pinyin, word) => ('w', pinyin, word),
                Key::Transition(previous, word) => ('b', previous, word),
            };
            writeln!(
                result,
                "{kind}\t{first}\t{second}\t{}\t{}",
                stat.weight, stat.day
            )
            .unwrap();
        }
        result
    }

    pub fn merge(&mut self, other: &Self, day: u32) {
        for (key, stat) in &other.entries {
            let stored = self.entries.entry(key.clone()).or_insert(*stat);
            if (stat.at(day), stat.day) > (stored.at(day), stored.day) {
                *stored = *stat;
            }
        }
        self.prune(day);
    }

    pub fn record(&mut self, previous: &str, word: &str, pinyin: &str, day: u32) {
        if valid_word(word) {
            if valid_pinyin(pinyin, word) {
                self.increment(Key::Word(pinyin.into(), word.into()), day);
            }
            if valid_word(previous) {
                self.increment(Key::Transition(previous.into(), word.into()), day);
            }
        }
    }

    pub fn record_phrase(&mut self, phrase: &str, pinyin: &str, day: u32) {
        if valid_word(phrase) && valid_pinyin(pinyin, phrase) {
            self.increment(Key::Word(pinyin.into(), phrase.into()), day);
        }
    }

    fn increment(&mut self, key: Key, day: u32) {
        let stat = self.entries.entry(key).or_insert(Stat { weight: 0, day });
        *stat = Stat {
            weight: (stat.at(day) + 1).min(MAX_WEIGHT),
            day,
        };
    }

    pub fn prune(&mut self, day: u32) {
        self.entries.retain(|_, stat| stat.at(day) > 0);
        if self.entries.len() > MAX_RECORDS {
            let mut ranks: Vec<_> = self
                .entries
                .iter()
                .map(|(key, stat)| (stat.at(day), stat.day, key.clone()))
                .collect();
            ranks.sort_unstable();
            let count = ranks.len() - MAX_RECORDS;
            for (_, _, key) in ranks.into_iter().take(count) {
                self.entries.remove(&key);
            }
        }
    }

    pub fn words(&self, pinyin: &str, day: u32) -> impl Iterator<Item = (&str, i32)> {
        let start = Key::Word(pinyin.into(), String::new());
        self.entries
            .range(start..)
            .map_while(move |(key, stat)| match key {
                Key::Word(spelling, word) if spelling == pinyin => {
                    Some((word.as_str(), stat.score(day)))
                }
                _ => None,
            })
            .filter(|&(_, score)| score > 0)
    }

    pub fn has_longer_word(&self, pinyin: &str) -> bool {
        let prefix = format!("{pinyin}'");
        let start = Key::Word(prefix.clone(), String::new());
        self.entries.range(start..).next().is_some_and(
            |(key, _)| matches!(key, Key::Word(spelling, _) if spelling.starts_with(&prefix)),
        )
    }

    fn transitions(&self, previous: &str, day: u32) -> impl Iterator<Item = (&str, i32)> {
        let start = Key::Transition(previous.into(), String::new());
        self.entries
            .range(start..)
            .map_while(move |(key, stat)| match key {
                Key::Transition(first, word) if first == previous => {
                    Some((word.as_str(), stat.score(day)))
                }
                _ => None,
            })
            .filter(|&(_, score)| score > 0)
    }

    pub fn transition(&self, previous: &str, next: &str, day: u32) -> i32 {
        self.transitions(previous, day)
            .find(|&(word, _)| word == next)
            .map_or(0, |(_, score)| score)
    }

    pub fn pronunciations(&self, word: &str, day: u32) -> Option<&str> {
        self.entries
            .iter()
            .filter_map(|(key, stat)| match key {
                Key::Word(pinyin, entry) if entry == word && stat.at(day) > 0 => {
                    Some((stat.at(day), pinyin.as_str()))
                }
                _ => None,
            })
            .max()
            .map(|(_, pinyin)| pinyin)
    }
}

fn valid_word(word: &str) -> bool {
    !word.is_empty() && word.chars().count() <= MAX_TEXT && word.chars().all(|c| !c.is_control())
}

fn valid_pinyin(pinyin: &str, word: &str) -> bool {
    let syllables = pinyin.split('\'');
    let count = syllables.clone().count();
    count <= MAX_WORD_SYLLABLES
        && count == word.chars().count()
        && syllables
            .into_iter()
            .all(|syllable| Syllables::global().contains(syllable))
}

pub fn today() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .div_euclid(86_400) as u32
}

pub struct LanguageModel {
    transitions: HashMap<&'static str, HashMap<&'static str, i32>>,
}

impl LanguageModel {
    pub fn new() -> Self {
        let mut transitions: HashMap<_, HashMap<_, _>> = HashMap::new();
        for line in include_str!("../data/words.tsv")
            .lines()
            .filter(|line| !line.starts_with('#'))
        {
            if let Some((before, fields)) = line.split_once('>')
                && let Some((after, weight)) = fields.split_once('|')
                && let Ok(weight) = weight.parse()
            {
                transitions.entry(before).or_default().insert(after, weight);
            }
        }
        Self { transitions }
    }

    pub fn transition(&self, previous: &str, next: &str) -> i32 {
        self.transitions
            .get(previous)
            .and_then(|terms| terms.get(next))
            .copied()
            .unwrap_or(0)
    }

    pub fn predictions(&self, learning: &Learning, previous: &str, day: u32) -> Vec<(String, i32)> {
        let mut values = BTreeMap::new();
        if let Some(entries) = self.transitions.get(previous) {
            values.extend(
                entries
                    .iter()
                    .map(|(&word, &score)| (word.to_owned(), score)),
            );
        }
        for (word, score) in learning.transitions(previous, day) {
            *values.entry(word.to_owned()).or_default() += score;
        }
        values.into_iter().collect()
    }
}
