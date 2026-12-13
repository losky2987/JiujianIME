pub const MAGIC: &[u8; 8] = b"JJIDAT01";
pub const MAX_WORD_SYLLABLES: usize = 7;

pub fn label(byte: u8) -> Option<u8> {
    match byte {
        b'a'..=b'z' => Some(byte - b'a' + 1),
        b'\'' => Some(27),
        _ => None,
    }
}
