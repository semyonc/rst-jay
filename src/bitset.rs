//! Efficient bit set implementation for lookahead sets.
//!
//! This module provides a `BitSet` type optimized for the LALR algorithm's
//! lookahead set operations. It replaces the C code's manual bit manipulation
//! using arrays of unsigned integers.

use std::fmt;
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

/// Number of bits per word (using u64 for modern CPUs).
const BITS_PER_WORD: usize = 64;

/// A fixed-size bit set optimized for lookahead computations.
///
/// This is designed to efficiently represent sets of token indices
/// for LALR lookahead computation.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct BitSet {
    /// The underlying storage.
    data: Vec<u64>,
    /// The logical capacity in bits.
    capacity: usize,
}

impl BitSet {
    /// Create a new empty bit set with the given capacity.
    ///
    /// # Arguments
    /// * `capacity` - Maximum number of bits (typically ntokens)
    pub fn new(capacity: usize) -> Self {
        let num_words = Self::words_needed(capacity);
        Self {
            data: vec![0; num_words],
            capacity,
        }
    }

    /// Create a bit set with all bits set to 1.
    pub fn all_ones(capacity: usize) -> Self {
        let num_words = Self::words_needed(capacity);
        let mut data = vec![!0u64; num_words];

        // Clear unused bits in the last word
        let remainder = capacity % BITS_PER_WORD;
        if remainder != 0 && !data.is_empty() {
            let last_idx = data.len() - 1;
            data[last_idx] = (1u64 << remainder) - 1;
        }

        Self { data, capacity }
    }

    /// Calculate the number of u64 words needed for n bits.
    #[inline]
    fn words_needed(n: usize) -> usize {
        (n + BITS_PER_WORD - 1) / BITS_PER_WORD
    }

    /// Get the capacity (maximum number of bits).
    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Get the number of words in the underlying storage.
    #[inline]
    pub fn word_count(&self) -> usize {
        self.data.len()
    }

    /// Insert a bit at the given position.
    ///
    /// # Panics
    /// Panics if `bit >= capacity`.
    #[inline]
    pub fn insert(&mut self, bit: usize) {
        debug_assert!(bit < self.capacity, "bit index out of bounds");
        let word_idx = bit / BITS_PER_WORD;
        let bit_idx = bit % BITS_PER_WORD;
        self.data[word_idx] |= 1u64 << bit_idx;
    }

    /// Remove a bit at the given position.
    ///
    /// # Panics
    /// Panics if `bit >= capacity`.
    #[inline]
    pub fn remove(&mut self, bit: usize) {
        debug_assert!(bit < self.capacity, "bit index out of bounds");
        let word_idx = bit / BITS_PER_WORD;
        let bit_idx = bit % BITS_PER_WORD;
        self.data[word_idx] &= !(1u64 << bit_idx);
    }

    /// Check if a bit is set.
    ///
    /// # Panics
    /// Panics if `bit >= capacity`.
    #[inline]
    pub fn contains(&self, bit: usize) -> bool {
        debug_assert!(bit < self.capacity, "bit index out of bounds");
        let word_idx = bit / BITS_PER_WORD;
        let bit_idx = bit % BITS_PER_WORD;
        (self.data[word_idx] >> bit_idx) & 1 != 0
    }

