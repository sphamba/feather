# Anchor spread

## Purpose

Support symbols and load arrows need an even distribution on each selected surface. Triangle size and triangle order must not control the distribution. The output must be deterministic.

## Interface

`faceSamples` takes an optional list of face ids. A list makes one sample set for the whole selected surface. No list makes one independent sample set for each face.

```ts
export function faceSamples(mesh: PartMesh, faceIds?: readonly number[]): FaceSample[]
```

The cache is a `WeakMap` for each mesh. Its inner map key is the sorted list of unique face ids. Calls with the same ids in a different order return the same samples.

Face loads and face supports pass all their target ids to `faceSamples`. Edge and vertex radius loads call `faceSamples(mesh)` and filter the per-face pool as before.

## Algorithm

1. Keep the current bounding radius and spacing calculation. For each face, keep the current count formula.

   ```ts
   const count = Math.min(16, Math.max(4, Math.round((4 * area) / spacing ** 2)))
   ```

2. For a joint set, sum the counts of its faces. Make 30 candidates for each requested anchor.
3. Use a mulberry32 random generator. Derive its fixed seed from the sorted face ids with a 32-bit FNV-1a hash. The same mesh and face set always give the same candidates.
4. Give each candidate a triangle selected by area. Store triangle areas in a cumulative array. Use binary search for the target `random() * totalArea`.
5. Make a uniform point in the selected triangle. Keep its face id and unit triangle normal.

   ```ts
   let u = random()
   let v = random()
   if (u + v > 1) {
     u = 1 - u
     v = 1 - v
   }
   position = a + u * (b - a) + v * (c - a)
   ```

6. Compute the arithmetic mean of all candidates. This estimates the area centroid. Select the candidate nearest to this mean as the first anchor.
7. Store the squared 3D distance from each candidate to its nearest selected anchor. Select the candidate with the largest stored distance. Update the stored distances after each selection. Do not use a border distance or a rejection radius.

   ```ts
   for (let i = 0; i < candidates.length; i++)
     nearest[i] = Math.min(nearest[i]!, distanceSquared(candidates[i]!, picked.position))
   const next = nearest.indexOf(Math.max(...nearest))
   ```

   The implementation uses a loop instead of `Math.max(...nearest)` to avoid a large function argument list.

## Cost

For `T` triangles, `A` anchors and `C = 30 A` candidates, the triangle scan costs `O(T)`. Candidate generation costs `O(C log T)`. Farthest-point selection costs `O(A C)`, which is `O(A²)` with a fixed candidate ratio. Storage costs `O(T + C)`.

A large selection of 100 faces can have 1600 anchors and 48000 candidates. Candidate generation needs at most 48000 binary searches. Selection needs at most 2,560,000 candidate distance updates. Cached sets do not repeat this work for each render.

## Tests

- The same mesh and face ids give identical samples. A repeated call on the same mesh returns the cached array.
- A 10 by 10 square made from two large and two very small triangles gives 16 anchors. Its minimum anchor distance is at least 0.7 times the 2.5 distance of a 4 by 4 cell-center grid. The test output also gives the old minimum distance for comparison.
- Two adjacent coplanar faces sampled as one surface have no cross-face pair closer than the single-face minimum. Every pair stays above 0.7 times the grid distance. The count is the sum of both face counts. Reversed face ids give the cached result.
- Large and small faces keep counts from 4 to 16. A joint face load and a joint face support use the joint samples. Radius loads continue to use the per-face pool.
