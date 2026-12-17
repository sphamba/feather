use std::collections::BTreeSet;

use crate::fem::elastic::{Layered, core_material, part_d};
use crate::fem::element::tet10_stiffness;
use crate::fem::prism::penta15_stiffness;
use crate::fem::pyramid::pyra13_stiffness;
use crate::mesh::Point;
use crate::par::{
    ColoredPtr, SERIAL_LIMIT, color_elements, for_chunks_mut, scatter_colored,
    scatter_colored_with_chunk,
};

type D = [[f64; 6]; 6];

pub struct BsrMatrix {
    pub row_offsets: Vec<usize>,
    pub columns: Vec<usize>,
    pub values: Vec<[[f64; 3]; 3]>,
    pub n: usize,
}

impl BsrMatrix {
    pub fn assemble(nodes: &[Point], tets: &[[u32; 10]], d: &[[f64; 6]; 6]) -> Self {
        assemble(nodes, tets, d)
    }

    pub fn pattern<const N: usize>(n: usize, cells: &[[u32; N]]) -> Self {
        Self::mixed_pattern(n, cells, &[] as &[[u32; 0]], &[] as &[[u32; 0]])
    }

    pub fn mixed_pattern<const A: usize, const B: usize, const C: usize>(
        n: usize,
        first: &[[u32; A]],
        second: &[[u32; B]],
        third: &[[u32; C]],
    ) -> Self {
        let mut adjacency = vec![BTreeSet::new(); n];
        for cell in first
            .iter()
            .map(|cell| cell.as_slice())
            .chain(second.iter().map(|cell| cell.as_slice()))
            .chain(third.iter().map(|cell| cell.as_slice()))
        {
            for &row in cell {
                adjacency[row as usize].extend(cell.iter().map(|&column| column as usize));
            }
        }

        let mut row_offsets = Vec::with_capacity(n + 1);
        let mut columns = Vec::new();
        row_offsets.push(0);
        for row in adjacency {
            columns.extend(row);
            row_offsets.push(columns.len());
        }
        let block_count = row_offsets
            .last()
            .copied()
            .expect("the row offsets start with 0");
        Self {
            row_offsets,
            columns,
            values: vec![[[0.0; 3]; 3]; block_count],
            n,
        }
    }

    pub fn n_nodes(&self) -> usize {
        self.n
    }

    pub fn block(&self, row: usize, column: usize) -> Option<&[[f64; 3]; 3]> {
        let start = self.row_offsets[row];
        let end = self.row_offsets[row + 1];
        let offset = self.columns[start..end].binary_search(&column).ok()?;
        Some(&self.values[start + offset])
    }

    pub fn mat_vec(&self, x: &[f64]) -> Vec<f64> {
        let mut y = vec![0.0; 3 * self.n];
        self.mat_vec_into(x, &mut y);
        y
    }

    pub fn mat_vec_into(&self, x: &[f64], y: &mut [f64]) {
        assert_eq!(x.len(), 3 * self.n);
        assert_eq!(y.len(), 3 * self.n);
        let mat_vec_rows = |start: usize, values: &mut [f64]| {
            let rows = start / 3..(start + values.len()) / 3;
            for (row, y) in rows.zip(values.chunks_mut(3)) {
                y.copy_from_slice(&if crate::simd::SPMV {
                    self.row_lanes(row, x)
                } else {
                    self.row(row, x)
                });
            }
        };
        for_chunks_mut(y, 192, mat_vec_rows);
    }

    fn row(&self, row: usize, x: &[f64]) -> [f64; 3] {
        let mut y = [0.0; 3];
        for block in self.row_offsets[row]..self.row_offsets[row + 1] {
            let column = self.columns[block];
            let k = &self.values[block];
            for i in 0..3 {
                for j in 0..3 {
                    y[i] += k[i][j] * x[3 * column + j];
                }
            }
        }
        y
    }

    /// Each row of a block is a two-lane product for columns 0 and 1 and a scalar product for
    /// column 2.
    fn row_lanes(&self, row: usize, x: &[f64]) -> [f64; 3] {
        use crate::simd::F64x2;
        let mut pairs = [F64x2::splat(0.0); 3];
        let mut last = [0.0; 3];
        for block in self.row_offsets[row]..self.row_offsets[row + 1] {
            let column = 3 * self.columns[block];
            let x = &x[column..column + 3];
            let x_pair = F64x2::load(x.first_chunk().expect("a node has 3 values"));
            for ((pair, last), k) in pairs.iter_mut().zip(&mut last).zip(&self.values[block]) {
                *pair = *pair
                    + F64x2::load(k.first_chunk().expect("a block row has 3 values")) * x_pair;
                *last += k[2] * x[2];
            }
        }
        std::array::from_fn(|i| pairs[i].sum() + last[i])
    }
}

