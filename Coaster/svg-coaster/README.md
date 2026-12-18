# SVG Coaster (SolidCraft plugin)

Opens an SVG drawing as a multi-colour coaster. Every fill colour in the drawing becomes its own part in a coloured top layer, on a solid base. Export it as 3MF and the colours come along, ready for a multi-colour printer.

![A round coaster made from a badge drawing: dark rim and letter, red and white halves, a green square](../images/coaster.png)

**Download:** get `svg-coaster.zip` from the [SVG Coaster releases](https://github.com/nldroid/Solidcraft-plugins/releases?q=svg-coaster&expanded=true), then in SolidCraft open **Preferences › Plugins › Install** and pick it.

**Use:** **Plugins › SVG as coaster…**, pick the `.svg` file, set the options, and the coaster opens as a new design. (**File › Open** on an `.svg` still uses SolidCraft's own reader, which makes a plain sketch.)

- **Shape**: a **circle** or **rounded square** plate with the drawing on it, or **the drawing's outline** for a drawing that has its own background, such as a round badge.
- **Size**: the circle's diameter, the square's side, or the drawing's longest side for an outline.
- **Margin**: space between the drawing and the plate's edge.
- **Thickness**: the whole coaster.
- **Colour layer**: how deep the colours go. Below it the coaster is one colour, so the printer only changes filament in the top layers.
- **Base colour**: the colour of the base and the edge, as `#rrggbb`. Empty: white under a circle or square, or the colour of the drawing's largest shape for an outline.

![The SVG as coaster dialog beside a rounded-square coaster with a red and a green star and a green ring on white](../images/dialog.png)

## What it makes

- A sketch per shape in the drawing, the base (one body, the whole thickness), and per shape, in the order the drawing paints them, a cut and a body in the colour layer. A shape drawn over another one takes its place, so parts never overlap.
- One component per colour, in that colour. Every part keeps its colour, also a piece a later shape cut off.
- The parameters `thickness` and `colour_layer`: change them and the coaster follows.

**3MF:** **File › Export › 3MF** writes every part with its colour. Bambu Studio opens it with **Import Model**: **Simplify Colors** shows the coaster's colours, and **Filament Matching** lets you pick an AMS slot for each one.

## The drawing

- **Text is left out.** A browser draws an SVG's text with the fonts on your computer, but a plugin can't reach those fonts, and no font that comes with the plugin would suit every drawing. Turn the text into shapes first: in Inkscape, select it and use **Path › Object to Path**, then save. The letters then come through like any other shape, in their own font.
- Strokes (lines without a fill) have no area, so they are left out too. In Inkscape, **Path › Stroke to Path** turns them into shapes.
- The import report lists everything that was left out.
- A gradient becomes its first colour, a see-through fill becomes solid, and embedded pictures are left out.
- Holes in shapes (the inside of an O, a ring) follow the drawing's fill rule.

## Build

From Git Bash, run `./build.sh` in the folder above this one. It runs the unit tests, builds the WASM component, runs `plugin check` and `plugin test` (tests/*.json on the SVGs in tests/), and writes `svg-coaster.zip` (not kept in git: released zips are on the Releases page).
