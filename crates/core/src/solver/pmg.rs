use crate::fem::assembly::BsrMatrix;

const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

type Block = [[f64; 3]; 3];

pub struct Transfer {
    n_corners: usize,
    projectors: Vec<Block>,
    edges: Vec<[u32; 2]>,
    mid_offsets: Vec<usize>,
    mid_nodes: Vec<u32>,
    coarse_tets: Vec<[u32; 4]>,
}

fn apply_block(block: &Block, x: [f64; 3]) -> [f64; 3] {
    let mut y = [0.0; 3];
    for row in 0..3 {
        for column in 0..3 {
            y[row] += block[row][column] * x[column];
        }
    }
    y
}

fn multiply(a: &Block, b: &Block) -> Block {
    let mut product = [[0.0; 3]; 3];
    for row in 0..3 {
        for column in 0..3 {
            for k in 0..3 {
                product[row][column] += a[row][k] * b[k][column];
            }
        }
    }
    product
}

impl Transfer {
    pub fn new(n_nodes: usize, tets: &[[u32; 10]], projectors: &[Block]) -> Self {
        assert!(n_nodes <= projectors.len());
        let mut edges = vec![[u32::MAX; 2]; projectors.len() - n_nodes];
        for tet in tets {
            for &corner in &tet[..4] {
                assert!((corner as usize) < n_nodes);
            }
            for (local, &[a, b]) in EDGES.iter().enumerate() {
                let mid = tet[local + 4];
                assert!((mid as usize) >= n_nodes && (mid as usize) < projectors.len());
                let edge = [tet[a], tet[b]];
                let stored = &mut edges[mid as usize - n_nodes];
                assert!(*stored == [u32::MAX; 2] || *stored == edge);
                *stored = edge;
            }
        }
        assert!(edges.iter().all(|edge| *edge != [u32::MAX; 2]));

        let mut mid_offsets = vec![0; n_nodes + 1];
        for edge in &edges {
            for &corner in edge {
                mid_offsets[corner as usize + 1] += 1;
            }
        }
        for corner in 0..n_nodes {
            mid_offsets[corner + 1] += mid_offsets[corner];
        }
        let mut cursors = mid_offsets[..n_nodes].to_vec();
        let mut mid_nodes = vec![0; 2 * edges.len()];
        for (local, edge) in edges.iter().enumerate() {
            for &corner in edge {
                let corner = corner as usize;
                mid_nodes[cursors[corner]] = (n_nodes + local) as u32;
                cursors[corner] += 1;
            }
        }
        let coarse_tets = tets
            .iter()
            .map(|tet| [tet[0], tet[1], tet[2], tet[3]])
            .collect();
        Self {
            n_corners: n_nodes,
            projectors: projectors.to_vec(),
            edges,
            mid_offsets,
            mid_nodes,
            coarse_tets,
        }
    }

    pub fn prolong(&self, z_c: &[f64], z_f: &mut [f64]) {
        assert_eq!(z_c.len(), 3 * self.n_corners);
        assert_eq!(z_f.len(), 3 * self.projectors.len());
        for node in 0..self.projectors.len() {
            let value = if node < self.n_corners {
                let coarse = apply_block(
                    &self.projectors[node],
                    [z_c[3 * node], z_c[3 * node + 1], z_c[3 * node + 2]],
                );
                apply_block(&self.projectors[node], coarse)
            } else {
                let [a, b] = self.edges[node - self.n_corners].map(|node| node as usize);
                let mut coarse = apply_block(
                    &self.projectors[a],
                    [z_c[3 * a], z_c[3 * a + 1], z_c[3 * a + 2]],
                );
                let other = apply_block(
                    &self.projectors[b],
                    [z_c[3 * b], z_c[3 * b + 1], z_c[3 * b + 2]],
                );
                for component in 0..3 {
                    coarse[component] = 0.5 * (coarse[component] + other[component]);
                }
                apply_block(&self.projectors[node], coarse)
            };
            z_f[3 * node..3 * node + 3].copy_from_slice(&value);
        }
    }

    pub fn restrict(&self, r_f: &[f64], r_c: &mut [f64]) {
        assert_eq!(r_f.len(), 3 * self.projectors.len());
        assert_eq!(r_c.len(), 3 * self.n_corners);
        for corner in 0..self.n_corners {
            let mut value = apply_block(
                &self.projectors[corner],
                [r_f[3 * corner], r_f[3 * corner + 1], r_f[3 * corner + 2]],
            );
            for &mid in &self.mid_nodes[self.mid_offsets[corner]..self.mid_offsets[corner + 1]] {
                let mid = mid as usize;
                let contribution = apply_block(
                    &self.projectors[mid],
                    [r_f[3 * mid], r_f[3 * mid + 1], r_f[3 * mid + 2]],
                );
                for component in 0..3 {
                    value[component] += 0.5 * contribution[component];
                }
            }
            let value = apply_block(&self.projectors[corner], value);
            r_c[3 * corner..3 * corner + 3].copy_from_slice(&value);
        }
    }

