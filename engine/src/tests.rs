use crate::candidates::{Candidate, Candidates};
use crate::dictionary::Dictionary;
use crate::input::{InputState, KeyMapping};
use crate::learning::{LanguageModel, Learning};
use crate::syllables::{Dag, Options};
use crate::{Context, Decoder};

const DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/engine.dict"));
const EXACT: Options = Options {
    abbreviation: false,
    completion: false,
    fuzzy: false,
    correction: false,
};

fn context<'a>(learning: &'a Learning, language: &'a LanguageModel) -> Context<'a> {
    Context {
        dictionary: Dictionary::open(DATA).unwrap(),
        learning,
        language,
        previous: "",
        day: 100,
    }
}

fn page(
    decoder: &mut Decoder,
    context: &Context<'_>,
    input: &InputState,
    dag: &Dag,
    changed: usize,
) -> Vec<(String, String, usize)> {
    let (sentences, words) = decoder.decode(context, input, dag, changed);
    Candidates::new(sentences, words, input.digits.len(), 16)
        .page_slice()
        .iter()
        .map(|candidate| {
            (
                candidate.word.clone(),
                candidate.pinyin.clone(),
                candidate.end,
            )
        })
        .collect()
}

#[test]
fn incremental_decoding_matches_a_fresh_decode_after_edits_and_pins() {
    let learning = Learning::default();
    let language = LanguageModel::new();
    let context = context(&learning, &language);
    let neighbors = KeyMapping::default().neighbors();
    let mut dag = Dag::default();
    let mut decoder = Decoder::default();
    let mut input = InputState::default();
    let check = |decoder: &mut Decoder, dag: &mut Dag, input: &InputState, dirty: usize| {
        let changed = dag.update(input, EXACT, &neighbors).min(dirty);
        let actual = page(decoder, &context, input, dag, changed);
        let mut fresh_dag = Dag::default();
        fresh_dag.update(input, EXACT, &neighbors);
        assert_eq!(
            actual,
            page(&mut Decoder::default(), &context, input, &fresh_dag, 0)
        );
        actual
    };
    for digit in [5, 3, 0, 3, 1, 5, 0, 6, 3, 3, 0, 4, 3, 2] {
        input.insert(digit);
        check(&mut decoder, &mut dag, &input, input.digits.len());
    }
    assert_eq!(
        check(&mut decoder, &mut dag, &input, usize::MAX)[0].0,
        "你好世界"
    );
    input.pin(0..2, "ni", 0);
    assert!(
        check(&mut decoder, &mut dag, &input, 0)
            .iter()
            .all(|(_, pinyin, _)| pinyin.split('\'').next() == Some("ni"))
    );
    input.cursor = 3;
    input.backspace();
    check(&mut decoder, &mut dag, &input, usize::MAX);
    input.insert(0);
    check(&mut decoder, &mut dag, &input, usize::MAX);
    input.consume(7);
    assert_eq!(check(&mut decoder, &mut dag, &input, 0)[0].0, "世界");
}

#[test]
fn relaxed_spellings_have_penalties_and_reach_the_lattice() {
    let neighbors = KeyMapping::default().neighbors();
    let mut dag = Dag::default();
    let mut input = InputState::default();
    let options = Options::default();
    // zong -> zhong (fuzzy initial), bound to a single syllable by the separator.
    for digit in [8, 5, 5, 3, 0] {
        input.insert(digit);
    }
    dag.update(&input, options, &neighbors);
    assert!(
        dag.edges(0)
            .iter()
            .any(|edge| edge.syllable == "zong" && edge.end == 5 && edge.penalty == 0)
    );
    assert!(
        dag.edges(0)
            .iter()
            .any(|edge| edge.syllable == "zhong" && edge.end == 5 && edge.penalty > 0)
    );
    input = InputState::default();
    for digit in [5, 3] {
        input.insert(digit);
    }
    dag.update(&input, options, &neighbors);
    assert!(
        dag.edges(0)
            .iter()
            .any(|edge| edge.syllable == "ning" && edge.end == 2 && edge.penalty > 0)
    );
    assert!(
        dag.edges(0)
            .iter()
            .any(|edge| edge.syllable == "li" && edge.end == 2 && edge.penalty > 0)
    );
    let learning = Learning::default();
    let language = LanguageModel::new();
    let context = context(&learning, &language);
    let (sentences, words) = Decoder::default().decode(&context, &input, &dag, 0);
    let mut candidates = Candidates::new(sentences, words, input.digits.len(), 5);
    let first = candidates
        .page_slice()
        .iter()
        .map(|candidate| candidate.word.clone())
        .collect::<Vec<_>>();
    for _ in 0..5 {
        candidates.turn(true);
        assert!(
            candidates
                .page_slice()
                .iter()
                .all(|candidate| !first.contains(&candidate.word))
        );
    }
}

