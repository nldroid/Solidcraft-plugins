# SolidCraft plugins

Command plugins for the SolidCraft CAD app, written in Rust and compiled to WebAssembly components.

| Plugin | What it does |
|---|---|
| [SKÅDIS Hooks](Skadis%20hook/skadis-hooks/) | Click the back face of a part: adds IKEA SKÅDIS pegboard hooks on the 40 mm grid, with +Z as up. Fill or pick the columns and rows. It works on faces with slanted, stepped or curvy top edges, and every count and size becomes a design parameter. |
| [Snap Fit Pins](Snap%20fits/snap-fit-pins/) | Click the flat end of a round boss: cuts a snap-fit hole and makes a separate two-sided barbed pin, sized for the boss and flattened to print lying down for strength. |
| [Voronoi Holes](Voronoi/voronoi-holes/) | Click a flat face: cuts a pattern of round-cornered holes through the part (Voronoi, honeycomb, square, diamond, triangle or round), leaving a lattice of even walls and a solid border along the edges and around existing holes. |
| [SVG Coaster](Coaster/svg-coaster/) | Opens an SVG as a multi-colour coaster: every fill colour becomes its own part in a coloured top layer on a solid base, so a 3MF export keeps the colours. Circle, rounded square or the drawing's own outline; thickness and colour layer stay parameters. |

## Install

Download the zip of a plugin from [Releases](https://github.com/nldroid/Solidcraft-plugins/releases). Each plugin has its own releases, tagged `skadis-hooks-v…`, `snap-fit-pins-v…`, `voronoi-holes-v…` and `svg-coaster-v…`. In SolidCraft, open **Preferences › Plugins › Install** and pick the zip. The plugin's button appears in the **Model** ribbon; SVG Coaster is in the **Plugins** menu.

## Layout

Each plugin follows the same layout:

```
<Plugin folder>/
  build.sh           build, check, test and zip
  <id>-src/          Rust crate: src/lib.rs (the command), wit/plugin.wit (the host interface)
  <id>/              the plugin itself: plugin.json, <id>.wasm, icons/, and its README.md
                     (beside plugin.json, where the community plugin list looks for it)
  images/            the README's pictures
  <id>/tests/        test cases (*.json) and the test designs (*.sc) they run on
  <id>.zip           the installable plugin (built, not in git; see Releases)
```

## Building

You need:

- Rust with the `wasm32-unknown-unknown` target: `rustup target add wasm32-unknown-unknown`
- [`wasm-tools`](https://github.com/bytecodealliance/wasm-tools): `cargo install wasm-tools`
- SolidCraft, for `solidcraft-cli` (`build.sh` expects it in `C:\Program Files\SolidCraft`)

Then, from Git Bash in a plugin folder:

```sh
./build.sh
```

This script:

1. runs the Rust unit tests;
2. builds the wasm and wraps it as a component;
3. runs `solidcraft-cli plugin check`;
4. runs every test case with `solidcraft-cli plugin test --require-cases`;
5. writes the zip.

Test output goes to `test-out/`, which git ignores.

## License

MIT
