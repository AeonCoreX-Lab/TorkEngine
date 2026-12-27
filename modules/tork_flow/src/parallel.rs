//! Slab-parallel execution for the grid kernels.
//!
//! Every kernel in this crate (buoyancy, vorticity confinement,
//! semi-Lagrangian advection, the Jacobi pressure solve,
//! dissipation) computes each output cell from the *previous*
//! field only — Jacobi iteration in particular reads exclusively
//! the old iterate, unlike lexicographic Gauss-Seidel — so output
//! cells are mutually independent and the grid can be split into
//! contiguous z-slabs, one per scoped thread, with no locks and
//! no change to the arithmetic. Each cell's floating-point
//! operations happen in exactly the serial order regardless of
//! which thread runs it, so results are **bitwise identical for
//! any thread count** (asserted in the tests). Reductions whose
//! summation order would change (`stats`, `mean_abs_divergence`)
//! deliberately stay serial.
//!
//! Threads are spawned per kernel via `std::thread::scope` (no
//! external crates, no persistent pool to keep alive in the grid).
//! Spawn cost is amortised by only parallelising above
//! [`PARALLEL_MIN_CELLS`]; below that, or with one thread, the
//! closure runs inline on the calling thread.

/// Below this many cells the serial path is used even when more
/// threads are configured: a Jacobi sweep over a small grid costs
/// less than spawning threads for it (30 sweeps per step).
pub(crate) const PARALLEL_MIN_CELLS: usize = 32768;

/// Hard cap on worker threads however the setting is configured.
pub(crate) const MAX_THREADS: usize = 64;

/// Split `nz` z-planes into at most `threads` contiguous,
/// near-equal ranges `(z_start, z_end)`.
pub(crate) fn slab_ranges(nz: usize, threads: usize) -> Vec<(usize, usize)> {
    let threads = threads.max(1).min(nz.max(1));
    let base = nz / threads;
    let rem = nz % threads;
    let mut ranges = Vec::with_capacity(threads);
    let mut start = 0;
    for t in 0..threads {
        let len = base + usize::from(t < rem);
        ranges.push((start, start + len));
        start += len;
    }
    ranges
}

fn split_slabs<T>(out: &mut [T], nz: usize, threads: usize) -> Vec<(usize, &mut [T])> {
    let slab = out.len() / nz.max(1);
    let mut chunks = Vec::new();
    let mut rest = out;
    for (z0, z1) in slab_ranges(nz, threads) {
        let (head, tail) = rest.split_at_mut((z1 - z0) * slab);
        chunks.push((z0, head));
        rest = tail;
    }
    chunks
}

/// Run `f(z_start, chunk)` over z-slab chunks of `out` in
/// parallel. `out.len()` must be a multiple of `nz`.
pub(crate) fn run_slabs<T, F>(out: &mut [T], nz: usize, threads: usize, f: F)
where
    T: Send,
    F: Fn(usize, &mut [T]) + Sync,
{
    let chunks = split_slabs(out, nz, threads);
    if chunks.len() <= 1 {
        for (z0, chunk) in chunks {
            f(z0, chunk);
        }
        return;
    }
    std::thread::scope(|scope| {
        let mut iter = chunks.into_iter();
        let (z0, first) = iter.next().expect("at least two chunks");
        for (z0, chunk) in iter {
            let f = &f;
            scope.spawn(move || f(z0, chunk));
        }
        f(z0, first);
    });
}

/// Two output fields slabbed in lockstep (same z ranges).
pub(crate) fn run_slabs2<A, B, F>(a: &mut [A], b: &mut [B], nz: usize, threads: usize, f: F)
where
    A: Send,
    B: Send,
    F: Fn(usize, &mut [A], &mut [B]) + Sync,
{
    let chunks_a = split_slabs(a, nz, threads);
    let chunks_b = split_slabs(b, nz, threads);
    if chunks_a.len() <= 1 {
        for ((z0, ca), (_, cb)) in chunks_a.into_iter().zip(chunks_b) {
            f(z0, ca, cb);
        }
        return;
    }
    std::thread::scope(|scope| {
        let mut iter = chunks_a.into_iter().zip(chunks_b);
        let ((z0, first_a), (_, first_b)) = iter.next().expect("at least two chunks");
        for ((z0, ca), (_, cb)) in iter {
            let f = &f;
            scope.spawn(move || f(z0, ca, cb));
        }
        f(z0, first_a, first_b);
    });
}

/// Three output fields slabbed in lockstep (same z ranges).
pub(crate) fn run_slabs3<A, B, C, F>(
    a: &mut [A],
    b: &mut [B],
    c: &mut [C],
    nz: usize,
    threads: usize,
    f: F,
) where
    A: Send,
    B: Send,
    C: Send,
    F: Fn(usize, &mut [A], &mut [B], &mut [C]) + Sync,
{
    let chunks_a = split_slabs(a, nz, threads);
    let chunks_b = split_slabs(b, nz, threads);
    let chunks_c = split_slabs(c, nz, threads);
    if chunks_a.len() <= 1 {
        for (((z0, ca), (_, cb)), (_, cc)) in
            chunks_a.into_iter().zip(chunks_b).zip(chunks_c)
        {
            f(z0, ca, cb, cc);
        }
        return;
    }
    std::thread::scope(|scope| {
        let mut iter = chunks_a.into_iter().zip(chunks_b).zip(chunks_c);
        let (((z0, first_a), (_, first_b)), (_, first_c)) =
            iter.next().expect("at least two chunks");
        for (((z0, ca), (_, cb)), (_, cc)) in iter {
            let f = &f;
            scope.spawn(move || f(z0, ca, cb, cc));
        }
        f(z0, first_a, first_b, first_c);
    });
}
