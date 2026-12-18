use std::collections::BTreeSet;
use std::ops::Range;

#[cfg(feature = "threads")]
use rayon::prelude::*;

pub(crate) const SERIAL_LIMIT: usize = 20_000;
const CHUNK: usize = 4096;

/// Base pointer and length of one shared allocation for a colored scatter.
///
/// This carries no ownership or lifetime. Every dereference must keep the source
/// allocation alive and prevent aliased accesses and data races.
pub(crate) struct ColoredPtr<T>(*mut T, usize);

// SAFETY: Moving this pointer between jobs transfers no ownership. The unsafe
// dereference contract requires a live allocation and disjoint mutable access.
unsafe impl<T: Send> Send for ColoredPtr<T> {}
// SAFETY: Sharing the base pointer does not itself access `T`. Every unsafe
// dereference must enforce the same allocation and disjoint-access contract.
unsafe impl<T: Send> Sync for ColoredPtr<T> {}

impl<T> Copy for ColoredPtr<T> {}

impl<T> Clone for ColoredPtr<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> ColoredPtr<T> {
    pub(crate) fn from_slice(slice: &mut [T]) -> Self {
        Self(slice.as_mut_ptr(), slice.len())
    }

    /// Returns a pointer to element `index` of the source slice.
    ///
    /// Before dereferencing the result, the caller must keep the source allocation
    /// alive, uphold Rust's aliasing rules and prevent data races.
    ///
    /// # Panics
    /// If `index` is not less than the source slice length.
    #[inline(always)]
    pub(crate) fn add(self, index: usize) -> *mut T {
        assert!(index < self.1, "the scatter index is out of bounds");
        self.0.wrapping_add(index)
    }
}

thread_local! {
    static PHASES: std::cell::RefCell<Vec<(&'static str, std::time::Duration)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static COUNTS: std::cell::RefCell<Vec<(&'static str, u64)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    fn performance_now() -> f64;
}

/// Returns the time from a fixed start. Only differences of two values have a meaning.
pub fn now() -> std::time::Duration {
    #[cfg(target_arch = "wasm32")]
    return std::time::Duration::from_secs_f64(performance_now() / 1000.0);
    #[cfg(not(target_arch = "wasm32"))]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed()
    }
}

/// Adds the wall time of `f` to the named phase of the calling thread, and adds 1 to the
/// count of the phase.
pub fn phase<T>(name: &'static str, f: impl FnOnce() -> T) -> T {
    let started = now();
    let result = f();
    record(name, now().saturating_sub(started));
    result
}

pub fn record(name: &'static str, elapsed: std::time::Duration) {
    PHASES.with_borrow_mut(
        |phases| match phases.iter_mut().find(|(key, _)| *key == name) {
            Some((_, total)) => *total += elapsed,
            None => phases.push((name, elapsed)),
        },
    );
    count(name, 1);
}

/// Adds `n` to the named count of the calling thread.
pub fn count(name: &'static str, n: u64) {
    COUNTS.with_borrow_mut(
        |counts| match counts.iter_mut().find(|(key, _)| *key == name) {
            Some((_, total)) => *total += n,
            None => counts.push((name, n)),
        },
    );
}

/// Adds the wall time of the future `f` to the named phase of the calling thread.
pub async fn phase_async<T>(name: &'static str, f: impl Future<Output = T>) -> T {
    let started = now();
    let result = f.await;
    record(name, now().saturating_sub(started));
    result
}

/// Runs a future that does not wait. The CPU assembly and the native GPU readback do not wait.
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match Box::pin(future).as_mut().poll(&mut context) {
        std::task::Poll::Ready(value) => value,
        std::task::Poll::Pending => panic!("The future waits. Use the async call."),
    }
}

/// Returns and clears the phase times of the calling thread.
pub fn take_phases() -> Vec<(&'static str, std::time::Duration)> {
    PHASES.take()
}

/// Returns and clears the counts of the calling thread.
pub fn take_counts() -> Vec<(&'static str, u64)> {
    COUNTS.take()
}

