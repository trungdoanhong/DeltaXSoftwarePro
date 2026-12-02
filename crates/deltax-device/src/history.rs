//! Recent commands, for `command(id)`. Also the source of command ids.

use crate::tuning::HISTORY_CAPACITY;
use deltax_contract::{now_ms, CommandId, CommandOrigin, CommandRecord, CommandState};
use std::collections::VecDeque;

pub(crate) struct History {
    next_id: CommandId,
    /// Sorted by id (ids are handed out under this structure's lock).
    records: VecDeque<CommandRecord>,
}

impl History {
    pub(crate) fn new() -> Self {
        Self {
            next_id: 0,
            records: VecDeque::new(),
        }
    }

    /// A new `queued` record with the next id.
    pub(crate) fn create(
        &mut self,
        device: &str,
        text: &str,
        origin: CommandOrigin,
    ) -> CommandRecord {
        self.next_id += 1;
        let record = CommandRecord {
            id: self.next_id,
            device: device.to_string(),
            text: text.to_string(),
            origin,
            state: CommandState::Queued,
            replies: Vec::new(),
            error: None,
            queued_at: now_ms(),
            sent_at: None,
            finished_at: None,
        };
        self.records.push_back(record.clone());
        while self.records.len() > HISTORY_CAPACITY {
            self.records.pop_front();
        }
        record
    }

    /// Store the newer copy of a record (ignored when it is no longer kept).
    pub(crate) fn update(&mut self, record: &CommandRecord) {
        if let Ok(index) = self.records.binary_search_by_key(&record.id, |r| r.id) {
            self.records[index] = record.clone();
        }
    }

    pub(crate) fn get(&self, id: CommandId) -> Option<CommandRecord> {
        self.records
            .binary_search_by_key(&id, |r| r.id)
            .ok()
            .map(|index| self.records[index].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_increase_and_old_records_are_dropped() {
        let mut history = History::new();
        let first = history.create("robot0", "G28", CommandOrigin::Manual);
        assert_eq!(first.id, 1);
        assert_eq!(first.state, CommandState::Queued);
        let mut done = first.clone();
        done.state = CommandState::Done;
        history.update(&done);
        assert_eq!(history.get(1).unwrap().state, CommandState::Done);

        for _ in 0..HISTORY_CAPACITY {
            history.create("robot0", "Position", CommandOrigin::System);
        }
        assert!(history.get(1).is_none());
        assert!(history.get(2).is_some());
        let last = HISTORY_CAPACITY as u64 + 1;
        assert_eq!(history.get(last).unwrap().id, last);
        assert!(history.get(last + 1).is_none());
        // Updating a dropped record is harmless.
        history.update(&done);
        assert!(history.get(1).is_none());
    }
}
