# Part step

Component: `src/components/steps/PartStep.vue`. The step loads the part and sets its use orientation.

| Control            | Rule                                                                                                                                                          |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Part file          | **Select file** or a drop on the 3D view opens an `.stl` or a `.fea` file. **Replace** opens a new file as a new study. **Try an example** shows only online. |
| Size               | The bounding box in mm.                                                                                                                                       |
| Units in the file  | mm, cm, m or inch. The ids and the mesh do not change. Refer to [units](../units.md).                                                                         |
| Simplify geometry  | Removes the features smaller than the given size. It clears the supports and the loads. Refer to [geometry](../../architecture/geometry.md#simplify).         |
| Orientation in use | Turns the part as it is in use. Gravity points down. Each turn animates the part and the camera fit (`TurnControls.vue`).                                     |

**Next** is enabled when a part is open.
