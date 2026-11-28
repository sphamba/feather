use std::collections::BTreeSet;

use crate::fem::element::tet10_stiffness;
use crate::fem::membrane::tri6_membrane_stiffness;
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
        let mut adjacency = vec![BTreeSet::new(); n];
        for cell in cells {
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
        let block_count = row_offsets.last().copied().unwrap();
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
                y.fill(0.0);
                for block in self.row_offsets[row]..self.row_offsets[row + 1] {
                    let column = self.columns[block];
                    let k = &self.values[block];
                    for i in 0..3 {
                        for j in 0..3 {
                            y[i] += k[i][j] * x[3 * column + j];
                        }
                    }
                }
            }
        };
        #[cfg(feature = "threads")]
        if self.n < SERIAL_LIMIT {
            for (start, values) in (0..y.len()).step_by(12_288).zip(y.chunks_mut(12_288)) {
                mat_vec_rows(start, values);
            }
            return;
        }
        for_chunks_mut(y, 12_288, mat_vec_rows);
    }
}

/// # Safety
/// `values` must point into the value allocation described by `row_offsets` and
/// `columns`. That allocation must remain alive and otherwise unaccessed during
/// concurrent calls. Cells in concurrent calls must have no shared nodes, and
/// their colors must run sequentially.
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
            let offset = start + columns[start..end].binary_search(&column).unwrap();
            // SAFETY: The column lookup is in the source value slice. Disjoint cell
            // nodes give disjoint blocks, and the caller upholds all other invariants.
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
            let offset = start + matrix.columns[start..end].binary_search(&column).unwrap();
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

fn add_computed_elements<const N: usize, C>(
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
    assemble_impl(nodes, tets, |_| *d, &[], &[], &[[0.0; 3]; 3], 0.0)
}

#[allow(clippy::too_many_arguments)]
pub fn assemble_skin(
    nodes: &[Point],
    tets: &[[u32; 10]],
    faces: &[[u32; 6]],
    skin_faces: &[usize],
    solid_tets: &[bool],
    solid: &D,
    core: &D,
    plane_stress: &[[f64; 3]; 3],
    wall_thickness: f64,
) -> BsrMatrix {
    assert_eq!(solid_tets.len(), tets.len());
    assemble_impl(
        nodes,
        tets,
        |index| {
            if solid_tets[index] { *solid } else { *core }
        },
        faces,
        skin_faces,
        plane_stress,
        wall_thickness,
    )
}

fn assemble_impl(
    nodes: &[Point],
    tets: &[[u32; 10]],
    tet_d: impl Fn(usize) -> D + Sync,
    faces: &[[u32; 6]],
    skin_faces: &[usize],
    plane_stress: &[[f64; 3]; 3],
    wall_thickness: f64,
) -> BsrMatrix {
    let skin: Vec<&[u32; 6]> = skin_faces.iter().map(|&index| &faces[index]).collect();
    let mut matrix = BsrMatrix::pattern(nodes.len(), tets);
    add_computed_elements(&mut matrix, tets, |index| {
        let tet = &tets[index];
        let positions: [Point; 10] = std::array::from_fn(|i| nodes[tet[i] as usize]);
        tet10_stiffness(&positions, &tet_d(index))
    });
    add_computed_elements(&mut matrix, &skin, |index| {
        let face = skin[index];
        let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
        tri6_membrane_stiffness(&positions, plane_stress, wall_thickness)
    });
    matrix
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
    fn skin_uses_the_tet_pattern() {
        let (nodes, tets) = one_tet();
        let d = isotropic_d(2000.0, 0.3);
        let solid = assemble(&nodes, &tets, &d);
        let skin = assemble_skin(
            &nodes,
            &tets,
            &[[0, 2, 1, 6, 5, 4]],
            &[0],
            &[false],
            &d,
            &isotropic_d(100.0, 0.3),
            &crate::fem::elastic::plane_stress(2000.0, 0.3),
            0.2,
        );
        assert_eq!(solid.row_offsets, skin.row_offsets);
        assert_eq!(solid.columns, skin.columns);
        assert_ne!(solid.values, skin.values);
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
