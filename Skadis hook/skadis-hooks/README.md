# SKÅDIS Hooks (SolidCraft plugin)

Click the back face of a part and the plugin adds IKEA SKÅDIS pegboard hooks to it. The hooks sit on the 40 mm grid, centred across the face.

![The SKÅDIS Hooks dialog previewing staggered hooks on the back of a block](../images/hooks.png)

**Download:** get `skadis-hooks.zip` from the [SKÅDIS Hooks releases](https://github.com/nldroid/Solidcraft-plugins/releases?q=skadis-hooks&expanded=true), then in SolidCraft open **Preferences › Plugins › Install** and pick it.

- **Up** is world +Z laid onto the face. For a face that lies flat, it is +Y instead, or any axis you pick under **Up**.
- **Hooks across** (columns) and **Hooks down** (rows): *fill* puts as many as fit, or give a number. **From top** is the distance from the face's top edge to the first row.
- **Layout**: *Grid* puts hooks 40 mm apart across and down. *Staggered* follows the board's own slot pattern: every other row sits 20 mm lower and 20 mm across, between the columns, so rows are 20 mm apart and the in-between rows have one hook fewer.
- **Clearance** is the gap on each side of a hook in its 5 mm slot (default 0.10 mm, so hooks are 4.8 mm wide). Raise it if hooks are tight on your printer.
- The plugin refuses counts that do not fit. It also refuses a face with a hole or step under a hook, so no hook ends up floating.
- **Faces that aren't rectangles** (a slanted, stepped or curvy top edge): From top counts from the face's own edge above the hooks, where that edge is lowest. *Fill* then picks the most columns, and then rows, whose stems all lie on the face. A peak or horn sticking up above the rest no longer pushes the hooks off the face.

## Round parts

The hooks need a flat face. On a tube or other round part, model a flat face for them first (for example a pad extruded from a tangent plane), then click that face. Round faces are refused.

The hooks stay attached to the face. Their side profile is tied to the face through a linked intersection, so they follow the face when the part gets deeper and when its top edge moves. The profile's sketch plane is a midplane between the face's two side faces, so the hooks stay centred when the part gets wider or narrower. A face without parallel side faces gets a fixed plane: the hooks still follow its depth and top, but not its width.

Everything it makes is parametric. To change the hooks afterwards, edit the parameters; you don't need to run the plugin again:

| Parameter | Default | Meaning |
|---|---|---|
| `skadis_cols`, `skadis_rows` | from the dialog | hook columns and rows (staggered: rows 20 mm apart; keep at least 2) |
| `skadis_top` | 5 mm | face top to the first row |
| `skadis_pitch` | 40 mm | grid spacing |
| `skadis_clearance` | 0.10 mm | gap each side of a hook in its slot |
| `skadis_width` | `5 mm - 2 * skadis_clearance` | across the 5 mm slot |
| `skadis_height` | 7.5 mm | stem height |
| `skadis_board` | 5 mm | gap between the part and the tooth |
| `skadis_tooth` | 4.8 mm | tooth thickness |
| `skadis_drop` | 6 mm | how far the tooth hangs below the stem |
| `skadis_round` | 1.5 mm | rounding of every hook edge (side profile and both sides), so it slides into the slot |

If you run it a second time in the same design, the new set gets its own `skadis_cols_2`, `skadis_rows_2` and `skadis_top_2`. Both sets share the size parameters.

## Build

From Git Bash, run `./build.sh` in the folder above this one. It runs the unit tests, builds the WASM component, runs `plugin check` and `plugin test` (tests/*.json on tests/shapes.sc), and writes `skadis-hooks.zip` (not kept in git: released zips are on the Releases page). To install it, go to Preferences > Plugins > Install.