    /// Check if the bit set is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.data.iter().all(|&w| w == 0)
    }

    /// Count the number of set bits.
    pub fn count(&self) -> usize {
        self.data.iter().map(|w| w.count_ones() as usize).sum()
    }

    /// Clear all bits.
    pub fn clear(&mut self) {
        self.data.fill(0);
    }

    /// Compute the union with another bit set (self |= other).
    ///
    /// Returns true if self changed.
    pub fn union_with(&mut self, other: &BitSet) -> bool {
        debug_assert_eq!(self.capacity, other.capacity);
        let mut changed = false;
        for (a, &b) in self.data.iter_mut().zip(other.data.iter()) {
            let old = *a;
            *a |= b;
            if *a != old {
                changed = true;
            }
        }
        changed
    }

    /// Compute the intersection with another bit set (self &= other).
    pub fn intersect_with(&mut self, other: &BitSet) {
        debug_assert_eq!(self.capacity, other.capacity);
        for (a, &b) in self.data.iter_mut().zip(other.data.iter()) {
            *a &= b;
        }
    }

    /// Compute the difference with another bit set (self &= !other).
    pub fn difference_with(&mut self, other: &BitSet) {
        debug_assert_eq!(self.capacity, other.capacity);
        for (a, &b) in self.data.iter_mut().zip(other.data.iter()) {
            *a &= !b;
        }
    }

    /// Check if self is a subset of other.
    pub fn is_subset_of(&self, other: &BitSet) -> bool {
        debug_assert_eq!(self.capacity, other.capacity);
        self.data
            .iter()
            .zip(other.data.iter())
            .all(|(&a, &b)| a & !b == 0)
    }

    /// Check if self and other have any bits in common.
    pub fn intersects(&self, other: &BitSet) -> bool {
        debug_assert_eq!(self.capacity, other.capacity);
        self.data
            .iter()
            .zip(other.data.iter())
            .any(|(&a, &b)| a & b != 0)
    }

    /// Iterate over the indices of set bits.
    pub fn iter(&self) -> BitSetIter<'_> {
        BitSetIter {
            bitset: self,
            word_idx: 0,
            bit_idx: 0,
        }
    }

    /// Get a raw slice of the underlying data (for compatibility with C-style algorithms).
    pub fn as_slice(&self) -> &[u64] {
        &self.data
    }

    /// Get a mutable raw slice of the underlying data.
    pub fn as_mut_slice(&mut self) -> &mut [u64] {
        &mut self.data
    }
}

impl BitOr for &BitSet {
    type Output = BitSet;

    fn bitor(self, rhs: &BitSet) -> BitSet {
        debug_assert_eq!(self.capacity, rhs.capacity);
        let data = self
            .data
            .iter()
            .zip(rhs.data.iter())
            .map(|(&a, &b)| a | b)
            .collect();
        BitSet {
            data,
            capacity: self.capacity,
        }
    }
}

impl BitOrAssign<&BitSet> for BitSet {
    fn bitor_assign(&mut self, rhs: &BitSet) {
        self.union_with(rhs);
    }
}

impl BitAnd for &BitSet {
    type Output = BitSet;

    fn bitand(self, rhs: &BitSet) -> BitSet {
        debug_assert_eq!(self.capacity, rhs.capacity);
        let data = self
            .data
            .iter()
            .zip(rhs.data.iter())
            .map(|(&a, &b)| a & b)
            .collect();
        BitSet {
            data,
            capacity: self.capacity,
        }
    }
}

impl BitAndAssign<&BitSet> for BitSet {
    fn bitand_assign(&mut self, rhs: &BitSet) {
        self.intersect_with(rhs);
    }
}

impl fmt::Debug for BitSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BitSet{{{:?}}}", self.iter().collect::<Vec<_>>())
    }
}

impl FromIterator<usize> for BitSet {
    fn from_iter<I: IntoIterator<Item = usize>>(iter: I) -> Self {
        let items: Vec<usize> = iter.into_iter().collect();
        let capacity = items.iter().max().map_or(0, |&m| m + 1);
        let mut bitset = BitSet::new(capacity);
        for item in items {
            bitset.insert(item);
        }
        bitset
    }
}

impl<'a> IntoIterator for &'a BitSet {
    type Item = usize;
    type IntoIter = BitSetIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over set bits in a BitSet.
pub struct BitSetIter<'a> {
    bitset: &'a BitSet,
    word_idx: usize,
    bit_idx: usize,
}

impl<'a> Iterator for BitSetIter<'a> {
    type Item = usize;

    fn next(&mut self) -> Option<Self::Item> {
        while self.word_idx < self.bitset.data.len() {
            let word = self.bitset.data[self.word_idx];

            // Skip remaining bits in this word
            while self.bit_idx < BITS_PER_WORD {
                let absolute_bit = self.word_idx * BITS_PER_WORD + self.bit_idx;

                // Check capacity
                if absolute_bit >= self.bitset.capacity {
                    return None;
                }

                let is_set = (word >> self.bit_idx) & 1 != 0;
                self.bit_idx += 1;

                if is_set {
                    return Some(absolute_bit);
                }
            }

            self.word_idx += 1;
            self.bit_idx = 0;
        }
        None
    }
}

