//! Sparse symmetric positive-definite solver: a minimum-degree ordering and
//! a right-looking Cholesky factorisation `P A Pᵀ = L Lᵀ`.
//!
//! The matrix is stored by columns of its lower triangle. Fill-in appears
//! naturally as the factorisation updates the trailing columns, so no
//! separate symbolic step is needed; the ordering keeps the fill small.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A symmetric matrix under construction. Only the lower triangle is kept.
#[derive(Debug, Clone)]
pub struct SymMatrix {
    n: usize,
    cols: Vec<BTreeMap<usize, f64>>,
}

impl SymMatrix {
    pub fn new(n: usize) -> Self {
        SymMatrix {
            n,
            cols: vec![BTreeMap::new(); n],
        }
    }

    pub fn size(&self) -> usize {
        self.n
    }

    /// Adds `v` to entry (i, j) and, by symmetry, entry (j, i).
    pub fn add(&mut self, i: usize, j: usize, v: f64) {
        let (hi, lo) = if i >= j { (i, j) } else { (j, i) };
        *self.cols[lo].entry(hi).or_insert(0.0) += v;
    }

    /// Entry (i, j), zero if absent.
    pub fn get(&self, i: usize, j: usize) -> f64 {
        let (hi, lo) = if i >= j { (i, j) } else { (j, i) };
        self.cols[lo].get(&hi).copied().unwrap_or(0.0)
    }

    /// Computes `A x`.
    pub fn mul_vec(&self, x: &[f64]) -> Vec<f64> {
        let mut y = vec![0.0; self.n];
        for (j, col) in self.cols.iter().enumerate() {
            for (&i, &v) in col {
                y[i] += v * x[j];
                if i != j {
                    y[j] += v * x[i];
                }
            }
        }
        y
    }

    /// Greedy minimum-degree ordering: repeatedly eliminate the node with
    /// the fewest neighbours and join its neighbours into a clique.
    /// Returns `perm` where `perm[k]` is the original index eliminated k-th.
    pub fn minimum_degree_order(&self) -> Vec<usize> {
        let mut adj: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); self.n];
        for (j, col) in self.cols.iter().enumerate() {
            for &i in col.keys() {
                if i != j {
                    adj[i].insert(j);
                    adj[j].insert(i);
                }
            }
        }
        let mut queue: BTreeSet<(usize, usize)> =
            adj.iter().enumerate().map(|(v, a)| (a.len(), v)).collect();
        let mut perm = Vec::with_capacity(self.n);
        while let Some(&(deg, v)) = queue.iter().next() {
            queue.remove(&(deg, v));
            perm.push(v);
            let nbrs: Vec<usize> = adj[v].iter().copied().collect();
            for &u in &nbrs {
                queue.remove(&(adj[u].len(), u));
                adj[u].remove(&v);
            }
            for (a, &u) in nbrs.iter().enumerate() {
                for &w in &nbrs[a + 1..] {
                    adj[u].insert(w);
                    adj[w].insert(u);
                }
            }
            for &u in &nbrs {
                queue.insert((adj[u].len(), u));
            }
            adj[v].clear();
        }
        perm
    }

    /// Factorises with the minimum-degree ordering.
    pub fn factorize(&self) -> Result<Cholesky, NotPositiveDefinite> {
        self.factorize_with(self.minimum_degree_order())
    }

    /// Factorises with a given elimination order (`perm[k]` = original index).
    pub fn factorize_with(&self, perm: Vec<usize>) -> Result<Cholesky, NotPositiveDefinite> {
        let n = self.n;
        let mut inv = vec![0; n];
        for (k, &v) in perm.iter().enumerate() {
            inv[v] = k;
        }
        let mut work: Vec<BTreeMap<usize, f64>> = vec![BTreeMap::new(); n];
        for (j, col) in self.cols.iter().enumerate() {
            for (&i, &v) in col {
                let (a, b) = (inv[i], inv[j]);
                let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
                *work[lo].entry(hi).or_insert(0.0) += v;
            }
        }
        let mut diag = vec![0.0; n];
        let mut cols: Vec<Vec<(usize, f64)>> = Vec::with_capacity(n);
        for k in 0..n {
            let col = std::mem::take(&mut work[k]);
            let d = col.get(&k).copied().unwrap_or(0.0);
            if d.is_nan() || d <= 0.0 || d < 1e-300 {
                return Err(NotPositiveDefinite {
                    index: perm[k],
                    pivot: d,
                });
            }
            let ld = d.sqrt();
            diag[k] = ld;
            let below: Vec<(usize, f64)> = col
                .iter()
                .filter(|(&i, _)| i > k)
                .map(|(&i, &v)| (i, v / ld))
                .collect();
            for (a, &(j, lj)) in below.iter().enumerate() {
                for &(i, li) in &below[a..] {
                    *work[j].entry(i).or_insert(0.0) -= li * lj;
                }
            }
            cols.push(below);
        }
        Ok(Cholesky {
            perm,
            inv,
            diag,
            cols,
        })
    }
}

