# Start page

Status: Done

The start page is the first page of the app when no study is open. It shows the hero with the animated example, the drop zone, the studies in the browser and the features of FEAther.

The start page is made of these files:

- `src/components/StartPage.vue`: header, hero (with the step caption and the step controls), drop zone and studies panel. `StudyRow.vue` is one row of the panel.
- `src/components/FeaturesSection.vue`: the features section, with the chart.
- `src/components/LiveExample.vue`: the animated example of the hero. It is a separate Vue app with its own project store and the app viewer (`ViewPort.vue`).
- `src/assets/landing/bracket-grey.svg`: the part in the drop zone.

The layout changes for mobile at 960 px. Use only the app tokens and fonts in `src/styles.css`.

## 1. Start page and workbench

- When no study is open, the app shows the start page. When a study is open, the app shows the workbench (the current layout).
- A reload shows the last screen: the open study or the start page (refer to [app.md](../architecture/app.md#studies-in-the-browser)).
- In the workbench, a click on the brand (logo and name) or on **Back to studies** (Part and Results steps) shows the start page. The study stays saved in the browser.
- A drop of an STL file or a `.fea` file on the drop zone opens the workbench with that file. The drop zone shows the "Release to open the part" state while a file is over it.
- While a file loads (from a drop, **Select STL file** or **Open .fea file**), the drop zone shows a spinner. The spinner stays until the workbench shows the part. If the app cannot read the file, the spinner goes away and the drop zone shows the error.
- **Select STL file** opens the file picker (STL and `.fea`, as the Part step).
- **Try an example** opens the example part `assets/bracket.stl` as a new study. It shows only when the app is online.
- The hint under the drop zone gives the STL units.

## 2. Header and hero

- The header shows the logo and the name at the left. At the right, it has two links: **Features** (to the features section of the page) and a GitHub link to `https://github.com/sphamba/feather`. The name and the links have the same baseline.
- The hero has the full page width and the dotted paper. The last two rows of dots fade out at the bottom of the hero. The hero has no border.
- From top to bottom, the hero shows the header, the title "Finite element analysis in your browser" on two lines, the subtitle "Lightweight and free.", the animated example, the step caption and the step controls.
- The drop zone (left) and the studies panel (right) are below the hero.

## 2a. Animated example

- The example shows the example study `assets/simple_bracket.fea` in the app viewer, with no color legend. If the study file has no results, the example runs the app solve first. The scene fades in when the example is ready.
- The example plays these steps in a loop. The caption shows the step text, with no number:
  1. "Test your part before you print it": the results, with the mesh lines and the initial shape. The load goes from 100 % to 0 % and back, two times.
  2. "Import an STL file": the part grows with a small bounce and fades in, with the dimensions.
  3. "Choose the material and the print settings": the Material step view. Chips with the material, the walls, the infill and the line width pop in. A dashed line links each chip to the part: the material to a part corner, the walls to an inner edge of the walls, the infill to a point in the infill, and the line width to a face that faces the camera.
  4. "Set the supports and the loads": the camera turns to the support face, the face shows its highlight, then the support symbols and the label show. Then the same for the load.
  5. "Simulate": a slice plane goes from the bottom to the top and shows the whole elements below it, with the wall and infill colors.
  6. "Find the weak points and improve the print settings": the load goes from 0 % to 100 %. Then the slice plane comes in from the side and stops at the weak point, and the weak point label shows. The slice and the label stay for some seconds, then the plane goes out again.
- The camera is continuous over all steps: it swings slowly about the start angle, and it turns smoothly to the faces of step 4. The zoom frames the part box only, so it does not change when symbols show. Only the change from step 1 to step 2 fades: step 1 fades out, then step 2 grows in.
- The controls are the previous and next arrows, one dot for each step and a pause button. A click on a dot shows its step. The dot of the current step is longer, and it fills with blue as the step plays.
- A mouse drag on the scene turns the camera. The animation stops during the drag and for 1 s after it. Touch does not turn the camera, so that the page scrolls.
- The example stops while it is out of view. With the reduced motion setting, each step shows its last frame and the example does not go to the next step.
- The example has its own project store and its own core worker. It does not create, save or change a study of the browser, and it does not change the open study. A file dropped on the scene opens as on the rest of the start page.

## 3. Features section

- Six panes in a grid of two columns: "From linear elasticity to buckling", "Refine until the result converges", "Made for 3D printed parts", "Light, and local to your computer", "Validated against analytical results" and "Open data formats".
- Each pane has, from top to bottom, the title, the text, a graphic or a list, and the chips or a link. The parts of the panes in the same row align. A line is above each pane.
- The graphics are schematic, with thin grey axes and leader lines, 12 px labels and no frame:
  - Analyses: the load and displacement curves of a linear elastic, a plastic and a snap-through part. The chips of the analyses are below.
  - Convergence: the stress at the weak point for 3 meshes of an L-shaped part. Each mesh is finer at the inner corner, and the points come near a dashed "Converged value" line.
  - Printed parts: the section of a beam with 3 walls around a 20 % infill.
- The validation and the format panes have no graphic.
- The dot of each feature pane has a color of the stress color map. The colors go from the minimum (first pane) to the last color with a contrast of 3:1 on the page background (last pane), in the reading order.

## 4. Start and footer

- The start page shows at once, without the loading screen. The app does not wait for the studies in the browser. While it reads them, the studies panel shows "Loading studies…".
- The start page loads the viewer and the example study for the animated example after it shows. It does not load the step panels. The app starts to load them when a file or a study starts to load, so that the workbench shows the part with no blank screen. When a study was open before the reload, the app shows the loading screen until the study, the viewer and the step panels are ready.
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
- [x] LP: the live example, section 4 and the thumbnails (section 6).
- [x] LH: the animated example in the hero (sections 2 and 2a). The live example and its refinement leave the features section.
- [x] LT: the header with the name, the title and subtitle, and the step progress in the dot (sections 2 and 2a).
