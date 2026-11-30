# Solve with plasticity

## 1. Problem

When plasticity is on, the solve stops at once and all the stress values are 0. With plasticity off, the same part gives correct results.

## 2. Rule

A solve with plasticity uses the same load steps as the nonlinear solve. Each step does the Newton iterations until convergence or a clear error. The result has the stress, the displacement, the plastic strain and the safety factor of the last converged step. A solve that cannot converge shows an error. It never shows a result with 0 stress.

## 3. Wave PL1

| Content                                                                                                                                                                                                                                                                     | Acceptance                                                                                                                                                                                                                                                                                                                      |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Make the fault occur again (Rust API test, then the worker and store path). Find the root cause: the material values, the step loop, the convergence test, the result copy, or the TS options. Fix it at the root. If a step does not converge, return an error, not zeros. | A Rust test: a cantilever with plasticity and a load below yield gives the same stress as the linear solve within 1 %. A test with a load above yield gives a plastic strain that is more than 0. A TS test sends the plasticity option and the five material values to the solve. Rust tests, clippy, vitest and vue-tsc pass. |
