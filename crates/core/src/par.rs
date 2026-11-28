use std::collections::BTreeSet;
use std::ops::Range;

#[cfg(feature = "threads")]
use rayon::prelude::*;

#[cfg(feature = "threads")]
const SERIAL_LIMIT: usize = 20_000;
const CHUNK: usize = 4096;

pub fn for_chunks(len: usize, chunk: usize, f: impl Fn(Range<usize>) + Send + Sync) {
    assert!(chunk > 0);
    #[cfg(feature = "threads")]
    if len >= SERIAL_LIMIT {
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
    if len >= SERIAL_LIMIT {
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
}
