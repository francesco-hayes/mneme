//! A reader for server-sent events, as much of the format as chat
//! completion streams use: `data:` lines joined into one event per blank
//! line, comments, and other fields ignored.

use std::io::{self, BufRead};

/// The longest line accepted. A chunk of a chat stream is a few hundred
/// bytes; this only stops a broken server from growing a line forever.
pub(crate) const MAX_LINE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Item {
    /// The joined `data:` lines of one event.
    Data(String),
    /// A comment line (`: keep-alive`) or a field other than `data`. Returned
    /// so the caller can check its timers; it carries no text.
    Other,
}

pub(crate) struct EventReader<R> {
    inner: R,
    data: Option<String>,
    done: bool,
}

impl<R: BufRead> EventReader<R> {
    pub(crate) fn new(inner: R) -> Self {
        EventReader {
            inner,
            data: None,
            done: false,
        }
    }

    /// The next item, or `None` at the end of the stream. An event that the
    /// stream ends in the middle of is still returned.
    pub(crate) fn next_item(&mut self) -> io::Result<Option<Item>> {
        loop {
            if self.done {
                return Ok(self.data.take().map(Item::Data));
            }
            let Some(line) = read_line(&mut self.inner)? else {
                self.done = true;
                continue;
            };
            if line.is_empty() {
                if let Some(data) = self.data.take() {
                    return Ok(Some(Item::Data(data)));
                }
                continue;
            }
            if line.starts_with(':') {
                return Ok(Some(Item::Other));
            }
            let (field, value) = match line.split_once(':') {
                Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
                None => (line.as_str(), ""),
            };
            if field != "data" {
                return Ok(Some(Item::Other));
            }
            match &mut self.data {
                Some(data) => {
                    data.push('\n');
                    data.push_str(value);
                }
                None => self.data = Some(value.to_owned()),
            }
        }
    }
}

/// One line without its `\n` or `\r\n`, or `None` at the end of the stream.
fn read_line(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    loop {
        let buffer = match reader.fill_buf() {
            Ok(buffer) => buffer,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if buffer.is_empty() {
            if line.is_empty() {
                return Ok(None);
            }
            break;
        }
        match buffer.iter().position(|&b| b == b'\n') {
            Some(end) => {
                line.extend_from_slice(&buffer[..end]);
                reader.consume(end + 1);
                break;
            }
            None => {
                let len = buffer.len();
                line.extend_from_slice(buffer);
                reader.consume(len);
            }
        }
        if line.len() > MAX_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a line of the stream is too long",
            ));
        }
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    if line.len() > MAX_LINE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a line of the stream is too long",
        ));
    }
    String::from_utf8(line)
        .map(Some)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "the stream is not UTF-8"))
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Cursor};

    use super::*;

    fn items(text: &str) -> Vec<Item> {
        // A tiny buffer so lines arrive split across reads.
        let mut reader = EventReader::new(BufReader::with_capacity(3, Cursor::new(text)));
        let mut out = Vec::new();
        while let Some(item) = reader.next_item().unwrap() {
            out.push(item);
        }
        out
    }

    fn data(text: &str) -> Item {
        Item::Data(text.to_owned())
    }

    #[test]
    fn events_comments_and_fields() {
        let stream = ": keep-alive\r\n\r\ndata: {\"a\":1}\r\n\r\nevent: x\ndata:two\ndata: lines\n\ndata: [DONE]\n\n";
        assert_eq!(
            items(stream),
            vec![
                Item::Other,
                data("{\"a\":1}"),
                Item::Other,
                data("two\nlines"),
                data("[DONE]"),
            ]
        );
    }

    #[test]
    fn unfinished_event_at_the_end_is_returned() {
        assert_eq!(items("data: last"), vec![data("last")]);
        assert_eq!(items(""), vec![]);
        assert_eq!(items("\n\n\n"), vec![]);
    }

    #[test]
    fn overlong_line_is_an_error() {
        let long = format!("data: {}\n\n", "x".repeat(MAX_LINE_BYTES + 1));
        let mut reader = EventReader::new(Cursor::new(long));
        assert_eq!(
            reader.next_item().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
