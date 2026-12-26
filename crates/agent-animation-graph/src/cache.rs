//! The node cache: a node's answer kept by what it was worked out from, so a
//! composition of a graph that changed only somewhere near its end reuses
//! every node before the change.
//!
//! A node is a pure step — its answer is a function of its configuration, the
//! flows its inputs hand it, and the times it is applied at — so it is cached
//! by a content key over exactly those:
//!
//! ```text
//! key(node)  = H( kind, the node's configuration without its id,
//!                 the keys of its inputs,
//!                 the times it is applied at, its clip's first time, the graph's step )
//! key(import) = H( id, asset path, skeleton, the asset file's size and mtime,
//!                  the sidecar's size and mtime )
//! ```
//!
//! The key of an `import` carries its own id (a part is named by the id of the
//! node that imported it) and the two files it opens; every other node's key
//! carries the keys of its inputs, so the same subgraph under another id is
//! the same key, and changing one node invalidates that node and everything
//! after it while its siblings stay hits.
//!
//! The cache is a process-memory LRU by entries: every entry holds a flow (a
//! whole animation for each joint and channel), so it is bounded by a count
//! of entries rather than by bytes, and the daemon sets the count.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use crate::graph::{Flow, Layer};

/// How many entries a cache holds when nothing says otherwise.
pub const DEFAULT_CAPACITY: usize = 64;

/// What a node answered: the flow it handed on, and — for a step node — the
/// layer it recorded and how long that took.
pub struct Entry {
    pub flow: Flow,
    pub layer: Option<(Layer, Duration)>,
}

impl Entry {
    pub fn new(flow: Flow, layer: Option<(Layer, Duration)>) -> Self {
        Self { flow, layer }
    }
}

/// A bounded, content-addressed cache of node answers.
pub struct Cache {
    capacity: usize,
    entries: HashMap<u64, (u64, Rc<Entry>)>,
    tick: u64,
    hits: usize,
    misses: usize,
}

impl Default for Cache {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}

impl Cache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: HashMap::new(),
            tick: 0,
            hits: 0,
            misses: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many lookups this cache has answered from an entry.
    pub fn hits(&self) -> usize {
        self.hits
    }

    /// How many lookups this cache has had to answer by composing the node.
    pub fn misses(&self) -> usize {
        self.misses
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// The entry `key` names, when it is there.
    pub fn get(&mut self, key: u64) -> Option<Rc<Entry>> {
        let tick = self.next_tick();
        match self.entries.get_mut(&key) {
            Some((used, entry)) => {
                *used = tick;
                self.hits += 1;
                Some(Rc::clone(entry))
            }
            None => {
                self.misses += 1;
                None
            }
        }
    }

    /// Keep `entry` under `key`. A cache of no capacity keeps nothing.
    pub fn put(&mut self, key: u64, entry: Entry) {
        if self.capacity == 0 {
            return;
        }
        let tick = self.next_tick();
        if !self.entries.contains_key(&key) && self.entries.len() >= self.capacity {
            // Least recently used out: the entry whose tick is smallest.
            if let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(key, _)| *key)
            {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(key, (tick, Rc::new(entry)));
    }

    fn next_tick(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }
}
