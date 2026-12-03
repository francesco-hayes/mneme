//! Turns the bytes of generated tokens into text as they arrive.
//!
//! A token's bytes can end in the middle of a UTF-8 character (an emoji or
//! an accented letter split over two tokens), so each piece is held back
//! until its character is complete. Bytes that can never be valid UTF-8 are
//! replaced with U+FFFD.

#[derive(Debug, Default)]
pub(crate) struct Utf8Stream {
    pending: Vec<u8>,
}

impl Utf8Stream {
    /// Adds a token's bytes and returns the text that is now complete,
    /// possibly empty.
    pub(crate) fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut text = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(valid) => {
                    text.push_str(valid);
                    self.pending.clear();
                    return text;
                }
                Err(error) => {
                    let valid_up_to = error.valid_up_to();
                    text.push_str(
                        std::str::from_utf8(&self.pending[..valid_up_to])
                            .expect("checked by from_utf8"),
                    );
                    match error.error_len() {
                        // The end is the start of a character still to come.
                        None => {
                            self.pending.drain(..valid_up_to);
                            return text;
                        }
                        Some(len) => {
                            text.push(char::REPLACEMENT_CHARACTER);
                            self.pending.drain(..valid_up_to + len);
                        }
                    }
                }
            }
        }
    }

    /// The text left at the end: an unfinished character becomes U+FFFD.
    pub(crate) fn finish(&mut self) -> String {
        let text = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_characters_pass_straight_through() {
        let mut stream = Utf8Stream::default();
        assert_eq!(stream.push(b"Hello, "), "Hello, ");
        assert_eq!(stream.push("café".as_bytes()), "café");
        assert_eq!(stream.finish(), "");
    }

    #[test]
    fn a_character_split_over_tokens_waits_for_its_last_byte() {
        let emoji = "🙂".as_bytes();
        let mut stream = Utf8Stream::default();
        assert_eq!(stream.push(&[b'a', emoji[0]]), "a");
        assert_eq!(stream.push(&emoji[1..3]), "");
        assert_eq!(stream.push(&[emoji[3], b'b']), "🙂b");
    }

    #[test]
    fn invalid_bytes_become_replacement_characters() {
        let mut stream = Utf8Stream::default();
        assert_eq!(stream.push(b"a\xffb"), "a\u{fffd}b");
        assert_eq!(stream.push(&"é".as_bytes()[..1]), "");
        assert_eq!(stream.finish(), "\u{fffd}");
    }
}
