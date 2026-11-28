use std::collections::BTreeSet;

use crate::fem::element::tet10_stiffness;
use crate::fem::membrane::tri6_membrane_stiffness;
use crate::mesh::Point;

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
        y.fill(0.0);
        for row in 0..self.n {
            for block in self.row_offsets[row]..self.row_offsets[row + 1] {
                let column = self.columns[block];
                let k = &self.values[block];
                for i in 0..3 {
                    for j in 0..3 {
                        y[3 * row + i] += k[i][j] * x[3 * column + j];
                    }
                }
            }
        }
    }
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
    tet_d: impl Fn(usize) -> D,
    faces: &[[u32; 6]],
    skin_faces: &[usize],
    plane_stress: &[[f64; 3]; 3],
    wall_thickness: f64,
) -> BsrMatrix {
    let mut matrix = BsrMatrix::pattern(nodes.len(), tets);
    for (index, tet) in tets.iter().enumerate() {
        let positions: [Point; 10] = std::array::from_fn(|i| nodes[tet[i] as usize]);
        let stiffness = tet10_stiffness(&positions, &tet_d(index));
        for (local_row, &row) in tet.iter().enumerate() {
            let row = row as usize;
            let start = matrix.row_offsets[row];
            let end = matrix.row_offsets[row + 1];
            for (local_column, &column) in tet.iter().enumerate() {
                let column = column as usize;
                let offset = start + matrix.columns[start..end].binary_search(&column).unwrap();
                for i in 0..3 {
                    for j in 0..3 {
                        matrix.values[offset][i][j] +=
                            stiffness[3 * local_row + i][3 * local_column + j];
                    }
                }
            }
        }
    }
    for &index in skin_faces {
        let face = &faces[index];
        let positions: [Point; 6] = std::array::from_fn(|i| nodes[face[i] as usize]);
        let stiffness = tri6_membrane_stiffness(&positions, plane_stress, wall_thickness);
        for (local_row, &row) in face.iter().enumerate() {
            let row = row as usize;
            let start = matrix.row_offsets[row];
            let end = matrix.row_offsets[row + 1];
            for (local_column, &column) in face.iter().enumerate() {
                let column = column as usize;
                let offset = start + matrix.columns[start..end].binary_search(&column).unwrap();
                for i in 0..3 {
                    for j in 0..3 {
                        matrix.values[offset][i][j] +=
                            stiffness[3 * local_row + i][3 * local_column + j];
                    }
                }
            }
        }
    }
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