/// A 2D bit matrix for relation computation (e.g., FIRST sets, EFF).
///
/// Each row is a BitSet. This is used for transitive closure operations.
#[derive(Clone, PartialEq, Eq)]
pub struct BitMatrix {
    /// Number of rows.
    rows: usize,
    /// Number of columns (bits per row).
    cols: usize,
    /// Flattened data: rows * words_per_row words.
    data: Vec<u64>,
    /// Words per row.
    words_per_row: usize,
}

impl BitMatrix {
    /// Create a new zero-initialized bit matrix.
    pub fn new(rows: usize, cols: usize) -> Self {
        let words_per_row = (cols + BITS_PER_WORD - 1) / BITS_PER_WORD;
        Self {
            rows,
            cols,
            data: vec![0; rows * words_per_row],
            words_per_row,
        }
    }

    /// Get the number of rows.
    #[inline]
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Get the number of columns.
    #[inline]
    pub fn cols(&self) -> usize {
        self.cols
    }

    /// Set a bit at (row, col).
    #[inline]
    pub fn set(&mut self, row: usize, col: usize) {
        debug_assert!(row < self.rows && col < self.cols);
        let word_idx = row * self.words_per_row + col / BITS_PER_WORD;
        let bit_idx = col % BITS_PER_WORD;
        self.data[word_idx] |= 1u64 << bit_idx;
    }

    /// Get a bit at (row, col).
    #[inline]
    pub fn get(&self, row: usize, col: usize) -> bool {
        debug_assert!(row < self.rows && col < self.cols);
        let word_idx = row * self.words_per_row + col / BITS_PER_WORD;
        let bit_idx = col % BITS_PER_WORD;
        (self.data[word_idx] >> bit_idx) & 1 != 0
    }

    /// Get a row as a slice of words.
    pub fn row_slice(&self, row: usize) -> &[u64] {
        let start = row * self.words_per_row;
        &self.data[start..start + self.words_per_row]
    }

    /// Get a mutable row as a slice of words.
    pub fn row_slice_mut(&mut self, row: usize) -> &mut [u64] {
        let start = row * self.words_per_row;
        &mut self.data[start..start + self.words_per_row]
    }

    /// OR row `src` into row `dst` (dst |= src).
    pub fn or_rows(&mut self, dst: usize, src: usize) {
        let src_start = src * self.words_per_row;
        let dst_start = dst * self.words_per_row;
        for i in 0..self.words_per_row {
            self.data[dst_start + i] |= self.data[src_start + i];
        }
    }

    /// Compute reflexive transitive closure (Warshall's algorithm).
    ///
    /// This is equivalent to the C reflexive_transitive_closure function.
    pub fn reflexive_transitive_closure(&mut self) {
        self.transitive_closure();

        // Add reflexive edges (set diagonal)
        for i in 0..self.rows.min(self.cols) {
            self.set(i, i);
        }
    }

    /// Compute transitive closure (Warshall's algorithm).
    pub fn transitive_closure(&mut self) {
        for k in 0..self.rows {
            for i in 0..self.rows {
                if self.get(i, k) {
                    // row[i] |= row[k]
                    self.or_rows(i, k);
                }
            }
        }
    }

    /// Iterate over set bits in a row.
    pub fn row_iter(&self, row: usize) -> impl Iterator<Item = usize> + '_ {
        let start = row * self.words_per_row;
        let row_data = &self.data[start..start + self.words_per_row];
        let cols = self.cols;

        row_data
            .iter()
            .enumerate()
            .flat_map(move |(word_idx, &word)| {
                (0..BITS_PER_WORD).filter_map(move |bit_idx| {
                    let col = word_idx * BITS_PER_WORD + bit_idx;
                    if col < cols && (word >> bit_idx) & 1 != 0 {
                        Some(col)
                    } else {
                        None
                    }
                })
            })
    }
}

