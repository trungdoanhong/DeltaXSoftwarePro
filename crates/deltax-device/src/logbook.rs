//! The device log: a ring of TX / RX / note lines with one sequence number for all devices.

use crate::tuning::{LOG_CAPACITY, LOG_PAGE_DEFAULT, LOG_PAGE_MAX};
use deltax_contract::{CommandId, CommandOrigin, LogDir, LogLine, LogPage, LogQuery};
use std::collections::VecDeque;

pub(crate) struct LogBook {
    /// Sequence number of the newest line ever written (never reset, not even by `clear`).
    seq: u64,
    /// Oldest first; `seq` strictly increasing.
    lines: VecDeque<LogLine>,
    capacity: usize,
}

impl LogBook {
    pub(crate) fn new() -> Self {
        Self::with_capacity(LOG_CAPACITY)
    }

    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            seq: 0,
            lines: VecDeque::new(),
            capacity: capacity.max(1),
        }
    }

    /// Append a line and return it (with its sequence number) for the `log` event.
    pub(crate) fn push(
        &mut self,
        ts: u64,
        device: Option<&str>,
        dir: LogDir,
        text: &str,
        origin: Option<&CommandOrigin>,
        command: Option<CommandId>,
    ) -> LogLine {
        self.seq += 1;
        let line = LogLine {
            seq: self.seq,
            ts,
            device: device.map(str::to_string),
            dir,
            text: text.to_string(),
            origin: origin.cloned(),
            command,
        };
        if self.lines.len() >= self.capacity {
            self.lines.pop_front();
        }
        self.lines.push_back(line.clone());
        line
    }

    /// One page, oldest first.
    ///
    /// - With `after_seq`: the **first** `limit` matching lines after it (forward paging;
    ///   `has_more` = newer matching lines exist). `before_seq` then only bounds the range.
    /// - Otherwise: the **last** `limit` matching lines (before `before_seq` when given;
    ///   `has_more` = older matching lines exist).
    ///
    /// `contains` is matched case-insensitively.
    pub(crate) fn query(&self, query: &LogQuery) -> LogPage {
        let limit = match query.limit {
            0 => LOG_PAGE_DEFAULT,
            n => (n as usize).min(LOG_PAGE_MAX),
        };
        let start = match query.after_seq {
            Some(after) => self.lines.partition_point(|l| l.seq <= after),
            None => 0,
        };
        let end = match query.before_seq {
            Some(before) => self.lines.partition_point(|l| l.seq < before),
            None => self.lines.len(),
        };
        if start >= end {
            return LogPage::default();
        }
        let needle = query
            .contains
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);
        let matches = |line: &LogLine| {
            if let Some(device) = &query.device {
                if line.device.as_deref() != Some(device.as_str()) {
                    return false;
                }
            }
            match &needle {
                Some(needle) => line.text.to_lowercase().contains(needle),
                None => true,
            }
        };
        let range = self.lines.range(start..end);
        let mut lines = Vec::new();
        let mut has_more = false;
        if query.after_seq.is_some() {
            for line in range.filter(|l| matches(l)) {
                if lines.len() == limit {
                    has_more = true;
                    break;
                }
                lines.push(line.clone());
            }
        } else {
            for line in range.rev().filter(|l| matches(l)) {
                if lines.len() == limit {
                    has_more = true;
                    break;
                }
                lines.push(line.clone());
            }
            lines.reverse();
        }
        LogPage { lines, has_more }
    }

    /// Forget the lines of one device, or every line. Sequence numbers keep counting.
    pub(crate) fn clear(&mut self, device: Option<&str>) {
        match device {
            Some(device) => self.lines.retain(|l| l.device.as_deref() != Some(device)),
            None => self.lines.clear(),
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.lines.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(n: u64) -> LogBook {
        let mut book = LogBook::new();
        for i in 1..=n {
            let device = if i % 2 == 0 { "robot0" } else { "conveyor0" };
            let dir = if i % 3 == 0 { LogDir::Rx } else { LogDir::Tx };
            book.push(i, Some(device), dir, &format!("Line {i}"), None, None);
        }
        book
    }

    fn seqs(page: &LogPage) -> Vec<u64> {
        page.lines.iter().map(|l| l.seq).collect()
    }

    #[test]
    fn default_page_is_the_newest_lines_oldest_first() {
        let book = book(600);
        let page = book.query(&LogQuery::default());
        assert_eq!(page.lines.len(), 500);
        assert_eq!(page.lines.first().unwrap().seq, 101);
        assert_eq!(page.lines.last().unwrap().seq, 600);
        assert!(page.has_more);

        let all = book.query(&LogQuery {
            limit: 1_000,
            ..LogQuery::default()
        });
        assert_eq!(all.lines.len(), 600);
        assert!(!all.has_more);
    }

    #[test]
    fn backward_paging_walks_to_the_oldest_line() {
        let book = book(25);
        let mut before = None;
        let mut seen = Vec::new();
        loop {
            let page = book.query(&LogQuery {
                before_seq: before,
                limit: 10,
                ..LogQuery::default()
            });
            let mut chunk = seqs(&page);
            before = chunk.first().copied();
            chunk.extend(seen);
            seen = chunk;
            if !page.has_more {
                break;
            }
        }
        assert_eq!(seen, (1..=25).collect::<Vec<_>>());
    }

    #[test]
    fn forward_paging_returns_the_first_lines_after_a_seq() {
        let book = book(25);
        let page = book.query(&LogQuery {
            after_seq: Some(20),
            limit: 3,
            ..LogQuery::default()
        });
        assert_eq!(seqs(&page), vec![21, 22, 23]);
        assert!(page.has_more);
        let page = book.query(&LogQuery {
            after_seq: Some(23),
            limit: 3,
            ..LogQuery::default()
        });
        assert_eq!(seqs(&page), vec![24, 25]);
        assert!(!page.has_more);
        let page = book.query(&LogQuery {
            after_seq: Some(25),
            ..LogQuery::default()
        });
        assert!(page.lines.is_empty());
        assert!(!page.has_more);
        // Both bounds: a window.
        let page = book.query(&LogQuery {
            after_seq: Some(5),
            before_seq: Some(9),
            ..LogQuery::default()
        });
        assert_eq!(seqs(&page), vec![6, 7, 8]);
    }

    #[test]
    fn filters_by_device_and_text() {
        let book = book(20);
        let page = book.query(&LogQuery {
            device: Some("robot0".into()),
            ..LogQuery::default()
        });
        assert_eq!(page.lines.len(), 10);
        assert!(page
            .lines
            .iter()
            .all(|l| l.device.as_deref() == Some("robot0")));
        // Case-insensitive text filter, combined with the device filter and a limit.
        let page = book.query(&LogQuery {
            device: Some("robot0".into()),
            contains: Some("line 1".into()),
            limit: 3,
            ..LogQuery::default()
        });
        assert_eq!(seqs(&page), vec![14, 16, 18]);
        assert!(page.has_more);
        let none = book.query(&LogQuery {
            device: Some("slider0".into()),
            ..LogQuery::default()
        });
        assert!(none.lines.is_empty());
    }

    #[test]
    fn ring_drops_the_oldest_and_clear_keeps_counting() {
        let mut book = LogBook::with_capacity(10);
        for i in 0..25 {
            book.push(0, Some("robot0"), LogDir::Tx, &format!("{i}"), None, None);
        }
        assert_eq!(book.len(), 10);
        let page = book.query(&LogQuery::default());
        assert_eq!(seqs(&page), (16..=25).collect::<Vec<_>>());

        book.push(0, Some("conveyor0"), LogDir::Info, "note", None, None);
        book.clear(Some("robot0"));
        assert_eq!(seqs(&book.query(&LogQuery::default())), vec![26]);
        book.clear(None);
        assert_eq!(book.len(), 0);
        let line = book.push(0, None, LogDir::Info, "after clear", None, None);
        assert_eq!(line.seq, 27);
    }

    #[test]
    fn the_ring_holds_at_least_fifty_thousand_lines() {
        let mut book = LogBook::new();
        for _ in 0..50_010 {
            book.push(0, None, LogDir::Rx, "x", None, None);
        }
        assert_eq!(book.len(), 50_000);
    }
}
