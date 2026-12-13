//! JiujianIME's Windows keypad composition engine.

#[cfg(not(all(
    windows,
    target_env = "msvc",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
compile_error!("JiujianIME Engine requires Windows MSVC (AMD64 or ARM64)");

mod candidates;
mod decoder;
mod dictionary;
mod dictionary_format;
mod exports;
mod input;
mod learning;
mod runtime;
mod syllables;
#[cfg(test)]
mod tests;

use candidates::{Candidate, Candidates, Kind};
use decoder::{Context, Decoder};
use input::{Action, InputState, KeyMapping};
use learning::{LanguageModel, Learning};
use runtime::Base;
use syllables::{Dag, Edge, Options};

const HANDLED: i32 = 1;
const COMMITTED: i32 = 2;
const RELEASED: i32 = 4;
const FALLBACK: i32 = 8;
const DOUBLE_PRESS_MS: u64 = 400;
// Microsoft Pinyin's Windows 11 InputMethodTip (language, text service, profile).
const MICROSOFT_PINYIN: &str =
    "0804:{81D4E9C9-1D3B-41BC-9E6C-4B40BF79E35E}{FA550B04-5AD7-411F-A5AC-CA038EC515D7}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Error {
    Invalid = -1,
    Base = -2,
    Dictionary = -3,
    Config = -4,
    Conflict = -5,
    Fallback = -6,
}

struct Settings {
    mapping: KeyMapping,
    options: Options,
    page_size: usize,
    fallback: String,
}

impl Settings {
    fn read(base: &Base) -> Result<Self, Error> {
        let mapping = base.get("engine.key_mapping")?.map_or_else(
            || Ok(KeyMapping::default()),
            |value| KeyMapping::parse(&value).ok_or(Error::Config),
        )?;
        let page_size = base.get("engine.page_size")?.map_or(Ok(5), |value| {
            value
                .parse()
                .ok()
                .filter(|size| (1..=16).contains(size))
                .ok_or(Error::Config)
        })?;
        let flag = |name| match base.get(name)?.as_deref() {
            None | Some("1") => Ok(true),
            Some("0") => Ok(false),
            _ => Err(Error::Config),
        };
        Ok(Self {
            mapping,
            options: Options {
                abbreviation: flag("engine.abbreviation")?,
                completion: flag("engine.completion")?,
                fuzzy: flag("engine.fuzzy")?,
                correction: flag("engine.correction")?,
            },
            page_size,
            fallback: match base.get("engine.fallback_ime")? {
                Some(tip) if !tip.trim().is_empty() => tip,
                _ => MICROSOFT_PINYIN.into(),
            },
        })
    }
}

struct Engine {
    base: Base,
    settings: Settings,
    neighbors: [Vec<u8>; 9],
    input: InputState,
    dag: Dag,
    decoder: Decoder,
    candidates: Candidates,
    language: LanguageModel,
    learning: Learning,
    day: u32,
    previous: String,
    committed: String,
    pending_release: Option<u64>,
    listening: bool,
}

impl Engine {
    fn new(base: Base) -> Result<Self, Error> {
        let settings = Settings::read(&base)?;
        let day = learning::today();
        let learning = read_learning(&base, day)?.1;
        Ok(Self {
            base,
            neighbors: settings.mapping.neighbors(),
            settings,
            input: InputState::default(),
            dag: Dag::default(),
            decoder: Decoder::default(),
            candidates: Candidates::default(),
            language: LanguageModel::new(),
            learning,
            day,
            previous: String::new(),
            committed: String::new(),
            pending_release: None,
            listening: true,
        })
    }

    fn key(&mut self, key: u32, timestamp: u64, repeated: bool) -> Result<i32, Error> {
        let action = key
            .checked_sub(0x100)
            .and_then(|key| self.settings.mapping.action(key as usize));
        let Some(action) = action else {
            self.pending_release = None;
            return Ok(if (0x41..=0x5a).contains(&key) {
                FALLBACK
            } else {
                0
            });
        };
        if !self.listening || !self.base.num_lock_enabled() {
            self.pending_release = None;
            return Ok(0);
        }
        if action != Action::Release {
            self.pending_release = None;
        }
        match action {
            Action::Release => {
                if repeated {
                    return Ok(HANDLED);
                }
                if self.pending_release.take().is_some_and(|first| {
                    timestamp
                        .checked_sub(first)
                        .is_some_and(|interval| interval <= DOUBLE_PRESS_MS)
                }) {
                    self.listening = false;
                    Ok(HANDLED | RELEASED)
                } else {
                    self.pending_release = Some(timestamp);
                    Ok(HANDLED)
                }
            }
            Action::Digit(digit) => {
                self.input.insert(digit);
                self.rebuild(self.input.digits.len());
                Ok(HANDLED)
            }
            Action::Backspace if !self.input.digits.is_empty() => {
                self.input.backspace();
                if self.input.digits.is_empty() {
                    self.input.confirmed.clear();
                }
                self.rebuild(self.input.digits.len());
                Ok(HANDLED)
            }
            Action::Commit if !self.candidates.page_slice().is_empty() => {
                self.commit(self.candidates.selected)
            }
            Action::PreviousPage | Action::NextPage if !self.candidates.page_slice().is_empty() => {
                self.candidates.turn(action == Action::NextPage);
                Ok(HANDLED)
            }
            Action::Previous | Action::Next if !self.candidates.page_slice().is_empty() => {
                self.candidates.move_selection(action == Action::Next);
                Ok(HANDLED)
            }
            _ => Ok(0),
        }
    }

