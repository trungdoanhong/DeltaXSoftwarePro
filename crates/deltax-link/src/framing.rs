//! Turns a byte stream into text lines (the receive half of the link framing).

/// Longest line delivered in one piece, in bytes (terminator excluded).
pub(crate) const MAX_LINE: usize = 4096;

/// Splits incoming bytes on `\n`.
///
/// - one trailing `\r` is removed from a terminated line,
/// - empty lines are dropped,
/// - invalid UTF-8 is replaced lossily,
/// - a line never exceeds [`MAX_LINE`] bytes: as soon as one more byte arrives, the first
///   `MAX_LINE` bytes are delivered as a line of their own and the rest starts a new line
///   (nothing is thrown away, memory stays bounded when a device sends garbage without
///   line ends, e.g. at a wrong baud rate).
///
/// Bytes after the last `\n` stay pending until their terminator arrives, or until the line
/// ends with `\r` and stays quiet ([`LineSplitter::idle`]).
#[derive(Default)]
pub(crate) struct LineSplitter {
    pending: Vec<u8>,
}

impl LineSplitter {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Feeds received bytes; `emit` is called once per complete line, in order.
    pub(crate) fn push(&mut self, mut data: &[u8], mut emit: impl FnMut(String)) {
        while !data.is_empty() {
            match data.iter().position(|&b| b == b'\n') {
                Some(end) => {
                    self.extend(&data[..end], &mut emit);
                    if self.pending.last() == Some(&b'\r') {
                        self.pending.pop();
                    }
                    self.flush(&mut emit);
                    data = &data[end + 1..];
                }
                None => {
                    self.extend(data, &mut emit);
                    return;
                }
            }
        }
    }

    /// Appends line content, cutting whenever the line would exceed [`MAX_LINE`].
    fn extend(&mut self, mut part: &[u8], emit: &mut impl FnMut(String)) {
        while self.pending.len() + part.len() > MAX_LINE {
            let room = MAX_LINE - self.pending.len();
            self.pending.extend_from_slice(&part[..room]);
            part = &part[room..];
            self.flush(emit);
        }
        self.pending.extend_from_slice(part);
    }

    /// The line has been quiet for a while. A device that ends its lines with `\r` alone (many
    /// barcode readers) never sends the `\n` the splitter waits for: its line is delivered
    /// now. A `\n` that still comes afterwards is an empty line, which is dropped.
    pub(crate) fn idle(&mut self, mut emit: impl FnMut(String)) {
        if self.pending.last() == Some(&b'\r') {
            self.pending.pop();
            self.flush(&mut emit);
        }
    }

    /// A line waits for its end and looks finished: [`Self::idle`] would deliver it.
    pub(crate) fn ends_with_cr(&self) -> bool {
        self.pending.last() == Some(&b'\r')
    }

    fn flush(&mut self, emit: &mut impl FnMut(String)) {
        if !self.pending.is_empty() {
            emit(String::from_utf8_lossy(&self.pending).into_owned());
            self.pending.clear();
        }
    }
}

