# Voronoi Holes (SolidCraft plugin)

Click a flat face of a part and the plugin cuts a Voronoi pattern of round-cornered holes through it. What's left is a lattice of walls, all the same width, with a solid border along the face's edges.

![A rounded panel with four bolt holes and a Voronoi lattice cut through it](../images/panel.png)

**Download:** get `voronoi-holes.zip` from the [Voronoi Holes releases](https://github.com/nldroid/Solidcraft-plugins/releases?q=voronoi-holes&expanded=true), then in SolidCraft open **Preferences › Plugins › Install** and pick it.

- **Cells**: how many cells the face is divided into (2 to 150). Each cell becomes one hole.
- **Wall**: width of the walls between the holes.
- **Corner radius**: rounding of the holes' corners. A cell too small for the wall and this rounding gets no hole.
- **Border**: solid material kept along the face's edges, and around holes and notches already in the face.
- **Relaxation**: how many times the cells are evened out (Lloyd's method). 0 gives the most random pattern; 10 or more gives cells close to the same size.
- **Seed**: picks the pattern. The same seed and settings always give the same holes. Try another number for a different pattern.

## How the edges work

Holes are never clipped. The cells along an edge close on the border line, the way a Voronoi panel's cells meet a frame, so every hole is a whole cell with all its corners rounded. This works along straight and curved edges, in corners, and around holes and notches already in the face. As a last check, any cell that would still reach into the border is left out whole. The plugin's reply counts those cells (`left_out`).

The face doesn't have to be a rectangle: an L-shape, a disc, or a face that already has holes all work. The cells are evened out over the face's real shape, not its bounding box.

## What it makes

- A sketch on the face (**Voronoi holes sketch**), with one closed outline per hole, fully constrained.
- One extrude cut through all (**Voronoi holes**), straight through the part, away from the face.

The sketch is attached to the face, so the holes move with it: make the part thicker and they still go all the way through. The pattern itself isn't parametric. To change the count, wall, border or seed, delete the two features and run the plugin again. A second run in the same design is named **Voronoi holes 2**, and so on.

Only flat faces are accepted. A SolidCraft plugin can make at most 256 host calls per run, which is why there are at most 150 cells.

## Build

From Git Bash, run `./build.sh` in the folder above this one. It runs the unit tests, builds the WASM component, runs `plugin check` and `plugin test` (tests/*.json on tests/shapes.sc and tests/cut-once.sc), and writes `voronoi-holes.zip` (not kept in git: released zips are on the Releases page). `make-test-design.json` (also one folder up) is the script that made `tests/shapes.sc`: `solidcraft-cli run make-test-design.json --save voronoi-holes/tests/shapes.sc`.