    fn activate_fallback(&self) -> Result<i32, Error> {
        let preferred = self.settings.fallback.trim();
        if self.base.activate_input_profile(preferred)
            || !preferred.eq_ignore_ascii_case(MICROSOFT_PINYIN)
                && self.base.activate_input_profile(MICROSOFT_PINYIN)
        {
            Ok(0)
        } else {
            Err(Error::Fallback)
        }
    }

    fn commit(&mut self, index: usize) -> Result<i32, Error> {
        let candidate = self
            .candidates
            .page_slice()
            .get(index)
            .cloned()
            .ok_or(Error::Invalid)?;
        let complete = candidate.end == self.input.digits.len();
        let day = learning::today();
        self.learning = update_learning(&self.base, day, |learning| {
            learning.record(&self.previous, &candidate.word, &candidate.pinyin, day);
            if complete && !self.input.confirmed.is_empty() {
                let mut phrase: String = self
                    .input
                    .confirmed
                    .iter()
                    .map(|(word, _)| word.as_str())
                    .collect();
                phrase.push_str(&candidate.word);
                let mut spellings: Vec<_> = self
                    .input
                    .confirmed
                    .iter()
                    .map(|(_, pinyin)| pinyin.as_str())
                    .collect();
                spellings.push(&candidate.pinyin);
                learning.record_phrase(&phrase, &spellings.join("'"), day);
            }
        })?;
        self.input.consume(candidate.end);
        if complete {
            self.input.confirmed.clear();
        } else {
            self.input
                .confirmed
                .push((candidate.word.clone(), candidate.pinyin));
        }
        self.previous.clone_from(&candidate.word);
        self.committed = candidate.word;
        self.decoder = Decoder::default();
        self.rebuild(0);
        Ok(HANDLED | COMMITTED)
    }

    fn rebuild(&mut self, changed: usize) {
        let day = learning::today();
        if day != self.day {
            self.day = day;
            self.decoder = Decoder::default();
        }
        let changed = self
            .dag
            .update(&self.input, self.settings.options, &self.neighbors)
            .min(changed);
        let (sentences, words) = if self.input.digits.is_empty() {
            self.decoder = Decoder::default();
            let predictions = self
                .language
                .predictions(&self.learning, &self.previous, self.day);
            let words = predictions
                .into_iter()
                .map(|(word, score)| {
                    let pinyin = self
                        .learning
                        .pronunciations(&word, self.day)
                        .unwrap_or_default()
                        .into();
                    Candidate {
                        word,
                        pinyin,
                        score,
                        end: 0,
                        kind: Kind::Prediction,
                    }
                })
                .collect();
            (Vec::new(), words)
        } else {
            let context = Context {
                dictionary: self.base.dictionary(),
                language: &self.language,
                learning: &self.learning,
                previous: &self.previous,
                day: self.day,
            };
            self.decoder
                .decode(&context, &self.input, &self.dag, changed)
        };
        self.candidates = Candidates::new(
            sentences,
            words,
            self.input.digits.len(),
            self.settings.page_size,
        );
    }

    fn reload(&mut self) -> Result<(), Error> {
        let settings = Settings::read(&self.base)?;
        let (_, learning) = read_learning(&self.base, learning::today())?;
        if settings.mapping != self.settings.mapping || settings.options != self.settings.options {
            self.input.pins.clear();
            self.dag = Dag::default();
        }
        self.neighbors = settings.mapping.neighbors();
        self.settings = settings;
        self.learning = learning;
        self.decoder = Decoder::default();
        self.pending_release = None;
        self.rebuild(0);
        Ok(())
    }

    fn reset(&mut self) {
        self.input = InputState::default();
        self.previous.clear();
        self.committed.clear();
        self.pending_release = None;
        self.rebuild(0);
    }

    fn pin(&mut self, start: usize, index: usize) -> Result<(), Error> {
        let Edge {
            digit_end,
            syllable,
            penalty,
            ..
        } = *self.dag.edges(start).get(index).ok_or(Error::Invalid)?;
        self.input.pin(start..digit_end, syllable, penalty);
        self.rebuild(start);
        Ok(())
    }

    fn import(&mut self, text: &str) -> Result<(), Error> {
        let day = learning::today();
        let imported = Learning::parse(text, day).ok_or(Error::Invalid)?;
        self.learning =
            update_learning(&self.base, day, |learning| learning.merge(&imported, day))?;
        self.decoder = Decoder::default();
        self.rebuild(0);
        Ok(())
    }
}

fn read_learning(base: &Base, day: u32) -> Result<(Option<String>, Learning), Error> {
    let text = base.get(learning::KEY)?;
    let model = match &text {
        Some(text) => Learning::parse(text, day).ok_or(Error::Config)?,
        None => Learning::default(),
    };
    Ok((text, model))
}

fn update_learning(
    base: &Base,
    day: u32,
    update: impl Fn(&mut Learning),
) -> Result<Learning, Error> {
    for _ in 0..8 {
        let (previous, mut learning) = read_learning(base, day)?;
        update(&mut learning);
        learning.prune(day);
        if base.compare_exchange(learning::KEY, previous.as_deref(), &learning.serialize())? {
            return Ok(learning);
        }
    }
    Err(Error::Conflict)
}
