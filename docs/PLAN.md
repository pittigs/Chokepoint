# Chokepoint — Plan

A desktop editor (Rust + Bevy) for Counter-Strike 2 maps:
draw the layout top-down in 2D, walk through it in first person to design it,
place real CS2 props, and export a `.vmap` that loads in CS2 (via the CS2 Workshop Tools).

## Decisions

| Topic | Decision |
|---|---|
| Output | Must be loadable in CS2 → export `.vmap`, compile with Valve's `resourcecompiler` |
| Stack | Rust + Bevy, `bevy_egui` for UI |
| Props | Real CS2 props, extracted locally from the user's own CS2 install (never redistributed) |

## Core idea

The 2D plan and the 3D world are two views of **one** map document. Toggle with `Tab`;
edits in either view are reflected in the other.

```
                ┌──────────── MapDocument (single source of truth) ────────────┐
                │ Areas · Connections · Meshes · Entities · Props · Materials   │
                └──────┬──────────────────┬───────────────────┬────────────────┘
                       │                  │                   │
                2D Layout View    Blockout Generator     VMAP Exporter ──► resourcecompiler ──► CS2
                       │                  │
                       └── 3D First-Person View (walk, edit, place props) ──┘
                                          ▲
                              Asset Library (props/materials
                              extracted from user's CS2 → glTF/PNG cache)
```

## Architecture (Cargo workspace)

```
crates/
  map_core/      # MapDocument, commands (undo/redo), serialization (RON). No Bevy dependency.
  blockout/      # Areas + connections → half-edge polygon meshes
  kv3/           # KeyValues3 text writer (+ reader for test fixtures)
  vmap_export/   # MapDocument → .vmap (CMapWorld, CMapMesh, CMapEntity)
  cs2_assets/    # Locate CS2 install, index VPK contents, drive extraction, asset cache
  editor/        # Bevy app: 2D view, FPS view, tools, egui panels
```

Units: everything in Hammer units (1 unit ≈ 1 inch), Z-up internally; convert to Bevy's
Y-up only at the render boundary.

## Features

### 1. Layout mode (2D, top-down)
- **Areas**: polygons/rectangles snapped to grid (8/16/32/64). Properties: floor height,
  ceiling height, type (room, corridor, open, bombsite A/B, T spawn, CT spawn).
- **Connections** on shared edges: doorway, window, drop, ramp, stairs (width, sill/top height).
- Height color-coding, levels/layers filter.
- CS2 helpers: spawn → site run-time overlay (250 u/s, path over the area graph),
  sightline tool, chokepoint markers.
- Tools: draw, vertex edit, split/merge, move, set height, undo/redo.

### 2. Blockout generator
- Floors/ceilings from polygons, walls on unconnected edges, openings cut for connections,
  stairs/ramps from height differences.
- Dev-grid materials so scale is readable.
- Regenerates live; faces edited by hand are **locked** so a regeneration doesn't overwrite them.

### 3. First-person design mode
- CS2 metrics: 250 u/s run, eye 64 (crouch 46), hull 32×32×72 (crouch 54), step 18,
  jump ≈ 55 units; noclip toggle.
- Face picking → apply material, push/pull face, extrude.
- Place real props (prop_static / prop_dynamic) from a searchable thumbnail browser;
  gizmo for move/rotate/scale, snap to surface.
- Place entities: spawns (auto-fill with valid hull spacing), `func_buyzone`, `func_bomb_target`,
  lights, `env_cubemap`, `light_environment`.
- Playtest: run timer, peek/angle visualization; grenade arc preview later.

### 4. Real CS2 props
- Find CS2 via Steam registry + `libraryfolders.vdf`.
- Index `game/csgo/pak01_dir.vpk` (VPK reader in Rust — simple format).
- Decompile `vmdl_c` / `vmat_c` / `vtex_c` → glTF + PNG into a local cache, using
  **Source 2 Viewer CLI (ValveResourceFormat)** as an external tool at first.
  A native Rust decoder can replace it later if needed.
- In the editor props render from the cache; in the export they're referenced by their
  original path (e.g. `models/props/de_dust/.../crate.vmdl`), so CS2 uses the real asset.
- Materials likewise: preview from cache, export the `.vmat` path.

### 5. Export & build
- Write `.vmap` as **KV3 text**: `CMapWorld` → `CMapMesh` (CDmePolygonMesh half-edge data:
  vertices, faces, edges, UVs, materials) + `CMapEntity` children.
- Write into `content/csgo_addons/<addon>/maps/`.
- "Build & Play": run `resourcecompiler` on the map, then launch
  `cs2.exe -tools`/`+map <name>` (exact flags verified in M1).
- Fallback export: OBJ + entity list (for manual import) if a `.vmap` feature isn't supported yet.

## Risks

| Risk | Mitigation |
|---|---|
| `.vmap` / polygon mesh schema is undocumented | M1 spike: diff Hammer-saved maps, golden-file tests, open result in Hammer before building UI |
| Prop decompilation tool changes / breaks | Isolate behind `cs2_assets` trait; cache results; pin tool version |
| Mesh topology errors crash Hammer/compiler | Validate half-edge mesh (manifold, closed, consistent winding) before export |
| Asset licensing | Only extract from the user's install at runtime; never ship Valve assets |

## Milestones

1. **M1 — Export spike (go/no-go).** Save simple maps in Hammer as text KV3, study them, write
   a KV3 writer and emit a one-room `.vmap` with a T and CT spawn → compiles and loads in CS2.
2. **M2 — Core + 2D editor.** `map_core`, RON save/load, undo/redo, 2D area/connection tools.
3. **M3 — Blockout generator.** Areas → meshes, live rebuild, exported via M1 path.
4. **M4 — First-person mode.** CS2 movement + collision, 2D ↔ 3D toggle.
5. **M5 — 3D editing.** Face picking, materials, push/pull, entity placement.
6. **M6 — Real props.** CS2 locator, VPK index, extraction cache, prop browser, placement, export.
7. **M7 — Gameplay helpers.** Timings, sightlines, spawn/bombsite validation.
8. **M8 — Build & Play.** One-click compile + launch.

## Prerequisites (user machine)
- CS2 installed via Steam **plus** "Counter-Strike 2 Workshop Tools" (DLC, free) —
  provides Hammer and `resourcecompiler`.
- Rust toolchain (present: rustc 1.99.1).
