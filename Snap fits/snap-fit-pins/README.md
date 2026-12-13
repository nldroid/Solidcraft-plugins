# Snap Fit Pins (SolidCraft plugin)

Click the flat end of a round boss. The plugin cuts a snap-fit hole into it and makes a separate two-sided barbed pin to join it to a mating part. The pin is sized for the boss and flattened, so it prints lying down for strength.

![Four bosses with snap-fit holes, and their four barbed pins lying flat for printing](../images/snap-pin.png)

**Download:** get `snap-fit-pins.zip` from the [Snap Fit Pins releases](https://github.com/nldroid/Solidcraft-plugins/releases?q=snap-fit-pins&expanded=true), then in SolidCraft open **Preferences › Plugins › Install** and pick it.

## Use

1. **Hole + pin** on the first part: cuts the hole and makes the pin.
2. **Hole for the last pin** on the mating part: cuts a hole that fits the same pin.
3. **Hole only** cuts a hole sized from the face, without making a pin.

| Option | Meaning |
|---|---|
| Clearance | Gap between pin and hole, per side. 0.20 mm suits most FDM printers. |
| Pin material | PLA, PETG, ABS/ASA or nylon. Sets how far the prongs may bend, and so how long they are. |
| Pin diameter | Sized from the boss, or a fixed diameter. |

## Build

From Git Bash, run `./build.sh` in the folder above this one. It runs the unit tests, builds and checks the plugin, runs the test cases, and writes `snap-fit-pins.zip` (not kept in git: released zips are on the Releases page). See the [main README](../../README.md) for what you need installed.