    pub fn coarse_matrix(&self, fine: &BsrMatrix) -> BsrMatrix {
        assert_eq!(fine.n_nodes(), self.projectors.len());
        let mut coarse = BsrMatrix::pattern(self.n_corners, &self.coarse_tets);
        for i in 0..self.n_corners {
            let left_corner = &self.projectors[i];
            let fine_nodes = std::iter::once((i, 1.0)).chain(
                self.mid_nodes[self.mid_offsets[i]..self.mid_offsets[i + 1]]
                    .iter()
                    .map(|&node| (node as usize, 0.5)),
            );
            for (a, w_ia) in fine_nodes {
                let left = multiply(left_corner, &self.projectors[a]);
                for block in fine.row_offsets[a]..fine.row_offsets[a + 1] {
                    let b = fine.columns[block];
                    if b < self.n_corners {
                        let right = multiply(&self.projectors[b], &self.projectors[b]);
                        add_block(&mut coarse, i, b, w_ia, &left, &fine.values[block], &right);
                    } else {
                        for &j in &self.edges[b - self.n_corners] {
                            let j = j as usize;
                            let right = multiply(&self.projectors[b], &self.projectors[j]);
                            add_block(
                                &mut coarse,
                                i,
                                j,
                                0.5 * w_ia,
                                &left,
                                &fine.values[block],
                                &right,
                            );
                        }
                    }
                }
            }
        }
        for node in 0..self.n_corners {
            let start = coarse.row_offsets[node];
            let end = coarse.row_offsets[node + 1];
            let diagonal = start + coarse.columns[start..end].binary_search(&node).unwrap();
            for row in 0..3 {
                for column in 0..3 {
                    coarse.values[diagonal][row][column] +=
                        f64::from(row == column) - self.projectors[node][row][column];
                }
            }
        }
        coarse
    }
}

fn add_block(
    coarse: &mut BsrMatrix,
    row: usize,
    column: usize,
    weight: f64,
    left: &Block,
    fine: &Block,
    right: &Block,
) {
    let start = coarse.row_offsets[row];
    let end = coarse.row_offsets[row + 1];
    let offset = start + coarse.columns[start..end].binary_search(&column).unwrap();
    let contribution = multiply(&multiply(left, fine), right);
    for i in 0..3 {
        for j in 0..3 {
            coarse.values[offset][i][j] += weight * contribution[i][j];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fem::assembly::assemble;
    use crate::fem::elastic::isotropic_d;
    use crate::mesh::Point;

    const IDENTITY: Block = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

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
    fn restriction_is_the_adjoint_of_prolongation() {
        let (_, tets) = one_tet();
        let mut projectors = [IDENTITY; 10];
        projectors[4] = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        projectors[7] = [[0.5, 0.0, 0.5], [0.0, 1.0, 0.0], [0.5, 0.0, 0.5]];
        let transfer = Transfer::new(4, &tets, &projectors);
        let x: Vec<f64> = (0..12).map(|i| (i as f64 - 5.0) / 7.0).collect();
        let y: Vec<f64> = (0..30).map(|i| ((13 * i % 17) as f64) / 5.0).collect();
        let mut prolonged = vec![0.0; y.len()];
        let mut restricted = vec![0.0; x.len()];
        transfer.prolong(&x, &mut prolonged);
        transfer.restrict(&y, &mut restricted);
        let left: f64 = y.iter().zip(&prolonged).map(|(a, b)| a * b).sum();
        let right: f64 = restricted.iter().zip(&x).map(|(a, b)| a * b).sum();
        assert!((left - right).abs() < 1e-12, "{left} != {right}");
    }

    #[test]
    fn fixed_mid_edge_node_receives_zero() {
        let (_, tets) = one_tet();
        let mut projectors = [IDENTITY; 10];
        projectors[4] = [[0.0; 3]; 3];
        let transfer = Transfer::new(4, &tets, &projectors);
        let coarse: Vec<f64> = (0..12).map(|i| (i + 1) as f64).collect();
        let mut fine = vec![f64::NAN; 30];
        transfer.prolong(&coarse, &mut fine);
        assert_eq!(&fine[12..15], &[0.0; 3]);
    }

    #[test]
    fn coarse_matrix_is_symmetric() {
        let (nodes, tets) = one_tet();
        let projectors = [IDENTITY; 10];
        let transfer = Transfer::new(4, &tets, &projectors);
        let fine = assemble(&nodes, &tets, &isotropic_d(2000.0, 0.3));
        let coarse = transfer.coarse_matrix(&fine);
        for row in 0..4 {
            for column in 0..4 {
                let a = coarse.block(row, column).unwrap();
                let b = coarse.block(column, row).unwrap();
                for i in 0..3 {
                    for j in 0..3 {
                        assert!((a[i][j] - b[j][i]).abs() < 1e-10);
                    }
                }
            }
        }
    }

    #[test]
    fn coarse_matrix_preserves_rigid_body_modes() {
        let (nodes, tets) = one_tet();
        let projectors = [IDENTITY; 10];
        let transfer = Transfer::new(4, &tets, &projectors);
        let fine = assemble(&nodes, &tets, &isotropic_d(2000.0, 0.3));
        let coarse = transfer.coarse_matrix(&fine);
        for mode in 0..6 {
            let mut vector = vec![0.0; 12];
            for (node, &[x, y, z]) in nodes[..4].iter().enumerate() {
                let displacement = match mode {
                    0..=2 => std::array::from_fn(|component| f64::from(component == mode)),
                    3 => [0.0, -z, y],
                    4 => [z, 0.0, -x],
                    5 => [-y, x, 0.0],
                    _ => unreachable!(),
                };
                vector[3 * node..3 * node + 3].copy_from_slice(&displacement);
            }
            let result = coarse.mat_vec(&vector);
            assert!(
                result.iter().all(|value| value.abs() < 1e-8),
                "mode {mode}: {result:?}"
            );
        }
    }
}
