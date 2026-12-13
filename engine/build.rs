#[path = "../build-support/windows_resource.rs"]
mod dll;
#[path = "src/dictionary_format.rs"]
mod format;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::{env, fs, path::PathBuf};

const SYLLABLES: &str = include_str!("data/syllables.txt");
const WORDS: &str = include_str!("data/words.tsv");

#[derive(Default)]
struct Node {
    children: BTreeMap<u8, usize>,
    words: BTreeMap<String, u8>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for path in [
        "../build-support/windows_resource.rs",
        "data/syllables.txt",
        "data/words.tsv",
        "src/dictionary_format.rs",
    ] {
        println!("cargo::rerun-if-changed={path}");
    }
    dll::compile("engine", "JiujianIME.Engine")?;
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing Cargo OUT_DIR")?);
    fs::write(output.join("engine.dict"), build_dictionary()?)?;
    Ok(())
}

fn build_dictionary() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut trie = vec![Node::default()];
    let mut syllables = BTreeSet::new();
    const COMMON: &str = "的一是不了人在有我他这个们中来上大为和国地到以说时要就出会可也你对生能而子那得于着下自之年过发后作里用道行所然家种事成方多经么去法学如都同现当没动面起看定天分还进好小部其些主样理心她本前开手日了可以想实日军";
    for line in SYLLABLES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let (pinyin, words) = line.split_once(' ').ok_or("missing syllable characters")?;
        if !syllables.insert(pinyin) || !pinyin.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return Err(format!("invalid or repeated syllable: {pinyin}").into());
        }
        for (index, word) in words.chars().enumerate() {
            let weight =
                66_u8.saturating_sub((index * 2) as u8) + 10 * u8::from(COMMON.contains(word));
            insert(&mut trie, pinyin, word.to_string(), weight);
        }
    }
    for line in WORDS
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let (pronunciation, fields) = line.split_once('|').ok_or("missing entry weight")?;
        if pronunciation.contains('>') {
            continue;
        }
        let (word, weight) = fields.split_once('|').ok_or("missing word weight")?;
        let parts: Vec<_> = pronunciation.split(' ').collect();
        if parts.is_empty()
            || parts.len() > format::MAX_WORD_SYLLABLES
            || parts.len() != word.chars().count()
            || !parts.iter().all(|part| syllables.contains(part))
        {
            return Err(format!("invalid dictionary pronunciation: {line}").into());
        }
        insert(&mut trie, &parts.join("'"), word.into(), weight.parse()?);
    }

    let mut nodes = vec![[0_u32; 4]; 2];
    let mut entries = Vec::<[u32; 3]>::new();
    let mut strings = Vec::new();
    let mut queue = VecDeque::from([(0, 1)]);
    while let Some((source, position)) = queue.pop_front() {
        let node = &trie[source];
        let mut words: Vec<_> = node.words.iter().collect();
        words.sort_unstable_by(|(a, x), (b, y)| y.cmp(x).then_with(|| a.cmp(b)));
        nodes[position][2] = entries.len() as u32;
        for (word, weight) in words {
            entries.push([strings.len() as u32, word.len() as u32, u32::from(*weight)]);
            strings.extend_from_slice(word.as_bytes());
        }
        nodes[position][3] = entries.len() as u32;
        if node.children.is_empty() {
            continue;
        }
        let base = (1..)
            .find(|base| {
                node.children.keys().all(|label| {
                    nodes
                        .get(base + usize::from(*label))
                        .is_none_or(|slot| slot[1] == 0)
                })
            })
            .expect("a finite trie fits in an unbounded table");
        nodes[position][0] = base as u32;
        for (&label, &child) in &node.children {
            let slot = base + usize::from(label);
            if slot >= nodes.len() {
                nodes.resize(slot + 1, [0; 4]);
            }
            nodes[slot][1] = position as u32;
            queue.push_back((child, slot));
        }
    }

    let mut result = Vec::from(format::MAGIC);
    result.extend_from_slice(&(nodes.len() as u32).to_le_bytes());
    result.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for value in nodes
        .into_iter()
        .flatten()
        .chain(entries.into_iter().flatten())
    {
        result.extend_from_slice(&value.to_le_bytes());
    }
    result.extend(strings);
    Ok(result)
}

fn insert(trie: &mut Vec<Node>, pinyin: &str, word: String, weight: u8) {
    let mut node = 0;
    for byte in pinyin.bytes() {
        let label = format::label(byte).expect("validated pinyin");
        let next = if let Some(&next) = trie[node].children.get(&label) {
            next
        } else {
            let next = trie.len();
            trie.push(Node::default());
            trie[node].children.insert(label, next);
            next
        };
        node = next;
    }
    let previous = trie[node].words.entry(word).or_default();
    *previous = (*previous).max(weight);
}
