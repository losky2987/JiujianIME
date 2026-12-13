use crate::candidates::{Candidate, Kind};
use crate::dictionary::{Dictionary, ROOT};
use crate::dictionary_format::MAX_WORD_SYLLABLES;
use crate::input::InputState;
use crate::learning::{LanguageModel, Learning};
use crate::syllables::{Dag, Edge};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

const BEAM: usize = 16;
const PREFIX_BEAM: usize = 48;
const MAX_WORD_SPAN: usize = MAX_WORD_SYLLABLES * 7;
const WORD_BOUNDARY_COST: i32 = 9;

#[derive(PartialEq, Eq)]
struct Word {
    end: usize,
    text: String,
    pinyin: String,
    score: i32,
    syllables: usize,
}

struct Prefix {
    end: usize,
    spelling: String,
    node: Option<usize>,
    penalty: i32,
}

#[derive(Default)]
struct Path {
    text: String,
    pinyin: String,
    last: String,
    score: i32,
    words: usize,
}

#[derive(Default)]
pub struct Decoder {
    lattice: Vec<Vec<Word>>,
    beams: Vec<Vec<Path>>,
}

pub struct Context<'a> {
    pub dictionary: Dictionary<'a>,
    pub learning: &'a Learning,
    pub language: &'a LanguageModel,
    pub previous: &'a str,
    pub day: u32,
}

impl Decoder {
    pub fn decode(
        &mut self,
        context: &Context<'_>,
        input: &InputState,
        dag: &Dag,
        changed: usize,
    ) -> (Vec<Candidate>, Vec<Candidate>) {
        let length = input.digits.len();
        let reusable = changed
            .saturating_sub(MAX_WORD_SPAN)
            .min(self.lattice.len());
        let mut first_changed = length + 1;
        for start in reusable..length {
            let words = words_from(context, input, dag, start);
            if let Some(old) = self.lattice.get_mut(start) {
                if *old != words {
                    // This row may differ only in its long suffix. Reuse earlier beams.
                    first_changed = first_changed.min(first_different_end(old, &words));
                    *old = words;
                }
            } else {
                self.lattice.push(words);
                first_changed = first_changed.min(start + 1);
            }
        }
        self.lattice.truncate(length);
        self.beams.truncate(first_changed.min(length + 1));
        if self.beams.is_empty() {
            self.beams.push(vec![Path {
                last: context.previous.to_owned(),
                ..Path::default()
            }]);
        }
        let mut incoming = vec![Vec::new(); length + 1];
        for (start, words) in self.lattice.iter().enumerate() {
            for word in words.iter().filter(|word| word.end >= self.beams.len()) {
                incoming[word.end].push((start, word));
            }
        }
        for edges in incoming.iter().skip(self.beams.len()) {
            self.beams.push(extend_paths(context, &self.beams, edges));
        }

        let sentences = self.beams[length]
            .iter()
            .filter(|path| path.words > 1)
            .map(|path| Candidate {
                word: path.text.clone(),
                pinyin: path.pinyin.clone(),
                score: path.score,
                end: length,
                kind: Kind::Sentence,
            })
            .collect();
        let words = self
            .lattice
            .first()
            .into_iter()
            .flatten()
            .map(|word| Candidate {
                word: word.text.clone(),
                pinyin: word.pinyin.clone(),
                score: word.score + transition(context, context.previous, &word.text),
                end: word.end,
                kind: if word.syllables == 1 {
                    Kind::Character
                } else {
                    Kind::Phrase
                },
            })
            .collect();
        (sentences, words)
    }
}

pub fn lexical_weights<'a>(
    dictionary: &Dictionary<'a>,
    learning: &'a Learning,
    node: Option<usize>,
    spelling: &str,
    day: u32,
) -> HashMap<&'a str, i32> {
    let mut words = HashMap::new();
    if let Some(node) = node {
        words.extend(
            dictionary
                .words(node)
                .map(|(word, weight)| (word, weight / 4)),
        );
    }
    for (word, weight) in learning.words(spelling, day) {
        *words.entry(word).or_insert(21) += weight;
    }
    words
}

fn first_different_end(old: &[Word], new: &[Word]) -> usize {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    old.get(prefix)
        .into_iter()
        .chain(new.get(prefix))
        .map(|word| word.end)
        .min()
        .unwrap()
}