#[test]
fn imported_words_join_the_lattice_and_age_out() {
    let mut learning = Learning::parse(
        "JiujianIME user lexicon v1\nw\tni'hao\t你豪\t16\t100\nb\t你好\t你豪\t4\t100\n",
        100,
    )
    .unwrap();
    let language = LanguageModel::new();
    let mut input = InputState::default();
    for digit in [5, 3, 3, 1, 5] {
        input.insert(digit);
    }
    let mut dag = Dag::default();
    dag.update(&input, EXACT, &KeyMapping::default().neighbors());
    let rows = page(
        &mut Decoder::default(),
        &context(&learning, &language),
        &input,
        &dag,
        0,
    );
    assert!(
        rows.iter()
            .any(|(word, pinyin, end)| word == "你豪" && pinyin == "ni'hao" && *end == 5)
    );
    assert!(
        language
            .predictions(&learning, "你好", 100)
            .iter()
            .any(|(word, _)| word == "你豪")
    );
    let serialized = learning.serialize();
    let exported = Learning::parse(&serialized, 100).unwrap();
    learning.merge(&exported, 100);
    assert_eq!(serialized, learning.serialize());
    learning.prune(300);
    assert!(learning.words("ni'hao", 300).next().is_none());
}

#[test]
fn candidate_deduplication_across_pages_keeps_the_highest_rank() {
    use crate::candidates::Kind;
    let candidate = |text: &str, score| Candidate {
        word: text.into(),
        pinyin: "ni".into(),
        end: 2,
        score,
        kind: Kind::Character,
    };
    let mut pages = Candidates::new(
        vec![candidate("你", 6)],
        vec![candidate("你", 2), candidate("泥", 1)],
        2,
        1,
    );
    assert_eq!(pages.page_slice()[0].score, 6);
    pages.turn(true);
    assert_eq!(pages.page_slice()[0].word, "泥");
    pages.turn(true);
    assert_eq!(pages.page, 1);
}

#[test]
fn selected_completion_preserves_its_span_after_more_input() {
    let mut input = InputState::default();
    input.insert(5);
    let options = Options {
        completion: true,
        ..EXACT
    };
    let neighbors = KeyMapping::default().neighbors();
    let mut dag = Dag::default();
    dag.update(&input, options, &neighbors);
    let edge = *dag
        .edges(0)
        .iter()
        .find(|edge| edge.syllable == "ni" && edge.digit_end == 1)
        .unwrap();
    input.pin(0..1, edge.syllable, edge.penalty);
    for digit in [3, 1, 5] {
        input.insert(digit);
    }
    dag.update(&input, options, &neighbors);
    assert!(
        !dag.edges(0)
            .iter()
            .any(|edge| edge.syllable == "ni" && edge.digit_end == 1)
    );
    let learning = Learning::default();
    let language = LanguageModel::new();
    let decoded = page(
        &mut Decoder::default(),
        &context(&learning, &language),
        &input,
        &dag,
        0,
    );
    assert_eq!(decoded[0], ("你好".to_owned(), "ni'hao".to_owned(), 4));
}
