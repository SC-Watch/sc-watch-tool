//! What the watcher is doing that the page shows but no database holds -
//! the mining overlay's state, and whether the always-on reading is on.
//! One process only (`sc-watch`): the watcher
//! writes it, the page's live stream reads it, and a change wakes the
//! stream as a commit does. Not in the Python, whose page and watcher are
//! two programs; the page without a board (`sc-watch-ui`) is unchanged.

use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::db::Changes;

#[derive(Debug, Default)]
pub struct Board {
    state: Mutex<State>,
    changes: Option<Arc<Changes>>,
}

#[derive(Debug, Default)]
struct State {
    /// Goes up with each change.
    changed: u64,
    /// The mining overlay's (None: nothing to show, e.g. it is off).
    mining: Option<Value>,
    /// The always-on reading's (None: it has no key).
    tracking: Option<Value>,
}

impl Board {
    /// A board whose changes wake whoever waits on `changes`.
    pub fn new(changes: Option<Arc<Changes>>) -> Self {
        Board {
            state: Mutex::default(),
            changes,
        }
    }

    /// Shows `value` as the mining overlay's state (None: nothing); a value
    /// equal to the one shown is no change.
    pub fn set(&self, value: Option<Value>) {
        self.change(|s| &mut s.mining, value);
    }

    /// The same for the always-on reading's state.
    pub fn set_tracking(&self, value: Option<Value>) {
        self.change(|s| &mut s.tracking, value);
    }

    fn change(&self, of: impl Fn(&mut State) -> &mut Option<Value>, value: Option<Value>) {
        {
            let mut s = self.lock();
            if *of(&mut s) == value {
                return;
            }
            *of(&mut s) = value;
            s.changed += 1;
        }
        if let Some(c) = &self.changes {
            c.bump();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The change number and the mining overlay's state.
    pub fn get(&self) -> (u64, Option<Value>) {
        let s = self.lock();
        (s.changed, s.mining.clone())
    }

    /// The always-on reading's state.
    pub fn tracking(&self) -> Option<Value> {
        self.lock().tracking.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_change_counts_and_wakes_an_equal_one_does_not() {
        let changes = Arc::new(Changes::default());
        let board = Board::new(Some(changes.clone()));
        assert_eq!(board.get(), (0, None));
        board.set(None);
        assert_eq!((board.get().0, changes.seen()), (0, 0));
        board.set(Some(json!({"state": "looking"})));
        assert_eq!(board.get(), (1, Some(json!({"state": "looking"}))));
        assert_eq!(changes.seen(), 1);
        board.set(Some(json!({"state": "looking"})));
        assert_eq!((board.get().0, changes.seen()), (1, 1));
        board.set(None);
        assert_eq!(board.get(), (2, None));
        assert_eq!(changes.seen(), 2);
        // The always-on reading's state is beside it, and counts as well.
        board.set_tracking(Some(json!({"on": true})));
        assert_eq!(board.get(), (3, None));
        assert_eq!(board.tracking(), Some(json!({"on": true})));
        board.set_tracking(Some(json!({"on": true})));
        assert_eq!((board.get().0, changes.seen()), (3, 3));
    }
}