fn words_from(context: &Context<'_>, input: &InputState, dag: &Dag, start: usize) -> Vec<Word> {
    let mut groups: BTreeMap<usize, Vec<Word>> = BTreeMap::new();
    let mut prefixes = vec![Prefix {
        end: start,
        spelling: String::new(),
        node: Some(ROOT),
        penalty: 0,
    }];
    for syllables in 1..=MAX_WORD_SYLLABLES {
        let mut next_prefixes: BTreeMap<usize, Vec<Prefix>> = BTreeMap::new();
        for prefix in &prefixes {
            let pinned = input
                .pins
                .iter()
                .find(|pin| pin.range.start == prefix.end)
                .map(|pin| {
                    let digit_end = pin.range.end;
                    let end = digit_end + usize::from(input.digits.get(digit_end) == Some(&0));
                    Edge {
                        digit_end,
                        end,
                        syllable: pin.syllable,
                        penalty: pin.penalty,
                    }
                });
            let edges = if let Some(ref edge) = pinned {
                std::slice::from_ref(edge)
            } else {
                dag.edges(prefix.end)
            };
            for edge in edges {
                if !input.permits(prefix.end, edge.digit_end, edge.syllable) {
                    continue;
                }
                let mut spelling = prefix.spelling.clone();
                if !spelling.is_empty() {
                    spelling.push('\'');
                }
                spelling.push_str(edge.syllable);
                let node = prefix
                    .node
                    .and_then(|node| context.dictionary.advance(node, edge.syllable));
                let penalty = prefix.penalty + edge.penalty;
                let words = lexical_weights(
                    &context.dictionary,
                    context.learning,
                    node,
                    &spelling,
                    context.day,
                );
                if !words.is_empty() {
                    let group = groups.entry(edge.end).or_default();
                    group.extend(words.into_iter().map(|(text, weight)| Word {
                        end: edge.end,
                        text: text.to_owned(),
                        pinyin: spelling.clone(),
                        score: weight - 22 + 9 * syllables as i32 - penalty,
                        syllables,
                    }));
                }
                if syllables < MAX_WORD_SYLLABLES && edge.end < input.digits.len() {
                    let node = node.and_then(|node| context.dictionary.advance(node, "'"));
                    if node.is_some() || context.learning.has_longer_word(&spelling) {
                        next_prefixes.entry(edge.end).or_default().push(Prefix {
                            end: edge.end,
                            spelling,
                            node,
                            penalty,
                        });
                    }
                }
            }
        }
        if next_prefixes.is_empty() {
            break;
        }
        prefixes = next_prefixes
            .into_values()
            .flat_map(|mut group| {
                group.sort_unstable_by(|a, b| {
                    a.penalty
                        .cmp(&b.penalty)
                        .then_with(|| a.spelling.cmp(&b.spelling))
                });
                let mut seen = HashSet::new();
                group.retain(|prefix| seen.insert(prefix.spelling.clone()));
                group.truncate(PREFIX_BEAM);
                group
            })
            .collect();
    }
    groups
        .into_values()
        .flat_map(|mut group| {
            group.sort_unstable_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then_with(|| a.text.cmp(&b.text))
                    .then_with(|| a.pinyin.cmp(&b.pinyin))
            });
            if start != 0 {
                // Intermediate lattice rows only feed the beam. The leading row is
                // also the paginated list and retains homophones for explicit selection.
                group.truncate(BEAM * 3);
            }
            group
        })
        .collect()
}

fn extend_paths(context: &Context<'_>, beams: &[Vec<Path>], edges: &[(usize, &Word)]) -> Vec<Path> {
    let mut extensions = Vec::new();
    let mut bigrams = HashMap::new();
    for &(start, word) in edges {
        for path in &beams[start] {
            let next = (&*path.last, &*word.text);
            let score = *bigrams
                .entry(next)
                .or_insert_with(|| transition(context, next.0, next.1));
            let boundary = if path.words == 0 {
                0
            } else {
                WORD_BOUNDARY_COST
            };
            extensions.push((path.score + word.score + score - boundary, path, word));
        }
    }
    extensions.sort_by_key(|(score, _, _)| Reverse(*score));
    let mut seen = HashSet::new();
    extensions
        .into_iter()
        .filter_map(|(score, path, word)| {
            let text = format!("{}{}", path.text, word.text);
            if !seen.insert((text.clone(), &word.text)) {
                return None;
            }
            let pinyin = if path.pinyin.is_empty() {
                word.pinyin.clone()
            } else {
                format!("{}'{}", path.pinyin, word.pinyin)
            };
            Some(Path {
                text,
                pinyin,
                last: word.text.clone(),
                score,
                words: path.words + 1,
            })
        })
        .take(BEAM)
        .collect()
}

fn transition(context: &Context<'_>, previous: &str, next: &str) -> i32 {
    if previous.is_empty() {
        return 0;
    }
    context.language.transition(previous, next)
        + context.learning.transition(previous, next, context.day)
}
