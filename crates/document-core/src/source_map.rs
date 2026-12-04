/// Maps UTF-8 byte positions to browser UTF-16 positions in the original source.
pub struct SourceMap<'a> {
    source: &'a str,
}

impl<'a> SourceMap<'a> {
    #[must_use]
    pub const fn new(source: &'a str) -> Self {
        Self { source }
    }

    /// Returns None when `byte_offset` is outside the source or inside a UTF-8 character.
    #[must_use]
    pub fn utf16_offset(&self, byte_offset: usize) -> Option<usize> {
        Some(self.source.get(..byte_offset)?.encode_utf16().count())
    }

    /// Returns None for an offset in the middle of a surrogate pair or outside the source.
    #[must_use]
    pub fn byte_offset(&self, utf16_offset: usize) -> Option<usize> {
        let mut units = 0;
        for (byte_offset, character) in self.source.char_indices() {
            if units == utf16_offset {
                return Some(byte_offset);
            }
            units += character.len_utf16();
            if units > utf16_offset {
                return None;
            }
        }
        (units == utf16_offset).then_some(self.source.len())
    }

    /// Counts CRLF, CR and LF as one line break, using one-based line numbers.
    #[must_use]
    pub fn line_number(&self, byte_offset: usize) -> Option<usize> {
        let prefix = self.source.get(..byte_offset)?;
        let mut line = 1;
        let mut previous_cr = false;
        for character in prefix.chars() {
            match character {
                '\r' => {
                    line += 1;
                    previous_cr = true;
                }
                '\n' => {
                    if !previous_cr {
                        line += 1;
                    }
                    previous_cr = false;
                }
                _ => previous_cr = false,
            }
        }
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::SourceMap;

    #[test]
    fn maps_chinese_emoji_and_mixed_line_endings() {
        let text = "中😀\r\n甲\r乙\nZ";
        let map = SourceMap::new(text);
        let emoji_start = "中".len();
        let after_emoji = "中😀".len();
        assert_eq!(map.utf16_offset(emoji_start), Some(1));
        assert_eq!(map.utf16_offset(after_emoji), Some(3));
        assert_eq!(map.utf16_offset(emoji_start + 1), None);
        assert_eq!(map.byte_offset(2), None);
        assert_eq!(map.byte_offset(3), Some(after_emoji));
        assert_eq!(map.line_number("中😀\r\n甲\r".len()), Some(3));
        assert_eq!(map.line_number(text.len()), Some(4));
        assert_eq!(
            map.byte_offset(text.encode_utf16().count()),
            Some(text.len())
        );
    }
}
