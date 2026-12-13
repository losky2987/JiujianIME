use crate::syllables::Syllable;
use std::ops::Range;

pub const KEY_COUNT: usize = 16;
const MAX_INPUT: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Digit(u8),
    PreviousPage,
    NextPage,
    Commit,
    Previous,
    Next,
    Release,
    Backspace,
}

const ACTIONS: [Action; KEY_COUNT] = [
    Action::Digit(0),
    Action::Digit(1),
    Action::Digit(2),
    Action::Digit(3),
    Action::Digit(4),
    Action::Digit(5),
    Action::Digit(6),
    Action::Digit(7),
    Action::Digit(8),
    Action::PreviousPage,
    Action::NextPage,
    Action::Commit,
    Action::Previous,
    Action::Next,
    Action::Release,
    Action::Backspace,
];

#[derive(Clone, PartialEq, Eq)]
pub struct KeyMapping([u8; KEY_COUNT]);

impl Default for KeyMapping {
    fn default() -> Self {
        Self([14, 6, 7, 8, 3, 4, 5, 0, 1, 2, 9, 10, 11, 12, 13, 15])
    }
}

impl KeyMapping {
    pub fn parse(text: &str) -> Option<Self> {
        let mut keys = [0; KEY_COUNT];
        let mut values = text.split(',');
        let mut seen = 0_u32;
        for key in &mut keys {
            *key = values.next()?.parse().ok()?;
            if usize::from(*key) >= KEY_COUNT || seen & (1 << *key) != 0 {
                return None;
            }
            seen |= 1 << *key;
        }
        values.next().is_none().then_some(Self(keys))
    }

    pub fn action(&self, key: usize) -> Option<Action> {
        self.0.get(key).map(|&action| ACTIONS[usize::from(action)])
    }

    pub fn neighbors(&self) -> [Vec<u8>; 9] {
        // Row and column on a full-size PC keypad. Only physically adjacent groups qualify.
        const POSITIONS: [(i8, i8); KEY_COUNT] = [
            (0, 4),
            (0, 3),
            (1, 3),
            (2, 3),
            (0, 2),
            (1, 2),
            (2, 2),
            (0, 1),
            (1, 1),
            (2, 1),
            (3, 0),
            (3, 1),
            (3, 3),
            (1, 0),
            (2, 0),
            (4, 0),
        ];
        let mut result = std::array::from_fn(|_| Vec::new());
        for (physical, (x, y)) in POSITIONS.into_iter().enumerate() {
            let Some(Action::Digit(digit @ 1..=8)) = self.action(physical) else {
                continue;
            };
            for (other, (ox, oy)) in POSITIONS.into_iter().enumerate() {
                if (x - ox).abs() + (y - oy).abs() == 1
                    && let Some(Action::Digit(neighbor @ 1..=8)) = self.action(other)
                {
                    result[usize::from(digit)].push(neighbor);
                }
            }
        }
        result
    }
}

#[derive(Clone)]
pub struct Pin {
    pub range: Range<usize>,
    pub syllable: Syllable,
    pub penalty: i32,
}

#[derive(Default)]
pub struct InputState {
    pub digits: Vec<u8>,
    pub cursor: usize,
    pub pins: Vec<Pin>,
    pub confirmed: Vec<(String, String)>,
}

impl InputState {
    pub fn insert(&mut self, digit: u8) {
        if self.digits.len() == MAX_INPUT
            || digit == 0
                && (self.cursor == 0
                    || self.digits[self.cursor - 1] == 0
                    || self.digits.get(self.cursor) == Some(&0))
        {
            return;
        }
        self.adjust(self.cursor..self.cursor, 1);
        self.digits.insert(self.cursor, digit);
        self.cursor += 1;
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.cursor -= 1;
        self.remove(self.cursor..self.cursor + 1);
        // Removing the final digit between separators can leave a redundant boundary.
        if self.digits.get(self.cursor) == Some(&0)
            && (self.cursor == 0 || self.digits[self.cursor - 1] == 0)
        {
            self.remove(self.cursor..self.cursor + 1);
        }
    }

    pub fn consume(&mut self, end: usize) {
        self.remove(0..end);
        self.cursor = self.cursor.saturating_sub(end);
    }

    fn remove(&mut self, range: Range<usize>) {
        self.adjust(range.clone(), 0);
        self.digits.drain(range);
    }

    fn adjust(&mut self, range: Range<usize>, added: usize) {
        self.pins.retain_mut(|pin| {
            if pin.range.end <= range.start {
                true
            } else if pin.range.start >= range.end {
                let removed = range.end - range.start;
                pin.range.start = pin.range.start - removed + added;
                pin.range.end = pin.range.end - removed + added;
                true
            } else {
                false
            }
        });
    }

    pub fn pin(&mut self, range: Range<usize>, syllable: Syllable, penalty: i32) {
        self.pins
            .retain(|pin| pin.range.end <= range.start || pin.range.start >= range.end);
        self.pins.push(Pin {
            range,
            syllable,
            penalty,
        });
    }

    pub fn unpin(&mut self, start: usize) {
        self.pins.retain(|pin| pin.range.start != start);
    }

    pub fn permits(&self, start: usize, end: usize, syllable: Syllable) -> bool {
        self.pins.iter().all(|pin| {
            end <= pin.range.start
                || start >= pin.range.end
                || (pin.range == (start..end) && pin.syllable == syllable)
        })
    }
}
