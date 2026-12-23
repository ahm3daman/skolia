//! Ctrl+F find state: a document-wide text search, its hits streaming in off the UI thread.

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use engine::{DocHandle, EngineHandle, SearchHit, SearchUpdate};

pub struct SearchState {
    pub open: bool,
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub current: Option<usize>,
    rx: Option<Receiver<SearchUpdate>>,
    cancel: Arc<AtomicBool>,
    /// Set for one frame after `current` changes, so the viewer scrolls it into view.
    pub jump_to_hit: bool,
    /// Whether the first hit of this search leaves the view where it is.
    stay: bool,
    /// Set once a search jump is in the history, so the jumps made while the query is still
    /// being typed add no more. Cleared by next/previous and by closing the bar.
    pub jump_recorded: bool,
    pub request_focus: bool,
}

impl SearchState {
    pub(crate) fn new() -> Self {
        Self {
            open: false,
            query: String::new(),
            hits: Vec::new(),
            current: None,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
            jump_to_hit: false,
            stay: false,
            jump_recorded: false,
            request_focus: false,
        }
    }

    /// Closes the find bar and cancels any search still in flight, so results that are no
    /// longer shown stop being streamed and computed. `hits`/`query` are left as they are, so
    /// reopening the bar shows the same results until the query changes again.
    pub fn close(&mut self) {
        self.open = false;
        self.jump_recorded = false;
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Cancels any search in flight and starts a new one for `query` (or just clears
    /// everything, if `query` is empty).
    pub fn start_search(&mut self, engine: &EngineHandle, doc: DocHandle, query: String) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.hits.clear();
        self.current = None;
        self.stay = false;
        if query.is_empty() {
            self.rx = None;
            return;
        }
        self.cancel = Arc::new(AtomicBool::new(false));
        self.rx = Some(engine.request_search(doc, query, self.cancel.clone()));
    }

    /// Searches again, as the document's words have changed, without taking the reader anywhere.
    pub fn refresh(&mut self, engine: &EngineHandle, doc: DocHandle) {
        self.start_search(engine, doc, self.query.clone());
        self.stay = true;
    }

    /// Drains whatever search results have arrived since the last frame.
    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        loop {
            match rx.try_recv() {
                Ok(SearchUpdate::Hit(hit)) => {
                    let is_first = self.hits.is_empty();
                    self.hits.push(hit);
                    if is_first {
                        self.current = Some(0);
                        self.jump_to_hit = !self.stay;
                    }
                }
                Ok(SearchUpdate::Done) => {
                    self.rx = None;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.rx = None;
                    break;
                }
            }
        }
    }

    /// Still waiting on more results for the current query.
    pub fn is_searching(&self) -> bool {
        self.rx.is_some()
    }

    pub fn go_next(&mut self) {
        if self.hits.is_empty() {
            return;
        }
        self.current = Some((self.current.unwrap_or(0) + 1) % self.hits.len());
        self.jump_recorded = false;
        self.jump_to_hit = true;
    }

    pub fn go_previous(&mut self) {
        if self.hits.is_empty() {
            return;
        }
        let len = self.hits.len();
        self.current = Some((self.current.unwrap_or(0) + len - 1) % len);
        self.jump_recorded = false;
        self.jump_to_hit = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search_with_hits(count: usize) -> SearchState {
        let mut search = SearchState::new();
        for i in 0..count {
            search.hits.push(SearchHit {
                page_index: i as u32,
                rects: Vec::new(),
            });
        }
        search
    }

    #[test]
    fn go_next_wraps_around_to_the_first_hit() {
        let mut search = search_with_hits(3);
        search.current = Some(2);
        search.go_next();
        assert_eq!(search.current, Some(0));
        assert!(search.jump_to_hit);
    }

    #[test]
    fn go_previous_wraps_around_to_the_last_hit() {
        let mut search = search_with_hits(3);
        search.current = Some(0);
        search.go_previous();
        assert_eq!(search.current, Some(2));
    }

    #[test]
    fn go_next_on_no_hits_does_nothing() {
        let mut search = SearchState::new();
        search.go_next();
        assert_eq!(search.current, None);
        assert!(!search.jump_to_hit);
    }
}
