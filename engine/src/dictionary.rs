use crate::dictionary_format::{MAGIC, label};

const HEADER: usize = 16;
const NODE_BYTES: usize = 16;
const ENTRY_BYTES: usize = 12;
pub const ROOT: usize = 1;

pub struct Dictionary<'a> {
    bytes: &'a [u8],
    entries: usize,
    strings: usize,
}

impl<'a> Dictionary<'a> {
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        if !bytes.starts_with(MAGIC) || bytes.len() < HEADER {
            return None;
        }
        let nodes = read(bytes, 8);
        let count = read(bytes, 12);
        let entries = HEADER + nodes * NODE_BYTES;
        let strings = entries + count * ENTRY_BYTES;
        if nodes < 2 || count == 0 || strings > bytes.len() {
            return None;
        }
        let dictionary = Self {
            bytes,
            entries,
            strings,
        };
        for offset in (HEADER..entries).step_by(NODE_BYTES) {
            let first = read(bytes, offset + 8);
            let last = read(bytes, offset + 12);
            if read(bytes, offset) >= nodes
                || read(bytes, offset + 4) >= nodes
                || first > last
                || last > count
            {
                return None;
            }
        }
        for index in 0..count {
            let (word, weight) = dictionary.entry(index)?;
            if word.is_empty() || !(0..=255).contains(&weight) || word.chars().any(char::is_control)
            {
                return None;
            }
        }
        Some(dictionary)
    }

    pub fn view(bytes: &'a [u8]) -> Self {
        // The owner validates the complete mapping once before publishing it.
        let entries = HEADER + read(bytes, 8) * NODE_BYTES;
        let strings = entries + read(bytes, 12) * ENTRY_BYTES;
        Self {
            bytes,
            entries,
            strings,
        }
    }

    pub fn advance(&self, mut node: usize, pinyin: &str) -> Option<usize> {
        for byte in pinyin.bytes() {
            let origin = HEADER + node * NODE_BYTES;
            let base = read(self.bytes, origin);
            if base == 0 {
                return None;
            }
            let next = base + usize::from(label(byte)?);
            let target = HEADER + next * NODE_BYTES;
            if target >= self.entries || read(self.bytes, target + 4) != node {
                return None;
            }
            node = next;
        }
        Some(node)
    }

    pub fn words(&self, node: usize) -> impl Iterator<Item = (&'a str, i32)> {
        let start = HEADER + node * NODE_BYTES;
        let first = read(self.bytes, start + 8);
        let last = read(self.bytes, start + 12);
        (first..last).filter_map(|index| self.entry(index))
    }

    fn entry(&self, index: usize) -> Option<(&'a str, i32)> {
        let entry = self.entries + index * ENTRY_BYTES;
        let offset = self.strings + read(self.bytes, entry);
        let length = read(self.bytes, entry + 4);
        let word = str::from_utf8(self.bytes.get(offset..offset + length)?).ok()?;
        Some((word, read(self.bytes, entry + 8) as i32))
    }
}

fn read(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}