/// The bytes that go on the wire for one outgoing line.
pub(crate) fn encode_line(line: &str) -> Vec<u8> {
    let mut data = Vec::with_capacity(line.len() + 1);
    data.extend_from_slice(line.as_bytes());
    data.push(b'\n');
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(chunks: &[&[u8]]) -> Vec<String> {
        let mut splitter = LineSplitter::new();
        let mut lines = Vec::new();
        for chunk in chunks {
            splitter.push(chunk, |line| lines.push(line));
        }
        lines
    }

    #[test]
    fn splits_on_lf_and_strips_one_cr() {
        assert_eq!(split(&[b"Ok\nYesDelta\r\n"]), ["Ok", "YesDelta"]);
        // Only one `\r` is removed, and only at the end.
        assert_eq!(split(&[b"a\r\r\nb\rc\n"]), ["a\r", "b\rc"]);
    }

    #[test]
    fn drops_empty_lines() {
        assert_eq!(split(&[b"\n\r\n\n\rOk\n\r\n"]), ["\rOk"]);
        assert!(split(&[b"\r\n\r\n"]).is_empty());
        // Whitespace is content, not an empty line.
        assert_eq!(split(&[b" \n"]), [" "]);
    }

    #[test]
    fn joins_lines_split_across_reads() {
        assert_eq!(
            split(&[b"X:1", b"0.5 Y", b":2\r", b"\nOk", b"\n"]),
            ["X:10.5 Y:2", "Ok"]
        );
        // One byte at a time.
        let bytes: Vec<&[u8]> = b"Ok\r\nG28\n".chunks(1).collect();
        assert_eq!(split(&bytes), ["Ok", "G28"]);
    }

    #[test]
    fn keeps_unterminated_data_pending() {
        assert!(split(&[b"no line end yet"]).is_empty());
    }

    #[test]
    fn replaces_invalid_utf8() {
        assert_eq!(split(&[b"\xffOk\xfe\n"]), ["\u{fffd}Ok\u{fffd}"]);
        assert_eq!(split(&["Tốc độ\n".as_bytes()]), ["Tốc độ"]);
    }

    #[test]
    fn cuts_long_lines() {
        let mut data = vec![b'a'; 5000];
        data.extend_from_slice(b"\nOk\n");
        let lines = split(&[&data]);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "a".repeat(MAX_LINE));
        assert_eq!(lines[1], "a".repeat(5000 - MAX_LINE));
        assert_eq!(lines[2], "Ok");

        // The same bytes in small reads give the same lines.
        let chunks: Vec<&[u8]> = data.chunks(7).collect();
        assert_eq!(split(&chunks), lines);
    }

    #[test]
    fn a_line_of_exactly_the_limit_is_not_cut() {
        for ending in [&b"\n"[..], &b"\r\n"[..]] {
            let mut data = vec![b'b'; MAX_LINE];
            data.extend_from_slice(ending);
            assert_eq!(split(&[&data]), ["b".repeat(MAX_LINE)]);
        }
        // The line end may arrive in a later read.
        let body = vec![b'b'; MAX_LINE];
        assert_eq!(split(&[&body, b"\r", b"\n"]), ["b".repeat(MAX_LINE)]);
    }

    #[test]
    fn garbage_without_line_ends_stays_bounded() {
        let mut splitter = LineSplitter::new();
        let mut count = 0;
        let chunk = vec![0x55u8; 1000];
        for _ in 0..100 {
            splitter.push(&chunk, |line| {
                assert_eq!(line.len(), MAX_LINE);
                count += 1;
            });
            assert!(splitter.pending.len() <= MAX_LINE);
        }
        assert_eq!(count, 100_000 / MAX_LINE);
    }

    #[test]
    fn a_quiet_line_that_ends_with_cr_is_delivered() {
        let mut splitter = LineSplitter::new();
        let mut lines = Vec::new();
        splitter.push(b"8934567890123\r", |line| lines.push(line));
        assert!(lines.is_empty() && splitter.ends_with_cr());
        splitter.idle(|line| lines.push(line));
        assert_eq!(lines, ["8934567890123"]);
        // The `\n` of a slow CRLF is an empty line.
        splitter.push(b"\nnext\r", |line| lines.push(line));
        splitter.idle(|line| lines.push(line));
        assert_eq!(lines, ["8934567890123", "next"]);
        // Nothing happens to a line that is not finished.
        splitter.push(b"half", |line| lines.push(line));
        splitter.idle(|line| lines.push(line));
        assert_eq!(lines.len(), 2);
        assert!(!splitter.ends_with_cr());
    }

    #[test]
    fn encodes_outgoing_lines() {
        assert_eq!(encode_line("G28"), b"G28\n");
        assert_eq!(encode_line("M3\r"), b"M3\r\n");
        assert_eq!(encode_line(""), b"\n");
    }
}
