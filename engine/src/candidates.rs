use std::cmp::{Ordering, Reverse};
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Kind {
    Sentence = 1,
    Phrase = 2,
    Character = 3,
    Prediction = 4,
}

#[derive(Clone)]
pub struct Candidate {
    pub word: String,
    pub pinyin: String,
    pub score: i32,
    pub end: usize,
    pub kind: Kind,
}

impl Candidate {
    fn order(&self, other: &Self, length: usize) -> Ordering {
        let rank = |candidate: &Self| {
            (
                candidate.end == length,
                candidate.score,
                candidate.end,
                Reverse(candidate.kind),
            )
        };
        rank(other)
            .cmp(&rank(self))
            .then_with(|| self.word.cmp(&other.word))
            .then_with(|| self.pinyin.cmp(&other.pinyin))
    }
}

#[derive(Default)]
pub struct Candidates {
    sources: [VecDeque<Candidate>; 2],
    visible: Vec<Candidate>,
    seen: HashSet<String>,
    pub page: usize,
    pub selected: usize,
    page_size: usize,
    length: usize,
}

impl Candidates {
    pub fn new(
        mut sentences: Vec<Candidate>,
        mut words: Vec<Candidate>,
        length: usize,
        page_size: usize,
    ) -> Self {
        for source in [&mut sentences, &mut words] {
            source.sort_unstable_by(|a, b| a.order(b, length));
        }
        let mut result = Self {
            sources: [sentences.into(), words.into()],
            length,
            page_size,
            ..Self::default()
        };
        result.fill(page_size);
        result
    }

    fn fill(&mut self, count: usize) {
        while self.visible.len() < count {
            let source = self
                .sources
                .iter()
                .enumerate()
                .filter_map(|(index, source)| source.front().map(|candidate| (index, candidate)))
                .min_by(|(_, a), (_, b)| a.order(b, self.length))
                .map(|(index, _)| index);
            let Some(source) = source else { break };
            let candidate = self.sources[source].pop_front().unwrap();
            if self.seen.insert(candidate.word.clone()) {
                self.visible.push(candidate);
            }
        }
    }

    pub fn page_slice(&self) -> &[Candidate] {
        let start = self.page * self.page_size;
        &self.visible[start..self.visible.len().min(start + self.page_size)]
    }

    pub fn turn(&mut self, forward: bool) {
        let next = if forward {
            self.page + 1
        } else {
            self.page.saturating_sub(1)
        };
        self.fill((next + 1) * self.page_size);
        if next * self.page_size < self.visible.len() && next != self.page {
            self.page = next;
            self.selected = 0;
        }
    }

    pub fn move_selection(&mut self, forward: bool) {
        if forward {
            if self.selected + 1 < self.page_slice().len() {
                self.selected += 1;
            } else {
                self.turn(true);
            }
        } else if self.selected > 0 {
            self.selected -= 1;
        } else if self.page > 0 {
            self.turn(false);
            self.selected = self.page_slice().len() - 1;
        }
    }
}