/// Returns the number of worker threads, 1 in the serial build.
pub fn threads() -> usize {
    #[cfg(feature = "threads")]
    return rayon::current_num_threads();
    #[cfg(not(feature = "threads"))]
    1
}

/// Runs the chunks in parallel when there is more than one. Choose `chunk` by
/// the cost of one item.
pub fn for_chunks(len: usize, chunk: usize, f: impl Fn(Range<usize>) + Send + Sync) {
    assert!(chunk > 0);
    #[cfg(feature = "threads")]
    if len > chunk {
        let f = &f;
        (0..len.div_ceil(chunk)).into_par_iter().for_each(|index| {
            let start = index * chunk;
            f(start..(start + chunk).min(len));
        });
        return;
    }
    for start in (0..len).step_by(chunk) {
        f(start..(start + chunk).min(len));
    }
}

pub fn for_chunks_mut<T: Send>(
    data: &mut [T],
    chunk: usize,
    f: impl Fn(usize, &mut [T]) + Send + Sync,
) {
    assert!(chunk > 0);
    #[cfg(feature = "threads")]
    if data.len() > chunk {
        data.par_chunks_mut(chunk)
            .enumerate()
            .for_each(|(index, data)| f(index * chunk, data));
        return;
    }
    for (index, data) in data.chunks_mut(chunk).enumerate() {
        f(index * chunk, data);
    }
}

pub fn for_chunks_mut2<T: Send>(
    first: &mut [T],
    second: &mut [T],
    chunk: usize,
    f: impl Fn(usize, &mut [T], &mut [T]) + Send + Sync,
) {
    assert_eq!(first.len(), second.len());
    assert!(chunk > 0);
    #[cfg(feature = "threads")]
    if first.len() > chunk {
        first
            .par_chunks_mut(chunk)
            .zip(second.par_chunks_mut(chunk))
            .enumerate()
            .for_each(|(index, (first, second))| f(index * chunk, first, second));
        return;
    }
    for (index, (first, second)) in first
        .chunks_mut(chunk)
        .zip(second.chunks_mut(chunk))
        .enumerate()
    {
        f(index * chunk, first, second);
    }
}

pub fn map_reduce<T, M, R>(len: usize, chunk: usize, map: M, reduce: R) -> Option<T>
where
    T: Send,
    M: Fn(Range<usize>) -> T + Send + Sync,
    R: Fn(T, T) -> T,
{
    if len == 0 {
        return None;
    }
    assert!(chunk > 0);
    #[cfg(feature = "threads")]
    if len > chunk {
        let map = &map;
        return (0..len.div_ceil(chunk))
            .into_par_iter()
            .map(|index| {
                let start = index * chunk;
                map(start..(start + chunk).min(len))
            })
            .collect::<Vec<_>>()
            .into_iter()
            .reduce(reduce);
    }
    (0..len)
        .step_by(chunk)
        .map(|start| map(start..(start + chunk).min(len)))
        .reduce(reduce)
}

pub fn color_elements<C: AsRef<[u32]>>(cells: &[C]) -> Vec<Vec<u32>> {
    let mut color_nodes: Vec<BTreeSet<u32>> = Vec::new();
    let mut colors: Vec<Vec<u32>> = Vec::new();
    for (index, cell) in cells.iter().enumerate() {
        let nodes = cell.as_ref();
        let color = color_nodes
            .iter()
            .position(|used| nodes.iter().all(|node| !used.contains(node)))
            .unwrap_or_else(|| {
                color_nodes.push(BTreeSet::new());
                colors.push(Vec::new());
                colors.len() - 1
            });
        color_nodes[color].extend(nodes.iter().copied());
        colors[color].push(index as u32);
    }
    colors
}

pub fn scatter_colored(colors: &[Vec<u32>], f: impl Fn(u32) + Send + Sync) {
    for color in colors {
        for_chunks(color.len(), CHUNK, |range| {
            for &index in &color[range] {
                f(index);
            }
        });
    }
}

