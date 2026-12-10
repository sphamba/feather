# Start page

Status: Done

The start page is the first page of the app when no study is open. It shows the drop zone, the studies in the browser and the features of FEAther.

The start page is made of these files:

- `src/components/StartPage.vue`: header, hero, drop zone and studies panel. `StudyRow.vue` is one row of the panel.
- `src/components/FeaturesSection.vue`: the features section, with the live example and the chart.
- `src/components/LiveExample.vue`: the live example. It is a separate Vue app with its own project store and the app viewer (`ViewPort.vue`).
- `src/assets/landing/bracket-grey.svg`: the part in the drop zone.

The layout changes for mobile at 960 px. Use only the app tokens and fonts in `src/styles.css`.

## 1. Start page and workbench

- When no study is open, the app shows the start page. When a study is open, the app shows the workbench (the current layout).
- A reload shows the last screen: the open study or the start page (refer to [app.md](../architecture/app.md#studies-in-the-browser)).
- In the workbench, a click on the brand (logo and name) or on **Back to studies** (Part and Results steps) shows the start page. The study stays saved in the browser.
- A drop of an STL file or a `.fea` file on the drop zone opens the workbench with that file. The drop zone shows the "Release to open the part" state while a file is over it.
- While a file loads (from a drop, **Select STL file** or **Open .fea file**), the drop zone shows a spinner. The spinner stays until the workbench shows the part. If the app cannot read the file, the spinner goes away and the drop zone shows the error.
- **Select STL file** opens the file picker (STL and `.fea`, as the Part step).
- **Try an example** opens the example study `assets/simple_bracket.fea` as a new study. It shows only when the app is online.
- The hint under the drop zone gives the STL units.

## 2. Header and hero

- The header has two links: **Features** (to the features section of the page) and a GitHub link to `https://github.com/sphamba/feather`.
- The hero has the logo, the name and the title "Finite Element Analysis in your browser, lightweight and free".

## 3. Features section

- Six panes in the grid of the design: the scene, "From linear elasticity to buckling", "Made for 3D printed parts", "Refine until the result converges" (with the chart), "Light, and local to your computer", "Validated against analytical results" and "Open data formats".
- The scene is a live example. It shows the example study of **Try an example** in the app viewer: the von Mises stresses, the initial shape, the mesh lines and the legend. The scene shows the results sliced along Y, with the automatic deformation scale of the app. If the study file has no results, the example runs the app solve. While the example study loads, the scene shows a spinner.
- **Refine simulation** runs the refinement and the solve of the app (`refine` of the project store). During the refinement and the solve, the scene shows a progress bar ("Meshing", then "Solving"), the refined mesh and the loads. Then it shows the new stresses, with the same slice and the automatic scale of the new result. The button is disabled while the example runs.
- The live example has its own project store and its own core worker. It does not create, save or change a study of the browser, and it does not change the open study. A file dropped on the scene opens as on the rest of the start page.
- The app loads the viewer, the WebAssembly module and the example study only when the scene comes near the view.
- On desktop, the scene is as tall as the two panes on its right.
- The dot of each feature pane has a color of the stress color map. The colors go from the minimum (first pane) to the last color with a contrast of 3:1 on the page background (last pane), in the reading order.

## 4. Start and footer

- The start page shows at once, without the loading screen. The app does not wait for the studies in the browser. While it reads them, the studies panel shows "Loading studies…".
- The start page does not load the viewer and the step panels. The app starts to load them when a file or a study starts to load, so that the workbench shows the part with no blank screen. When a study was open before the reload, the app shows the loading screen until the study, the viewer and the step panels are ready.
- If the app cannot start, the loading screen shows the cause.
- The page footer shows "FEAther 2026". When the current year is after 2026, it shows "FEAther 2026-<current year>".

## 5. Pages in construction

- `/feather/validation_report` and `/feather/fea_format_specification` are static pages. Each page has the page header (the brand, "Open the app" and "Source").
- The links in the features section open these pages.
- The pages work with `pnpm dev`, in the GitHub Pages build and with the service worker. The service worker must not show the app for these URLs.

## 6. Studies in the browser

- The browser keeps a list of studies, not only the current study. Each study is a study file (refer to [fea-format](../reference/fea-format/README.md)) with a name, a date and a thumbnail.
- The studies panel shows the count, a sort control (newest first, lowest safety factor, name), and one row for each study. The list shows a maximum of 8 rows, and you scroll it to see more studies.
- A row shows the thumbnail, the name, the material and print settings, the date, the supports and loads (or the cause that blocks the solve), and the minimum safety factor or "Not solved".
- A click on the row opens the study in the workbench. While the study loads, the row shows a spinner in place of the thumbnail. If the app cannot open the study, the spinner goes away and the drop zone shows the error.
- The row actions are **Download .fea**, and a menu with **Duplicate**, **Rename**, **Download .fea** and **Delete**. Delete asks for confirmation with the app dialog.
- When the list is narrower than 720 px, and on mobile, the rows are compact: a smaller thumbnail, the safety factor under the name, the supports and loads (or the cause) on the third line, and **Download .fea** only in the menu.
- The row menu shows above the page content. It can go outside the list and it does not move the other elements.
- The panel footer has "Saved in this browser only" and **Open .fea file**. With no study, the panel shows the empty state of the design.
- A new STL file makes a new study. The autosave writes to the open study.
- The thumbnail shows the last step of the study: the results when they exist, else the mesh, else the part with the supports and loads. It uses the display of the app for that step, the default camera and a zoom to fit, in a 500 px square view. The camera, the panel size and the step of the user have no effect.

## Waves

- [x] L1: sections 1 to 3 and 5. The studies panel shows the current study as its only row (open, download, delete).
- [x] L2: section 6.
- [x] LP: the live example (section 3), section 4 and the thumbnails (section 6).