/// # Safety
/// `values` must be the value slice of the pattern `row_offsets` and `columns`. That
/// slice must remain alive and otherwise unaccessed during concurrent calls. Cells in
/// concurrent calls must have no shared nodes.
unsafe fn add_element_unchecked(
    row_offsets: &[usize],
    columns: &[usize],
    values: ColoredPtr<[[f64; 3]; 3]>,
    cell: &[u32],
    stiffness: impl Fn(usize, usize) -> f64,
) {
    for (local_row, &row) in cell.iter().enumerate() {
        let row = row as usize;
        let start = row_offsets[row];
        let end = row_offsets[row + 1];
        for (local_column, &column) in cell.iter().enumerate() {
            let column = column as usize;
            let offset = start
                + columns[start..end]
                    .binary_search(&column)
                    .expect("the matrix pattern has each cell node pair");
            // SAFETY: `add` checks the bounds. Concurrent cells have no shared nodes, thus
            // they write disjoint blocks. The caller keeps the slice alive.
            let block = unsafe { &mut *values.add(offset) };
            for (i, block_row) in block.iter_mut().enumerate() {
                for (j, value) in block_row.iter_mut().enumerate() {
                    *value += stiffness(3 * local_row + i, 3 * local_column + j);
                }
            }
        }
    }
}

pub(crate) fn add_element_serial(
    matrix: &mut BsrMatrix,
    cell: &[u32],
    stiffness: impl Fn(usize, usize) -> f64,
) {
    for (local_row, &row) in cell.iter().enumerate() {
        let row = row as usize;
        let start = matrix.row_offsets[row];
        let end = matrix.row_offsets[row + 1];
        for (local_column, &column) in cell.iter().enumerate() {
            let column = column as usize;
            let offset = start
                + matrix.columns[start..end]
                    .binary_search(&column)
                    .expect("the matrix pattern has each cell node pair");
            for (i, row) in matrix.values[offset].iter_mut().enumerate() {
                for (j, value) in row.iter_mut().enumerate() {
                    *value += stiffness(3 * local_row + i, 3 * local_column + j);
                }
            }
        }
    }
}

pub(crate) fn add_elements<C>(
    matrix: &mut BsrMatrix,
    cells: &[C],
    stiffness: impl Fn(usize, usize, usize) -> f64 + Sync,
) where
    C: AsRef<[u32]> + Sync,
{
    if cells.len() < SERIAL_LIMIT {
        for (index, cell) in cells.iter().enumerate() {
            add_element_serial(matrix, cell.as_ref(), |row, column| {
                stiffness(index, row, column)
            });
        }
        return;
    }

    let row_offsets = &matrix.row_offsets;
    let columns = &matrix.columns;
    let values = ColoredPtr::from_slice(&mut matrix.values);
    scatter_colored(&color_elements(cells), |index| {
        let index = index as usize;
        let cell = cells[index].as_ref();
        // SAFETY: The matrix value allocation remains borrowed for the whole scatter.
        // A color has no shared nodes, and `scatter_colored` runs colors serially.
        unsafe {
            add_element_unchecked(row_offsets, columns, values, cell, |row, column| {
                stiffness(index, row, column)
            });
        }
    });
}

pub(crate) fn add_computed_elements<const N: usize, C>(
    matrix: &mut BsrMatrix,
    cells: &[C],
    compute_stiffness: impl Fn(usize) -> [[f64; N]; N] + Sync,
) where
    C: AsRef<[u32]> + Sync,
{
    if cells.len() < SERIAL_LIMIT {
        for (index, cell) in cells.iter().enumerate() {
            let stiffness = compute_stiffness(index);
            add_element_serial(matrix, cell.as_ref(), |row, column| stiffness[row][column]);
        }
        return;
    }

    let row_offsets = &matrix.row_offsets;
    let columns = &matrix.columns;
    let values = ColoredPtr::from_slice(&mut matrix.values);
    scatter_colored_with_chunk(&color_elements(cells), 32, |index| {
        let index = index as usize;
        let cell = cells[index].as_ref();
        let stiffness = compute_stiffness(index);
        // SAFETY: The matrix value allocation remains borrowed for the whole scatter.
        // A color has no shared nodes, and `scatter_colored_with_chunk` runs colors serially.
        unsafe {
            add_element_unchecked(row_offsets, columns, values, cell, |row, column| {
                stiffness[row][column]
            });
        }
    });
}

