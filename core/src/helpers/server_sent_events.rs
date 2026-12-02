//! Reading server-sent events from a response's bytes as they come: the
//! data of each event, its `data:` lines joined. Comments, the lines a
//! keep-alive sends, are skipped, and so are an event's name, id and
//! retry, which nothing here uses. A line may be split across chunks,
//! even within a character. See the HTML standard's "event stream".

/// The events read so far, and the part of a line not yet ended.
#[derive(Debug, Default)]
pub struct Parser {
    line: Vec<u8>,
    data: Vec<String>,
}

impl Parser {
    /// Reads a chunk: the data of each event it ended, in order.
    pub fn read(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut ended = Vec::new();
        for &byte in chunk {
            if byte != b'\n' {
                self.line.push(byte);
                continue;
            }
            let mut line = std::mem::take(&mut self.line);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if let Some(data) = self.read_line(&String::from_utf8_lossy(&line)) {
                ended.push(data);
            }
        }
        ended
    }

    /// Reads one whole line: an event's data when it was the blank line
    /// that ends one.
    fn read_line(&mut self, line: &str) -> Option<String> {
        if line.is_empty() {
            if self.data.is_empty() {
                return None;
            }
            return Some(std::mem::take(&mut self.data).join("\n"));
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        if field == "data" {
            self.data
                .push(value.strip_prefix(' ').unwrap_or(value).to_string());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_sent_events_answer_each_events_data_and_skip_comments() {
        let mut parser = Parser::default();
        let read = parser.read(b": keep-alive\n\ndata: {\"kind\":\"sync\"}\n\nevent: x\nid: 1\ndata:two\ndata: lines\n\n");
        assert_eq!(read, ["{\"kind\":\"sync\"}", "two\nlines"]);
    }

    #[test]
    fn server_sent_events_wait_for_the_end_of_a_split_line_and_event() {
        let mut parser = Parser::default();
        let text = "data: caf\u{e9}\r\n\r\n".as_bytes();
        let (first, rest) = text.split_at(9);
        assert!(parser.read(first).is_empty(), "within the é");
        assert_eq!(parser.read(rest), ["caf\u{e9}"]);
        assert!(parser.read(b"data: half").is_empty());
        assert!(parser.read(b"\n").is_empty(), "not ended yet");
        assert_eq!(parser.read(b"\n"), ["half"]);
    }
}
