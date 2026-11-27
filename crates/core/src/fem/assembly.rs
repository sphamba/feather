use std::collections::BTreeSet;

use crate::fem::element::tet10_stiffness;
use crate::mesh::Point;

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
        assert_eq!(x.len(), 3 * self.n);
        let mut y = vec![0.0; x.len()];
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
        y
    }
}

pub fn assemble(nodes: &[Point], tets: &[[u32; 10]], d: &[[f64; 6]; 6]) -> BsrMatrix {
    let mut adjacency = vec![BTreeSet::new(); nodes.len()];
    for tet in tets {
        for &row in tet {
            adjacency[row as usize].extend(tet.iter().map(|&column| column as usize));
        }
    }

    let mut row_offsets = Vec::with_capacity(nodes.len() + 1);
    let mut columns = Vec::new();
    row_offsets.push(0);
    for row in adjacency {
        columns.extend(row);
        row_offsets.push(columns.len());
    }
    let block_count = row_offsets.last().copied().unwrap();
    let mut matrix = BsrMatrix {
        row_offsets,
        columns,
        values: vec![[[0.0; 3]; 3]; block_count],
        n: nodes.len(),
    };

    for tet in tets {
        let positions: [Point; 10] = std::array::from_fn(|i| nodes[tet[i] as usize]);
        let stiffness = tet10_stiffness(&positions, d);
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