pub fn assemble(nodes: &[Point], tets: &[[u32; 10]], d: &D) -> BsrMatrix {
    let mut matrix = BsrMatrix::pattern(nodes.len(), tets);
    add_computed_elements(&mut matrix, tets, |index| {
        let positions = tets[index].map(|node| nodes[node as usize]);
        tet10_stiffness(&positions, d)
    });
    matrix
}

#[allow(clippy::too_many_arguments)]
pub fn assemble_mixed(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    raw_cells: &[bool],
    infill: f64,
    material: [f64; 4],
    layered: Option<Layered>,
) -> BsrMatrix {
    let raw = part_d(material[0], material[1], layered);
    let core = core_material(material[0], material[1], infill, material[3], layered);
    let d = |cell: usize| {
        if super::is_raw(raw_cells, cell) {
            &raw
        } else {
            &core
        }
    };
    let mut matrix = BsrMatrix::mixed_pattern(nodes.len(), tets, prisms, pyramids);
    add_computed_elements(&mut matrix, tets, |index| {
        let positions = tets[index].map(|node| nodes[node as usize]);
        tet10_stiffness(&positions, d(index))
    });
    add_computed_elements(&mut matrix, prisms, |index| {
        let positions = prisms[index].map(|node| nodes[node as usize]);
        penta15_stiffness(&positions, d(tets.len() + index))
    });
    add_computed_elements(&mut matrix, pyramids, |index| {
        let positions = pyramids[index].map(|node| nodes[node as usize]);
        pyra13_stiffness(&positions, d(tets.len() + prisms.len() + index))
    });
    matrix
}

/// The stiffness matrix of the cells with the material `d` times `factors[cell]` (tetrahedra, then
/// prisms, then pyramids).
pub fn assemble_scaled(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    d: &D,
    factors: &[f64],
) -> BsrMatrix {
    fn scaled<const N: usize>(mut stiffness: [[f64; N]; N], factor: f64) -> [[f64; N]; N] {
        stiffness
            .iter_mut()
            .flatten()
            .for_each(|value| *value *= factor);
        stiffness
    }
    let mut matrix = BsrMatrix::mixed_pattern(nodes.len(), tets, prisms, pyramids);
    add_computed_elements(&mut matrix, tets, |index| {
        let positions = tets[index].map(|node| nodes[node as usize]);
        scaled(tet10_stiffness(&positions, d), factors[index])
    });
    add_computed_elements(&mut matrix, prisms, |index| {
        let positions = prisms[index].map(|node| nodes[node as usize]);
        scaled(
            penta15_stiffness(&positions, d),
            factors[tets.len() + index],
        )
    });
    add_computed_elements(&mut matrix, pyramids, |index| {
        let positions = pyramids[index].map(|node| nodes[node as usize]);
        scaled(
            pyra13_stiffness(&positions, d),
            factors[tets.len() + prisms.len() + index],
        )
    });
    matrix
}

