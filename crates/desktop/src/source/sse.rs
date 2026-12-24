//! A minimal Server-Sent Events reader: `event` and `data` fields only, which is all the FAgent
//! streams need (the follower keeps its own revision, so `id` is not read).

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Event {
    /// The `event` field; empty for an unnamed event.
    pub name: String,
    /// The `data` lines joined with a newline.
    pub data: String,
}

/// Longest partial line or event kept; the FAgent events are far smaller.
const MAX_BUFFER: usize = 4 * 1024 * 1024;

/// Splits a byte stream into events across arbitrary chunk boundaries.
#[derive(Default)]
pub struct Parser {
    line: Vec<u8>,
    event: Event,
    has_data: bool,
    /// The last chunk ended in `\r`; a `\n` that follows belongs to the same line end.
    after_cr: bool,
}

impl Parser {
    /// The events completed by `chunk`; an error when a line or event outgrows the buffer.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Event>, &'static str> {
        let mut done = Vec::new();
        for &byte in chunk {
            let after_cr = std::mem::take(&mut self.after_cr);
            match byte {
                b'\n' if after_cr => {}
                b'\n' | b'\r' => {
                    self.after_cr = byte == b'\r';
                    self.end_line(&mut done);
                }
                _ => self.line.push(byte),
            }
            if self.line.len() + self.event.data.len() > MAX_BUFFER {
                return Err("event too large");
            }
        }
        Ok(done)
    }

    fn end_line(&mut self, done: &mut Vec<Event>) {
        let line = std::mem::take(&mut self.line);
        let line = String::from_utf8_lossy(&line);
        if line.is_empty() {
            let event = std::mem::take(&mut self.event);
            // As the specification says, an event without data is not dispatched.
            if std::mem::take(&mut self.has_data) {
                done.push(event);
            }
            return;
        }
        let (field, value) = line.split_once(':').unwrap_or((&line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => self.event.name = value.into(),
            "data" => {
                if self.has_data {
                    self.event.data.push('\n');
                }
                self.event.data.push_str(value);
                self.has_data = true;
            }
            // An empty field name is a comment (the heartbeat); others are not used here.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(name: &str, data: &str) -> Event {
        Event {
            name: name.into(),
            data: data.into(),
        }
    }

    #[test]
    fn events_survive_every_chunk_boundary_and_line_ending() {
        let text = "event: commit\nid: p:2\ndata: {\"revision\":2}\n\n: heartbeat\n\ndata: a\ndata:b\n\nevent: empty\n\n";
        let expected = [event("commit", "{\"revision\":2}"), event("", "a\nb")];
        for ending in ["\n", "\r\n", "\r"] {
            let bytes = text.replace('\n', ending).into_bytes();
            for cut in 0..=bytes.len() {
                let mut parser = Parser::default();
                let mut events = parser.push(&bytes[..cut]).unwrap();
                events.extend(parser.push(&bytes[cut..]).unwrap());
                assert_eq!(events, expected, "{ending:?} at {cut}");
            }
        }
    }

    #[test]
    fn an_endless_line_is_an_error() {
        let mut parser = Parser::default();
        assert!(parser.push(&vec![b'x'; MAX_BUFFER + 1]).is_err());
    }
}