/// Raised when a pivot is zero or negative.
#[derive(Debug, Clone, PartialEq)]
pub struct NotPositiveDefinite {
    /// Original index of the offending row.
    pub index: usize,
    pub pivot: f64,
}

impl fmt::Display for NotPositiveDefinite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "matrix is not positive definite at row {} (pivot {:e})",
            self.index, self.pivot
        )
    }
}

impl std::error::Error for NotPositiveDefinite {}

/// A computed factorisation, ready to solve for any right-hand side.
#[derive(Debug, Clone)]
pub struct Cholesky {
    perm: Vec<usize>,
    inv: Vec<usize>,
    diag: Vec<f64>,
    cols: Vec<Vec<(usize, f64)>>,
}

impl Cholesky {
    /// Non-zeros in L, including the diagonal.
    pub fn nnz(&self) -> usize {
        self.cols.iter().map(Vec::len).sum::<usize>() + self.diag.len()
    }

    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        let n = self.diag.len();
        let mut y: Vec<f64> = (0..n).map(|k| b[self.perm[k]]).collect();
        for k in 0..n {
            y[k] /= self.diag[k];
            let yk = y[k];
            for &(i, l) in &self.cols[k] {
                y[i] -= l * yk;
            }
        }
        for k in (0..n).rev() {
            let mut s = y[k];
            for &(i, l) in &self.cols[k] {
                s -= l * y[i];
            }
            y[k] = s / self.diag[k];
        }
        (0..n).map(|v| y[self.inv[v]]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn residual(a: &SymMatrix, x: &[f64], b: &[f64]) -> f64 {
        a.mul_vec(x)
            .iter()
            .zip(b)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f64::max)
    }

    /// 2-D grid Laplacian plus a diagonal shift, nx by ny.
    fn grid(nx: usize, ny: usize) -> SymMatrix {
        let mut a = SymMatrix::new(nx * ny);
        for y in 0..ny {
            for x in 0..nx {
                let i = y * nx + x;
                a.add(i, i, 0.1);
                if x + 1 < nx {
                    a.add(i, i + 1, -1.0);
                    a.add(i, i, 1.0);
                    a.add(i + 1, i + 1, 1.0);
                }
                if y + 1 < ny {
                    a.add(i, i + nx, -1.0);
                    a.add(i, i, 1.0);
                    a.add(i + nx, i + nx, 1.0);
                }
            }
        }
        a
    }

    #[test]
    fn solves_a_small_dense_system_by_hand() {
        // [4 2; 2 3] x = [10; 8] has x = [1.75, 1.5].
        let mut a = SymMatrix::new(2);
        a.add(0, 0, 4.0);
        a.add(1, 0, 2.0);
        a.add(1, 1, 3.0);
        let x = a.factorize().unwrap().solve(&[10.0, 8.0]);
        assert!((x[0] - 1.75).abs() < 1e-12 && (x[1] - 1.5).abs() < 1e-12);
    }

    #[test]
    fn solves_a_grid_with_small_residual() {
        let a = grid(20, 15);
        let b: Vec<f64> = (0..300).map(|i| (i as f64 * 0.37).sin()).collect();
        let x = a.factorize().unwrap().solve(&b);
        assert!(residual(&a, &x, &b) < 1e-10);
    }

    #[test]
    fn ordering_cuts_fill_on_a_grid() {
        let a = grid(25, 25);
        let natural = a.factorize_with((0..625).collect()).unwrap().nnz();
        let ordered = a.factorize().unwrap().nnz();
        assert!(ordered < natural, "{ordered} vs {natural}");
    }

    #[test]
    fn any_order_gives_the_same_answer() {
        let a = grid(6, 5);
        let b: Vec<f64> = (0..30).map(|i| i as f64).collect();
        let x1 = a.factorize().unwrap().solve(&b);
        let rev: Vec<usize> = (0..30).rev().collect();
        let x2 = a.factorize_with(rev).unwrap().solve(&b);
        for (p, q) in x1.iter().zip(&x2) {
            assert!((p - q).abs() < 1e-9);
        }
    }

    #[test]
    fn rejects_a_matrix_that_is_not_positive_definite() {
        let mut a = SymMatrix::new(2);
        a.add(0, 0, 1.0);
        a.add(1, 0, 2.0);
        a.add(1, 1, 1.0);
        assert!(a.factorize().is_err());
    }
}