/// The strain energy `½ uᵀ K u` of each cell with the material `d` (tetrahedra, then prisms, then
/// pyramids).
pub fn cell_energies(
    nodes: &[Point],
    tets: &[[u32; 10]],
    prisms: &[[u32; 15]],
    pyramids: &[[u32; 13]],
    d: &D,
    u: &[f64],
) -> Vec<f64> {
    fn energy<const N: usize>(stiffness: &[[f64; N]; N], cell: &[u32], u: &[f64]) -> f64 {
        let values: Vec<f64> = cell
            .iter()
            .flat_map(|&node| &u[3 * node as usize..3 * node as usize + 3])
            .copied()
            .collect();
        0.5 * stiffness
            .iter()
            .zip(&values)
            .map(|(row, a)| a * row.iter().zip(&values).map(|(k, b)| k * b).sum::<f64>())
            .sum::<f64>()
    }
    let mut energies = vec![0.0; tets.len() + prisms.len() + pyramids.len()];
    crate::par::for_chunks_mut(&mut energies, 64, |start, chunk| {
        for (offset, value) in chunk.iter_mut().enumerate() {
            let cell = start + offset;
            *value = if let Some(tet) = tets.get(cell) {
                energy(&tet10_stiffness(&tet.map(|n| nodes[n as usize]), d), tet, u)
            } else if let Some(prism) = prisms.get(cell - tets.len()) {
                energy(
                    &penta15_stiffness(&prism.map(|n| nodes[n as usize]), d),
                    prism,
                    u,
                )
            } else {
                let pyramid = &pyramids[cell - tets.len() - prisms.len()];
                energy(
                    &pyra13_stiffness(&pyramid.map(|n| nodes[n as usize]), d),
                    pyramid,
                    u,
                )
            };
        }
    });
    energies
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::elastic::isotropic_d;

    fn one_tet() -> (Vec<Point>, [[u32; 10]; 1]) {
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.5, 0.0, 0.0],
            [0.5, 0.5, 0.0],
            [0.0, 0.5, 0.0],
            [0.0, 0.0, 0.5],
            [0.5, 0.0, 0.5],
            [0.0, 0.5, 0.5],
        ];
        (nodes, [[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]])
    }

    #[test]
    fn mat_vec_into_matches_mat_vec() {
        let (nodes, tets) = one_tet();
        let matrix = assemble(&nodes, &tets, &isotropic_d(2000.0, 0.3));
        let x: Vec<f64> = (0..30).map(|i| i as f64 / 7.0 - 2.0).collect();
        let expected = matrix.mat_vec(&x);
        let mut actual = vec![f64::NAN; x.len()];
        matrix.mat_vec_into(&x, &mut actual);
        assert_eq!(actual, expected);
    }

    #[test]
    fn lane_mat_vec_rows_match_scalar_rows() {
        let (nodes, tets) = one_tet();
        let matrix = assemble(&nodes, &tets, &isotropic_d(2000.0, 0.3));
        let x: Vec<f64> = (0..30).map(|i| i as f64 / 7.0 - 2.0).collect();
        for row in 0..matrix.n_nodes() {
            let scalar = matrix.row(row, &x);
            let lanes = matrix.row_lanes(row, &x);
            let scale: f64 = matrix.values[matrix.row_offsets[row]..matrix.row_offsets[row + 1]]
                .iter()
                .flatten()
                .flatten()
                .map(|k| k.abs() * 2.0)
                .sum();
            for i in 0..3 {
                assert!((lanes[i] - scalar[i]).abs() <= 1e-14 * scale, "row {row}");
            }
        }
    }

    #[test]
    fn pattern_supports_tet4_and_tet10() {
        let matrices = [
            BsrMatrix::pattern(4, &[[3, 1, 0, 2]]),
            BsrMatrix::pattern(10, &[[9, 7, 5, 3, 1, 8, 6, 4, 2, 0]]),
        ];
        for matrix in matrices {
            let n = matrix.n_nodes();
            assert_eq!(
                matrix.row_offsets,
                (0..=n).map(|row| row * n).collect::<Vec<_>>()
            );
            assert_eq!(
                matrix.columns,
                (0..n).flat_map(|_| 0..n).collect::<Vec<_>>()
            );
            assert!(matrix.values.iter().all(|block| block == &[[0.0; 3]; 3]));
        }
    }

    #[test]
    fn computed_elements_match_stored_assembly_exactly() {
        fn stiffness(index: usize) -> [[f64; 6]; 6] {
            std::array::from_fn(|row| {
                std::array::from_fn(|column| {
                    (index + 1) as f64 / ((row + 1) * (column + 2)) as f64 - (row * column) as f64
                })
            })
        }

        for len in [SERIAL_LIMIT - 1, SERIAL_LIMIT] {
            let mut cells: Vec<[u32; 2]> = (0..len)
                .map(|index| [2 * index as u32, 2 * index as u32 + 1])
                .collect();
            cells[len - 1] = cells[0];
            let stored: Vec<_> = (0..len).map(stiffness).collect();
            let mut expected = BsrMatrix::pattern(2 * len, &cells);
            add_elements(&mut expected, &cells, |index, row, column| {
                stored[index][row][column]
            });
            let mut actual = BsrMatrix::pattern(2 * len, &cells);
            add_computed_elements(&mut actual, &cells, stiffness);
            assert_eq!(actual.row_offsets, expected.row_offsets);
            assert_eq!(actual.columns, expected.columns);
            assert_eq!(actual.values, expected.values);
        }
    }

    #[test]
    fn mat_vec_matches_element_assembly() {
        let (nodes, tets) = one_tet();
        let d = isotropic_d(2000.0, 0.3);
        let matrix = assemble(&nodes, &tets, &d);
        let positions: [Point; 10] = nodes.try_into().unwrap();
        let stiffness = tet10_stiffness(&positions, &d);
        let x: Vec<f64> = (0..30)
            .map(|i| ((17 * i % 23) as f64 - 11.0) / 13.0)
            .collect();
        let actual = matrix.mat_vec(&x);
        for row in 0..30 {
            let expected: f64 = (0..30)
                .map(|column| stiffness[row][column] * x[column])
                .sum();
            assert!(
                (actual[row] - expected).abs() < 1e-10,
                "row {row}: {} != {expected}",
                actual[row]
            );
        }
    }
}
