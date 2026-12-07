<img src="assets/icon.svg" width="64" height="64" alt="">

# Chokepoint

Created in [T3 Code](https://t3.codes).

A Counter-Strike 2 map editor: draw the layout top-down, then walk through it in
first person to design it, and export a `.vmap` for the CS2 Workshop Tools.
See [docs/PLAN.md](docs/PLAN.md) for the full plan.

Not affiliated with or endorsed by Valve. Counter-Strike is a trademark of Valve Corporation.
Chokepoint never ships Valve assets; props are read from your own CS2 install.

## Run

```sh
cargo run -p editor        # the editor
cargo test --workspace     # all tests
```

First build compiles Bevy and takes a while.

## Procedural maps

**Generate map** in the side panel builds a full defusal layout: T and CT spawn,
bombsites A and B (sometimes also C and D, see *Max bombsites* / *Extra site chance*), mid, side rooms and the corridors between them, with spawn points
and walkable 16-unit height steps. *🎲 New map* rolls a seed; *Regenerate* reuses the
current seed and settings (size, cell size, rooms, extra routes, corridor size).
Each seed tries several candidate layouts and keeps the best-balanced one (CT reaches
the sites first, T routes to all sites take about as long). The result is ordinary
areas and openings, so it can be edited by hand; `Ctrl+Z` brings back the old map.

```sh
cargo run -p procgen --example ascii -- 42   # preview seed 42 in the terminal
```

## Controls

| Layout (top-down) | |
|---|---|
| Left drag | draw area / move selected area (depends on tool) |
| Right / middle drag, wheel | pan, zoom |
| `1`–`6` | Select, Draw area, Doorway, Open edge, T spawn, CT spawn |
| `Del`, `Ctrl+Z`, `Ctrl+Y`, `Ctrl+S` | delete, undo, redo, save |
| `Tab` | switch to first person |

| First person | |
|---|---|
| WASD, mouse | move, look |
| Space / Ctrl / Shift | jump / crouch / walk |
| `V` (+ `Q`/`E`) | noclip (down / up) |
| `Esc` / click | free / capture mouse |
| `Tab` | back to layout |

## Layout

| Crate | Purpose |
|---|---|
| `map_core` | Map document, geometry, undo/redo, CS2 player metrics |
| `blockout` | Areas → floors/walls/ceilings, OBJ export |
| `procgen` | Procedural defusal layouts (spawns, two bombsites, mid, rooms, corridors) |
| `kv3` | KeyValues3 text reader/writer |
| `vmap_export` | `.vmap` export (schema **unverified** until tested in Hammer) |
| `cs2_assets` | Find CS2, read VPK archives, extract props |
| `editor` | Bevy + egui app |