impl fmt::Debug for BitMatrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "BitMatrix {}x{} {{", self.rows, self.cols)?;
        for row in 0..self.rows {
            write!(f, "  [{}]: ", row)?;
            for col in self.row_iter(row) {
                write!(f, "{} ", col)?;
            }
            writeln!(f)?;
        }
        write!(f, "}}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bitset_basic() {
        let mut bs = BitSet::new(100);
        assert!(bs.is_empty());
        assert_eq!(bs.count(), 0);

        bs.insert(0);
        bs.insert(5);
        bs.insert(63);
        bs.insert(64);
        bs.insert(99);

        assert!(!bs.is_empty());
        assert_eq!(bs.count(), 5);
        assert!(bs.contains(0));
        assert!(bs.contains(5));
        assert!(bs.contains(63));
        assert!(bs.contains(64));
        assert!(bs.contains(99));
        assert!(!bs.contains(1));
        assert!(!bs.contains(98));

        bs.remove(5);
        assert!(!bs.contains(5));
        assert_eq!(bs.count(), 4);
    }

    #[test]
    fn test_bitset_iter() {
        let mut bs = BitSet::new(100);
        bs.insert(3);
        bs.insert(7);
        bs.insert(64);
        bs.insert(65);

        let bits: Vec<usize> = bs.iter().collect();
        assert_eq!(bits, vec![3, 7, 64, 65]);
    }

    #[test]
    fn test_bitset_union() {
        let mut a = BitSet::new(100);
        a.insert(1);
        a.insert(3);

        let mut b = BitSet::new(100);
        b.insert(2);
        b.insert(3);

        let changed = a.union_with(&b);
        assert!(changed);
        assert!(a.contains(1));
        assert!(a.contains(2));
        assert!(a.contains(3));

        // No change on second union
        let changed = a.union_with(&b);
        assert!(!changed);
    }

    #[test]
    fn test_bitset_intersect() {
        let mut a = BitSet::new(100);
        a.insert(1);
        a.insert(2);
        a.insert(3);

        let mut b = BitSet::new(100);
        b.insert(2);
        b.insert(3);
        b.insert(4);

        a.intersect_with(&b);
        assert!(!a.contains(1));
        assert!(a.contains(2));
        assert!(a.contains(3));
        assert!(!a.contains(4));
    }

    #[test]
    fn test_bitset_all_ones() {
        let bs = BitSet::all_ones(10);
        assert_eq!(bs.count(), 10);
        for i in 0..10 {
            assert!(bs.contains(i));
        }
    }

    #[test]
    fn test_bitset_from_iter() {
        let bs: BitSet = [1, 5, 10, 15].into_iter().collect();
        assert_eq!(bs.count(), 4);
        assert!(bs.contains(1));
        assert!(bs.contains(5));
        assert!(bs.contains(10));
        assert!(bs.contains(15));
    }

    #[test]
    fn test_bitmatrix_basic() {
        let mut m = BitMatrix::new(3, 3);
        m.set(0, 1);
        m.set(1, 2);

        assert!(m.get(0, 1));
        assert!(m.get(1, 2));
        assert!(!m.get(0, 0));
        assert!(!m.get(0, 2));
    }

    #[test]
    fn test_bitmatrix_transitive_closure() {
        // Test: 0->1, 1->2 should give 0->1, 0->2, 1->2
        let mut m = BitMatrix::new(3, 3);
        m.set(0, 1);
        m.set(1, 2);

        m.transitive_closure();

        assert!(m.get(0, 1));
        assert!(m.get(0, 2)); // transitive
        assert!(m.get(1, 2));
    }

    #[test]
    fn test_bitmatrix_reflexive_transitive_closure() {
        let mut m = BitMatrix::new(3, 3);
        m.set(0, 1);
        m.set(1, 2);

        m.reflexive_transitive_closure();

        // Reflexive
        assert!(m.get(0, 0));
        assert!(m.get(1, 1));
        assert!(m.get(2, 2));

        // Transitive
        assert!(m.get(0, 1));
        assert!(m.get(0, 2));
        assert!(m.get(1, 2));
    }

    #[test]
    fn test_bitmatrix_row_iter() {
        let mut m = BitMatrix::new(3, 100);
        m.set(1, 0);
        m.set(1, 50);
        m.set(1, 99);

        let cols: Vec<usize> = m.row_iter(1).collect();
        assert_eq!(cols, vec![0, 50, 99]);
    }
}