pub fn scatter_colored_with_chunk(
    colors: &[Vec<u32>],
    chunk: usize,
    f: impl Fn(u32) + Send + Sync,
) {
    for color in colors {
        #[cfg(feature = "threads")]
        color.par_chunks(chunk).for_each(|chunk| {
            for &index in chunk {
                f(index);
            }
        });
        #[cfg(not(feature = "threads"))]
        for chunk in color.chunks(chunk) {
            for &index in chunk {
                f(index);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Vec<f64> {
        let mut state = 7_u64;
        (0..1_000_000)
            .map(|index| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state as f64 / u64::MAX as f64 - 0.5) * (index % 7 + 1) as f64
            })
            .collect()
    }

    fn map(values: &[f64]) -> Option<f64> {
        map_reduce(
            values.len(),
            4096,
            |range| values[range].iter().copied().sum(),
            |a, b| a + b,
        )
    }

    #[test]
    fn ordered_reduce_is_identical_with_one_and_eight_threads() {
        let values = values();
        #[cfg(feature = "threads")]
        {
            let one = rayon::ThreadPoolBuilder::new()
                .num_threads(1)
                .build()
                .unwrap();
            let eight = rayon::ThreadPoolBuilder::new()
                .num_threads(8)
                .build()
                .unwrap();
            assert_eq!(one.install(|| map(&values)), eight.install(|| map(&values)));
        }
        #[cfg(not(feature = "threads"))]
        {
            let expected = values
                .chunks(4096)
                .map(|chunk| chunk.iter().copied().sum::<f64>())
                .reduce(|a, b| a + b);
            assert_eq!(map(&values), expected);
        }
    }

    fn mutable_chunks(len: usize) -> (Vec<f64>, Vec<f64>) {
        let mut first = vec![-1.0; len];
        let mut second = vec![-1.0; len];
        for_chunks_mut(&mut first, 4096, |start, values| {
            assert_eq!(values.len(), (len - start).min(4096));
            for (local, value) in values.iter_mut().enumerate() {
                *value = (start + local) as f64 + 0.25;
            }
        });
        for_chunks_mut2(&mut first, &mut second, 4096, |start, first, second| {
            assert_eq!(first.len(), second.len());
            assert_eq!(first.len(), (len - start).min(4096));
            for local in 0..first.len() {
                second[local] = first[local] + (start + 1) as f64;
                first[local] *= 2.0;
            }
        });
        (first, second)
    }

    #[test]
    fn mutable_chunks_are_identical_with_correct_starts() {
        let len = SERIAL_LIMIT + 17;
        let expected: (Vec<f64>, Vec<f64>) = (0..len)
            .map(|index| {
                let first = index as f64 + 0.25;
                let start = index / 4096 * 4096;
                (2.0 * first, first + (start + 1) as f64)
            })
            .unzip();
        #[cfg(feature = "threads")]
        {
            let run = |threads| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .unwrap()
                    .install(|| mutable_chunks(len))
            };
            let one = run(1);
            assert_eq!(one, expected);
            assert_eq!(one, run(8));
        }
        #[cfg(not(feature = "threads"))]
        assert_eq!(mutable_chunks(len), expected);
    }

    #[test]
    fn colors_do_not_share_nodes() {
        let cells = [
            [0, 1, 2, 3],
            [4, 5, 6, 7],
            [0, 4, 8, 9],
            [1, 5, 10, 11],
            [12, 13, 14, 15],
        ];
        let colors = color_elements(&cells);
        let mut seen = vec![false; cells.len()];
        for color in &colors {
            let mut nodes = BTreeSet::new();
            for &index in color {
                assert!(!seen[index as usize]);
                seen[index as usize] = true;
                for node in cells[index as usize] {
                    assert!(nodes.insert(node));
                }
            }
        }
        assert!(seen.into_iter().all(|seen| seen));
    }

    #[test]
    #[should_panic(expected = "the scatter index is out of bounds")]
    fn colored_pointer_refuses_an_index_past_the_slice() {
        let mut values = [0.0; 4];
        ColoredPtr::from_slice(&mut values).add(4);
    }
}
