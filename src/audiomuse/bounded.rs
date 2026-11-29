//! A map that holds at most `limit` entries; the one stored longest ago
//! goes first.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

pub struct Bounded<K, V> {
    limit: usize,
    values: HashMap<K, V>,
    /// Keys, oldest first. Holds exactly the keys of `values`.
    order: VecDeque<K>,
}

impl<K: Hash + Eq + Clone, V> Bounded<K, V> {
    pub fn new(limit: usize) -> Self {
        Bounded {
            limit,
            values: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// Stores `value`; a key held already becomes the newest.
    pub fn insert(&mut self, key: K, value: V) {
        self.order.retain(|held| *held != key);
        self.order.push_back(key.clone());
        self.values.insert(key, value);

        while self.order.len() > self.limit {
            if let Some(oldest) = self.order.pop_front() {
                self.values.remove(&oldest);
            }
        }
    }

    pub fn get(&self, key: &K) -> Option<&V> {
        self.values.get(key)
    }
}
