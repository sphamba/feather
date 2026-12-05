# Start page

The start page is the first page of the app when no study is open. It shows the drop zone, the studies in the browser and the features of FEAther.

The start page is made of these files:

- `src/components/StartPage.vue`: header, hero, drop zone and studies panel. `StudyRow.vue` is one row of the panel.
- `src/components/FeaturesSection.vue`: the features section, with the refine demo and the chart.
- `src/assets/landing/`: the part in the drop zone (`bracket-grey.svg`) and the three images of the features scene (`bracket-results.webp`, `bracket-mesh.webp` and `bracket-loads.webp`). The images are captures of the app viewer with the same crop.

The layout changes for mobile at 960 px. Use only the app tokens and fonts in `src/styles.css`.

## 1. Start page and workbench

- When no study is open, the app shows the start page. When a study is open, the app shows the workbench (the current layout).
- A reload keeps the current study open (refer to [development.md](development.md#studies-in-the-browser)).
- In the workbench, a click on the brand (logo and name) shows the start page. The study stays saved in the browser.
- A drop of an STL file or a `.fea` file on the drop zone opens the workbench with that file. The drop zone shows the "Release to open the part" state while a file is over it.
- **Select STL file** opens the file picker (STL and `.fea`, as the Part step).
- **Try an example** uses the current example action. It shows only when the app is online.
- The hint under the drop zone gives the STL units.

## 2. Header and hero

- The header has two links: **Features** (to the features section of the page) and a GitHub link to `https://github.com/sphamba/feather`.
- The hero has the logo, the name and the title "Finite Element Analysis in your browser, lightweight and free".

## 3. Features section

- Six panes in the grid of the design: the scene, "From linear elasticity to buckling", "Made for 3D printed parts", "Refine until the result converges" (with the chart), "Light, and local to your computer", "Validated against analytical results" and "Open data formats".
- The scene shows the results image, the von Mises legend and the **Refine simulation** button. A click shows a progress bar: "Meshing" with the mesh image, then "Solving" with the loads image, then the results image again. The button is disabled during the demo.
- On desktop, the scene is as tall as the two panes on its right.
- The images are app assets. Use a compressed format if the size is smaller and the quality is the same.

## 4. Pages in construction

- `/feather/validation_report` and `/feather/fea_format_specification` are static pages. Each page has the brand, a title ("Validation report", ".fea format specification"), the text "This page is in construction." and a link back to the app.
- The links in the features section open these pages.
- The pages work with `pnpm dev`, in the GitHub Pages build and with the service worker. The service worker must not show the app for these URLs.

## 5. Studies in the browser

- The browser keeps a list of studies, not only the current study. Each study is a study file (refer to [study-format.md](study-format.md)) with a name, a date and a thumbnail.
- The studies panel shows the count, a sort control (newest first, lowest safety factor, name), and one row for each study.
- A row shows the thumbnail, the name, the material and print settings, the date, the supports and loads (or the cause that blocks the solve), and the minimum safety factor or "Not solved".
- A click on the row opens the study in the workbench.
- The row actions are **Download .fea**, and a menu with **Duplicate**, **Rename**, **Download .fea** and **Delete**. Delete asks for confirmation with the app dialog.
- The panel footer has "Saved in this browser only" and **Open .fea file**. With no study, the panel shows the empty state of the design.
- A new STL file makes a new study. The autosave writes to the open study.

## Waves

- [x] L1: sections 1 to 4. The studies panel shows the current study as its only row (open, download, delete).
- [x] L2: section 5.
