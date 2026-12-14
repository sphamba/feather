# Layout

The app has two screens: the start page (`StartPage.vue`) and the workbench (`App.vue`). The workbench has the step panel and the 3D view (`ViewPort.vue`). The steps are [Part](part.md), [Material and print](material-print.md), [Supports and loads](supports-loads.md), [Solve](solve.md) and [Results](results.md).

## Start page

The start page shows the drop zone, the studies in the browser and the features. A row opens its study. Each row has **Rename**, **Duplicate** and **Delete**. Offline, the page does not show "Try an example". Refer to [app](../../architecture/app.md#studies-in-the-browser).

## Desktop and mobile

One Vue tree gives the desktop sidebar and the mobile drawer. CSS changes the layout at a width of 960 px (`App.vue`). There are never two step panels or two timelines.

| Item        | Desktop (960 px and more)        | Mobile (less than 960 px)                                                 |
| ----------- | -------------------------------- | ------------------------------------------------------------------------- |
| Step panel  | Sidebar on the left, full height | Bottom drawer. Closed, it shows a peek with the timeline and the actions. |
| 3D view     | The remaining width, full height | Full screen. The camera fit uses the area above the closed peek.          |
| Pick dialog | Next to the 3D view              | Bottom sheet. The drawer hides while the sheet is open.                   |

## Timeline

`StepTimeline.vue` shows the steps as buttons with an icon (`StepIcon.vue`) and a state: done, failed, outdated, not done or in progress (`stepState` in the store). A step that `canGo` does not permit is disabled, and its accessible name gives the reason. Only the current step has `aria-current="step"`. On mobile, a tap on the current step opens the closed drawer. A tap on a different step only changes the step.

## Step section

`StepSection.vue` shows the step title and the step content. The title has no number, because the timeline gives the position. The title stays fixed and the content scrolls. The content is a vertical rail of substeps (`SubStep.vue`). Each substep is a fold with an icon, a title and a summary line. A task substep shows its state on its circle: done, problem or outdated. The browser keeps the open state of each substep. Refer to [0043](../../design/0043-substeps.md). A step change scrolls the content to the top.

## Actions

`StepActions.vue` is the sticky action bar at the bottom of the step panel.

| Step               | Actions                                  |
| ------------------ | ---------------------------------------- |
| Part               | Back to studies, Next                    |
| Material and print | Back, Next                               |
| Supports and loads | Back, Next                               |
| Solve, idle        | Back, Run simulation                     |
| Solve, running     | Back, Stop, the stage and a progress bar |
| Results            | Back, Back to studies                    |
| Picking, mobile    | Done picking                             |

**Next** is enabled when `canGo` permits the next step. During a buckling check, **Stop** stops the buckling check.

## Dialogs

All confirmations and errors use the app dialog (`askConfirm`, `AppDialog.vue`), never a native dialog.

## Accessibility

| Area        | Rule                                                                                                                                                                             |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Landmarks   | One `main`. `aside` for the steps, `nav` with `aria-label="Steps"` for the timeline, `section aria-label="3D view"` for the viewer.                                              |
| Drawer      | The handle is a button with `aria-expanded`. Open on mobile outside picking, the drawer is a modal dialog and the rest is inert. Closed, its content is inert. Escape closes it. |
| View labels | The support and load labels are buttons in the Supports and loads step and inert in the other steps.                                                                             |
| Progress    | `role="progressbar"` with numeric values. Status text uses `role="status"`.                                                                                                      |
| Motion      | Under `prefers-reduced-motion: reduce`, the drawer, step, progress, label and view animations stop. The state changes stay.                                                      |
