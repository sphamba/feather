# .fea format specification

The specification tells a human how a FEAther study file (`.fea`) is made, so that another tool can read and write it. It describes the format of version `1.0.0`, as the app writes it today.

## 1. Source and page

- The source is Markdown in `docs/fea-format-specification/`. Figures are SVG files in the same directory. GitHub shows the Markdown and the figures.
- The build makes the page `/feather/fea_format_specification` from this Markdown. The page replaces the page in construction. It uses the header, the fonts and the tokens of the start page, with a table of contents. The header stays at the top of the window when the page scrolls.
- The converter is a small build-time script in the repo, with no new dependency. It supports only the Markdown that the specification uses: headings, paragraphs, lists, tables, code blocks, inline code, links, emphasis and images. The page works with `pnpm dev`, in the build and with the service worker.
- `docs/study-format.md` keeps the app internals (open steps, restore, autosave) and links to the specification for the format.

## 2. Content

1. Overview: what a study file holds, the zip container, the entries, a figure of the container, and one short example.
2. Full reference:
   - The zip container and the entry names.
   - `study.json`: each field with its type, unit, allowed values, default, and if it is required. The numbers `"NaN"`, `"Infinity"` and `"-Infinity"`.
   - `part.stl`.
   - `part.vtp`: the cell types and arrays that FEAther uses, and the ids.
   - `results.vtu`: the cell types, the region codes, and each array. Link to the VTK documentation for the VTK XML format and the cell node order. Do not describe VTK in more detail than a reader needs to understand the `.fea` file.
   - The links between the files: support, load and point ids in `study.json` to the ids in `part.vtp`, and the boundary data in `results.vtu`. A figure shows these links.
   - The states of a study: no mesh, mesh and no result, outdated result, current result, buckling, convergence. What each state writes.
   - Units and frame.
   - The version field. Only `1.0.0` is described.
3. Extra data: unknown `study.json` fields, extra zip entries and extra VTK arrays are valid. A reader ignores them. The validator gives a warning for them, not an error.
4. Licence: the text is CC BY 4.0. The JSON Schema and the validator are MIT.

## 3. Validator

- A JSON Schema file for `study.json` (draft 2020-12) in `docs/fea-format-specification/`.
- A JS module (ES module, with types, no dependency) that takes the unzipped entries and returns a list of errors and warnings. It checks the entries, `study.json` against the schema with a small walker over only the schema keywords that the schema uses, the VTK arrays and their sizes, and the ids between the files.
- The module does not unzip. The app unzips with `fflate` and calls the module. Another tool can copy the module and the schema.
- The app calls the validator on Open. An error stops the open and shows the first errors. Warnings do not stop the open.
- A node script validates a `.fea` file from the command line.
- Tests: a file from the app is valid in each study state. Damaged files give the expected errors. Extra data gives warnings only.

## Waves

- [x] FS: sections 1 to 3.
