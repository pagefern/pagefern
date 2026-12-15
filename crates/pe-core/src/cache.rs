//! A small LRU cache bounded by an estimated byte cost, used for rendered
//! tiles and thumbnails. Values are generic so the UI can store GPU texture
//! handles directly.

use std::collections::HashMap;
use std::hash::Hash;

pub struct LruCache<K, V> {
    map: HashMap<K, (V, usize, u64)>,
    budget: usize,
    used: usize,
    clock: u64,
}

impl<K: Eq + Hash + Clone, V> LruCache<K, V> {
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            map: HashMap::new(),
            budget: budget_bytes,
            used: 0,
            clock: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn used_bytes(&self) -> usize {
        self.used
    }
    pub fn budget_bytes(&self) -> usize {
        self.budget
    }

    pub fn contains(&self, k: &K) -> bool {
        self.map.contains_key(k)
    }

    /// Looks up a value and marks it as recently used.
    pub fn get(&mut self, k: &K) -> Option<&V> {
        self.clock += 1;
        let clock = self.clock;
        self.map.get_mut(k).map(|e| {
            e.2 = clock;
            &e.0
        })
    }

    /// Looks up a value without touching its recency.
    pub fn peek(&self, k: &K) -> Option<&V> {
        self.map.get(k).map(|e| &e.0)
    }

    /// Inserts a value with its byte cost, evicting least recently used
    /// entries until the cache fits its budget again. Returns the evicted
    /// values so the caller can free resources they own.
    pub fn insert(&mut self, k: K, v: V, cost: usize) -> Vec<V> {
        self.clock += 1;
        if let Some(old) = self.map.insert(k, (v, cost, self.clock)) {
            self.used -= old.1;
        }
        self.used += cost;
        let mut evicted = Vec::new();
        while self.used > self.budget && self.map.len() > 1 {
            let oldest = self
                .map
                .iter()
                .min_by_key(|(_, e)| e.2)
                .map(|(k, _)| k.clone())
                .expect("non-empty");
            if let Some((v, c, _)) = self.map.remove(&oldest) {
                self.used -= c;
                evicted.push(v);
            }
        }
        evicted
    }

    /// Removes every entry for which `keep` returns false.
    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        let used = &mut self.used;
        self.map.retain(|k, e| {
            let k2 = keep(k);
            if !k2 {
                *used -= e.1;
            }
            k2
        });
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.used = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_least_recently_used_over_budget() {
        let mut c = LruCache::new(100);
        c.insert("a", 1, 40);
        c.insert("b", 2, 40);
        assert_eq!(c.get(&"a"), Some(&1)); // a is now newer than b
        let ev = c.insert("c", 3, 40);
        assert_eq!(ev, vec![2]);
        assert!(c.contains(&"a") && c.contains(&"c") && !c.contains(&"b"));
        assert_eq!(c.used_bytes(), 80);
    }

    #[test]
    fn replacing_a_key_updates_cost() {
        let mut c = LruCache::new(100);
        c.insert(1, "x", 60);
        c.insert(1, "y", 10);
        assert_eq!(c.used_bytes(), 10);
        assert_eq!(c.peek(&1), Some(&"y"));
    }

    #[test]
    fn oversized_single_entry_is_kept() {
        let mut c = LruCache::new(10);
        c.insert(1, (), 50);
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn retain_frees_cost() {
        let mut c = LruCache::new(100);
        c.insert(1, (), 10);
        c.insert(2, (), 20);
        c.retain(|k| *k == 2);
        assert_eq!(c.used_bytes(), 20);
    }
}
