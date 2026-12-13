use crate::input::InputState;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const SYLLABLE_TEXT: &str = include_str!("../data/syllables.txt");
const MAX_SYLLABLE_DIGITS: usize = 6;

pub type Syllable = &'static str;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub abbreviation: bool,
    pub completion: bool,
    pub fuzzy: bool,
    pub correction: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            abbreviation: true,
            completion: true,
            fuzzy: true,
            correction: true,
        }
    }
}

#[derive(Default)]
struct Node {
    children: [Option<usize>; 8],
    exact: Vec<Syllable>,
    fuzzy: Vec<Syllable>,
    initial: Vec<(Syllable, i32)>,
    completions: Vec<Syllable>,
}

pub struct Syllables {
    nodes: Vec<Node>,
    spellings: Vec<Syllable>,
}

impl Syllables {
    pub fn global() -> &'static Self {
        static TRIE: OnceLock<Syllables> = OnceLock::new();
        TRIE.get_or_init(Self::new)
    }

    fn new() -> Self {
        let mut trie = Self {
            nodes: vec![Node::default()],
            spellings: Vec::new(),
        };
        for line in SYLLABLE_TEXT
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            let (syllable, _) = line.split_once(' ').expect("checked by build.rs");
            trie.spellings.push(syllable);
            let digits = encode(syllable);
            assert!(digits.len() <= MAX_SYLLABLE_DIGITS);
            let exact = trie.insert(&digits);
            trie.nodes[exact].exact.push(syllable);
            for end in 1..digits.len() {
                let prefix = trie.insert(&digits[..end]);
                trie.nodes[prefix].completions.push(syllable);
            }
            let initial = if ["zh", "ch", "sh"]
                .iter()
                .any(|prefix| syllable.starts_with(prefix))
            {
                2
            } else {
                1
            };
            for length in 1..=initial.min(digits.len() - 1) {
                let node = trie.insert(&digits[..length]);
                let penalty = if length == initial { 13 } else { 19 };
                trie.nodes[node].initial.push((syllable, penalty));
            }
            for variant in fuzzy_variants(syllable) {
                let node = trie.insert(&encode(&variant));
                trie.nodes[node].fuzzy.push(syllable);
            }
        }
        trie.spellings.sort_unstable();
        trie
    }

    pub fn contains(&self, syllable: &str) -> bool {
        self.spellings.binary_search(&syllable).is_ok()
    }

    fn insert(&mut self, digits: &[u8]) -> usize {
        let mut node = 0;
        for &digit in digits {
            let branch = usize::from(digit - 1);
            node = if let Some(next) = self.nodes[node].children[branch] {
                next
            } else {
                let next = self.nodes.len();
                self.nodes.push(Node::default());
                self.nodes[node].children[branch] = Some(next);
                next
            };
        }
        node
    }

    fn edges(
        &self,
        digits: &[u8],
        start: usize,
        options: Options,
        neighbors: &[Vec<u8>; 9],
    ) -> Vec<Edge> {
        if digits[start] == 0 {
            return Vec::new();
        }
        let mut visits = vec![(0, start, 0)];
        let mut matches: BTreeMap<(usize, Syllable), i32> = BTreeMap::new();
        while let Some((index, end, correction)) = visits.pop() {
            let node = &self.nodes[index];
            let mut add = |syllable, penalty: i32| {
                let known = matches.entry((end, syllable)).or_insert(i32::MAX);
                *known = (*known).min(penalty + correction);
            };
            if end > start {
                for &syllable in &node.exact {
                    add(syllable, 0);
                }
                if correction == 0 {
                    if options.fuzzy {
                        for &syllable in &node.fuzzy {
                            add(syllable, 44);
                        }
                    }
                    if options.abbreviation {
                        for &(syllable, penalty) in &node.initial {
                            add(syllable, penalty);
                        }
                    }
                    if options.completion && end == digits.len() {
                        for &syllable in &node.completions {
                            add(syllable, 20);
                        }
                    }
                }
            }
            let next_digit = digits.get(end).copied().filter(|&digit| digit != 0);
            if let Some(digit) = next_digit {
                if let Some(child) = node.children[usize::from(digit - 1)] {
                    visits.push((child, end + 1, correction));
                }
                if options.correction && correction == 0 {
                    for &other in &neighbors[usize::from(digit)] {
                        if let Some(child) = node.children[usize::from(other - 1)] {
                            visits.push((child, end + 1, 54));
                        }
                    }
                }
            }
            if options.correction && correction == 0 {
                for &child in node.children.iter().flatten() {
                    visits.push((child, end, 58));
                }
            }
        }
        let mut edges: Vec<_> = matches
            .into_iter()
            .map(|((digit_end, syllable), penalty)| Edge {
                digit_end,
                end: digit_end + usize::from(digits.get(digit_end) == Some(&0)),
                syllable,
                penalty,
            })
            .collect();
        edges.sort_unstable_by_key(|edge| {
            (
                edge.penalty,
                std::cmp::Reverse(edge.digit_end),
                edge.syllable,
            )
        });
        edges
    }
}

fn encode(pinyin: &str) -> Vec<u8> {
    pinyin
        .bytes()
        .map(|byte| match byte {
            b'a'..=b'c' => 1,
            b'd'..=b'f' => 2,
            b'g'..=b'i' => 3,
            b'j'..=b'l' => 4,
            b'm'..=b'o' => 5,
            b'p'..=b's' => 6,
            b't'..=b'v' => 7,
            b'w'..=b'z' => 8,
            _ => unreachable!("syllables only contain lowercase ASCII"),
        })
        .collect()
}

fn fuzzy_variants(syllable: &str) -> Vec<String> {
    let mut variants = Vec::new();
    for (a, b) in [("zh", "z"), ("ch", "c"), ("sh", "s"), ("n", "l")] {
        if let Some(rest) = syllable.strip_prefix(a) {
            variants.push(format!("{b}{rest}"));
        } else if let Some(rest) = syllable.strip_prefix(b) {
            variants.push(format!("{a}{rest}"));
        }
    }
    for (a, b) in [("ing", "in"), ("eng", "en"), ("ang", "an")] {
        if let Some(rest) = syllable.strip_suffix(a) {
            variants.push(format!("{rest}{b}"));
        } else if let Some(rest) = syllable.strip_suffix(b) {
            variants.push(format!("{rest}{a}"));
        }
    }
    variants
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub digit_end: usize,
    pub end: usize,
    pub syllable: Syllable,
    pub penalty: i32,
}

#[derive(Default)]
pub struct Dag {
    digits: Vec<u8>,
    rows: Vec<Vec<Edge>>,
}

impl Dag {
    pub fn update(
        &mut self,
        input: &InputState,
        options: Options,
        neighbors: &[Vec<u8>; 9],
    ) -> usize {
        if self.digits == input.digits {
            return input.digits.len();
        }
        let prefix = self
            .digits
            .iter()
            .zip(&input.digits)
            .take_while(|(a, b)| a == b)
            .count();
        let changed = prefix.saturating_sub(MAX_SYLLABLE_DIGITS);
        self.rows.truncate(changed);
        self.rows.extend(
            (changed..input.digits.len())
                .map(|start| Syllables::global().edges(&input.digits, start, options, neighbors)),
        );
        self.digits.clone_from(&input.digits);
        changed
    }

    pub fn edges(&self, start: usize) -> &[Edge] {
        self.rows.get(start).map_or(&[], Vec::as_slice)
    }
}
