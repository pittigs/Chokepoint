//! Procedural layouts for defusal maps: a T spawn, a CT spawn, two to four
//! bombsites, a mid area, side rooms and the corridors between them.
//!
//! The map is planned on a coarse grid of cells. Spawns, bombsites and rooms are
//! rectangles of cells; corridors are single cells carved by randomized
//! shortest paths between them. Several candidate plans are generated from one
//! seed and the one with the best timings wins (CT reaches the sites first, the
//! T routes to the sites are similar). The plan is then turned into ordinary
//! areas and openings of a [`MapDocument`], so it can be edited by hand.

mod rng;

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, VecDeque};

use map_core::geometry::distance_to_segment;
use map_core::{
    classnames, metrics, AreaId, AreaKind, Connection, ConnectionId, ConnectionKind, MapDocument, Vec2,
};
use rng::Rng;

/// Floor heights are multiples of this, so every step is walkable without stairs.
pub const LEVEL_STEP: f32 = 16.0;
const _: () = assert!(LEVEL_STEP <= metrics::STEP_HEIGHT);

#[derive(Debug, Clone, PartialEq)]
pub struct Params {
    pub seed: u64,
    /// Grid size in cells. Rows run from the T side (y = 0) to the CT side.
    pub cols: i32,
    pub rows: i32,
    /// Cell edge length in Hammer units.
    pub cell_size: f32,
    pub corridor_width: f32,
    pub corridor_height: f32,
    /// Side rooms in addition to spawns, sites and mid.
    pub extra_rooms: u32,
    /// Extra random connections (rotations, flanks) on top of the main lanes.
    pub extra_routes: u32,
    /// Raise some areas by one or two 16-unit steps.
    pub height_variation: bool,
    pub spawns_per_team: u32,
    /// Upper limit of bombsites (2..=4).
    pub max_bombsites: u32,
    /// Chance for each bombsite beyond the second, rolled once per seed.
    /// Extra sites are only built where they fit.
    pub extra_bombsite_chance: f32,
    /// Plans tried per seed; the best-balanced one is kept.
    pub candidates: u32,
}

impl Default for Params {
    fn default() -> Self {
        let (cols, rows) = MapSize::Medium.grid();
        Self {
            seed: 1,
            cols,
            rows,
            cell_size: 320.0,
            corridor_width: 128.0,
            corridor_height: 144.0,
            extra_rooms: 4,
            extra_routes: 2,
            height_variation: true,
            spawns_per_team: 5,
            max_bombsites: 4,
            extra_bombsite_chance: 0.3,
            candidates: 24,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl MapSize {
    pub const ALL: [MapSize; 3] = [MapSize::Small, MapSize::Medium, MapSize::Large];

    pub fn label(self) -> &'static str {
        match self {
            MapSize::Small => "Small",
            MapSize::Medium => "Medium",
            MapSize::Large => "Large",
        }
    }

    /// (cols, rows)
    pub fn grid(self) -> (i32, i32) {
        match self {
            MapSize::Small => (9, 11),
            MapSize::Medium => (11, 13),
            MapSize::Large => (13, 16),
        }
    }
}

/// Approximate run times (seconds, room center to room center) to one bombsite.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SiteTimes {
    pub letter: char,
    pub from_t: f32,
    pub from_ct: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub sites: Vec<SiteTimes>,
    /// Bombsites the seed asked for; `sites.len()` is smaller if they didn't fit.
    pub requested_sites: u32,
    /// Index of the winning candidate.
    pub candidate: u32,
}

impl Report {
    pub fn summary(&self) -> String {
        let mut s = self
            .sites
            .iter()
            .map(|t| format!("{}: T {:.1}s / CT {:.1}s", t.letter, t.from_t, t.from_ct))
            .collect::<Vec<_>>()
            .join(" · ");
        if (self.sites.len() as u32) < self.requested_sites {
            s += &format!(" ({} of {} sites fit)", self.sites.len(), self.requested_sites);
        }
        s
    }
}

const SITE_LETTERS: [char; 4] = ['A', 'B', 'C', 'D'];
const MISSING_SITE_PENALTY: f32 = 15.0;

pub struct Generated {
    pub doc: MapDocument,
    pub report: Report,
}

/// Generates a map. Deterministic for a given `params`. Returns `None` if no
/// candidate plan could be built (grid too small for the requested rooms).
pub fn generate(params: &Params) -> Option<Generated> {
    // The site count belongs to the seed, not to a candidate, so the balance
    // scoring can't quietly prefer two-site layouts.
    let mut seed_rng = Rng::new(params.seed ^ 0x5173_B0B5_17E5);
    let max_sites = params.max_bombsites.clamp(2, 4);
    let mut sites = 2;
    while sites < max_sites && seed_rng.chance(params.extra_bombsite_chance) {
        sites += 1;
    }

    let mut best: Option<(f32, u32, Plan)> = None;
    for i in 0..params.candidates.max(1) {
        let mut rng = Rng::new(params.seed.wrapping_add((i as u64).wrapping_mul(0xD1B5_4A32_D192_ED03)));
        let Some(plan) = Plan::generate(&mut rng, params, sites) else { continue };
        // A missing site costs about as much as one site that T reaches first,
        // so a cramped extra site loses to a balanced layout without it.
        let missing = sites as usize - plan.sites().len();
        let score = plan.score() + missing as f32 * MISSING_SITE_PENALTY;
        if best.as_ref().is_none_or(|(s, _, _)| score < *s) {
            best = Some((score, i, plan));
        }
    }
    let (_, candidate, plan) = best?;
    let to_seconds = |cells: Option<u32>| cells.unwrap_or(0) as f32 * params.cell_size / metrics::RUN_SPEED;
    let (t, ct) = (plan.find(Role::TSpawn).unwrap(), plan.find(Role::CtSpawn).unwrap());
    let report = Report {
        sites: plan
            .sites()
            .into_iter()
            .enumerate()
            .map(|(i, s)| SiteTimes {
                letter: SITE_LETTERS[i],
                from_t: to_seconds(plan.distance(t, s)),
                from_ct: to_seconds(plan.distance(ct, s)),
            })
            .collect(),
        requested_sites: sites,
        candidate,
    };
    Some(Generated { doc: plan.build(params), report })
}

// ---------------------------------------------------------------------------
// Plan (grid level)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    TSpawn,
    CtSpawn,
    /// Bombsite by letter index (0 = A).
    Site(u8),
    Mid,
    Room,
}

#[derive(Debug, Clone)]
struct Region {
    role: Role,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    /// No ceiling (courtyard / outdoor).
    open_air: bool,
    /// Floor height in [`LEVEL_STEP`]s.
    level: i32,
    height: f32,
    alive: bool,
}

impl Region {
    /// Overlap test with `other` grown by `margin` cells on every side.
    fn touches(&self, other: &Region, margin: i32) -> bool {
        self.x < other.x + other.w + margin
            && other.x - margin < self.x + self.w
            && self.y < other.y + other.h + margin
            && other.y - margin < self.y + self.h
    }

    /// Routes may pass through rooms but never through spawns or bombsites.
    fn pass_through(&self) -> bool {
        matches!(self.role, Role::Mid | Role::Room)
    }

    fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    Empty,
    Region(usize),
    Corridor,
}

#[derive(Debug, Clone, Copy)]
enum Goal {
    Region(usize),
    /// Anything already connected (a corridor or a linked region).
    Network,
}

/// East, north, west, south.
const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

#[derive(Debug, Clone)]
struct Plan {
    cols: i32,
    rows: i32,
    cells: Vec<Cell>,
    regions: Vec<Region>,
    /// Walkable links between adjacent cells of different areas, `(lo, hi)` cell indices.
    links: BTreeSet<(usize, usize)>,
}

impl Plan {
    fn generate(rng: &mut Rng, p: &Params, sites: u32) -> Option<Plan> {
        let (cols, rows) = (p.cols.max(7), p.rows.max(9));
        let mut plan = Plan {
            cols,
            rows,
            cells: vec![Cell::Empty; (cols * rows) as usize],
            regions: Vec::new(),
            links: BTreeSet::new(),
        };
        let level = |rng: &mut Rng| if p.height_variation { rng.range(0, 2) } else { 0 };
        let region = |role, x, y, w, h, open_air, level, height| Region {
            role,
            x,
            y,
            w,
            h,
            open_air,
            level,
            height,
            alive: true,
        };

        // Spawns at the short ends, sites on the CT half, one per side.
        let mid_x = cols / 2 - 1;
        let t = plan.place(region(Role::TSpawn, mid_x + rng.range(-1, 1), 0, 3, 2, false, 0, 256.0))?;
        let ct_level = level(rng);
        let ct = plan.place(region(Role::CtSpawn, mid_x + rng.range(-1, 1), rows - 2, 3, 2, false, ct_level, 256.0))?;
        let (left, right) = (rng.range(0, 1), cols - 3 - rng.range(0, 1));
        let (ax, bx) = if rng.chance(0.5) { (left, right) } else { (right, left) };
        let (ay, by) = (rows - 7 + rng.range(0, 1), rows - 7 + rng.range(0, 1));
        let (la, lb) = (level(rng), level(rng));
        plan.place(region(Role::Site(0), ax, ay, 3, 3, false, la, 288.0))?;
        plan.place(region(Role::Site(1), bx, by, 3, 3, false, lb, 288.0))?;

        // Extra sites (C, D) on the CT half like A and B, if they fit.
        for letter in 2..sites as u8 {
            for _ in 0..40 {
                let (w, h) = rng.pick(&[(3, 3), (3, 2), (2, 3)]);
                let x = rng.range(0, cols - w);
                let y = rng.range(rows / 2 - 1, rows - 3 - h);
                let l = level(rng);
                if plan.place(region(Role::Site(letter), x, y, w, h, false, l, 288.0)).is_some() {
                    break;
                }
            }
        }
        let sites = plan.sites();

        // Mid: somewhere in the middle band, if it fits.
        let mut mid = None;
        for _ in 0..30 {
            let (w, h) = (rng.range(2, 3), 2);
            let x = cols / 2 - w / 2 + rng.range(-1, 1);
            let y = rows / 2 - 1 + rng.range(-1, 1);
            let l = level(rng);
            if let Some(m) = plan.place(region(Role::Mid, x, y, w, h, true, l, 320.0)) {
                mid = Some(m);
                break;
            }
        }

        // Side rooms anywhere they fit.
        let mut placed = 0;
        for _ in 0..p.extra_rooms * 25 {
            if placed >= p.extra_rooms {
                break;
            }
            let (w, h) = rng.pick(&[(2, 2), (3, 2), (2, 3), (2, 2)]);
            let (x, y) = (rng.range(0, cols - w), rng.range(2, rows - 2 - h));
            let open_air = rng.chance(0.4);
            let height = if open_air { 320.0 } else { rng.pick(&[192.0, 224.0, 256.0]) };
            let l = level(rng);
            if plan.place(region(Role::Room, x, y, w, h, open_air, l, height)).is_some() {
                placed += 1;
            }
        }

        // Main lanes.
        for &s in &sites {
            plan.route(rng, t, Goal::Region(s), &[])?;
        }
        match mid {
            Some(m) => {
                plan.route(rng, t, Goal::Region(m), &[])?;
                plan.route(rng, m, Goal::Region(ct), &[])?;
            }
            None => plan.route(rng, t, Goal::Region(ct), &[])?,
        }
        for &s in &sites {
            plan.route(rng, ct, Goal::Region(s), &[])?;
        }

        // Hook up side rooms the lanes missed; give dead ends a second exit.
        for r in 0..plan.regions.len() {
            if plan.regions[r].role != Role::Room {
                continue;
            }
            if plan.exits(r).is_empty() && plan.route(rng, r, Goal::Network, &[]).is_none() {
                plan.remove_region(r);
                continue;
            }
            let exits = plan.exits(r);
            if exits.len() < 2 {
                let _ = plan.route(rng, r, Goal::Network, &exits);
            }
        }

        // Extra connectors between random rooms/sites/mid.
        let targets: Vec<usize> = (0..plan.regions.len())
            .filter(|&r| plan.regions[r].alive && !matches!(plan.regions[r].role, Role::TSpawn | Role::CtSpawn))
            .collect();
        for _ in 0..p.extra_routes {
            if targets.len() < 2 {
                break;
            }
            let from = rng.pick(&targets);
            let to = rng.pick(&targets);
            if from != to {
                let _ = plan.route(rng, from, Goal::Region(to), &[]);
            }
        }
        Some(plan)
    }

    fn idx(&self, x: i32, y: i32) -> usize {
        (y * self.cols + x) as usize
    }

    fn xy(&self, i: usize) -> (i32, i32) {
        (i as i32 % self.cols, i as i32 / self.cols)
    }

    fn neighbor(&self, i: usize, dir: usize) -> Option<usize> {
        let (x, y) = self.xy(i);
        let (nx, ny) = (x + DIRS[dir].0, y + DIRS[dir].1);
        (nx >= 0 && ny >= 0 && nx < self.cols && ny < self.rows).then(|| self.idx(nx, ny))
    }

    fn find(&self, role: Role) -> Option<usize> {
        self.regions.iter().position(|r| r.alive && r.role == role)
    }

    /// Bombsite regions in letter order. Letters are always contiguous (A, B, ...).
    fn sites(&self) -> Vec<usize> {
        (0..4u8).map_while(|i| self.find(Role::Site(i))).collect()
    }

    /// Places a region if it is inside the grid and keeps one free cell to
    /// every other region (so corridors can always run between rooms).
    fn place(&mut self, r: Region) -> Option<usize> {
        if r.x < 0 || r.y < 0 || r.x + r.w > self.cols || r.y + r.h > self.rows {
            return None;
        }
        if self.regions.iter().any(|o| o.alive && o.touches(&r, 1)) {
            return None;
        }
        let id = self.regions.len();
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                let i = self.idx(x, y);
                self.cells[i] = Cell::Region(id);
            }
        }
        self.regions.push(r);
        Some(id)
    }

    fn remove_region(&mut self, r: usize) {
        self.regions[r].alive = false;
        for c in &mut self.cells {
            if *c == Cell::Region(r) {
                *c = Cell::Empty;
            }
        }
        let cells = &self.cells;
        self.links.retain(|&(a, b)| cells[a] != Cell::Empty && cells[b] != Cell::Empty);
    }

    /// Cells outside region `r` that link into it.
    fn exits(&self, r: usize) -> Vec<usize> {
        let inside = |c: usize| self.cells[c] == Cell::Region(r);
        self.links
            .iter()
            .filter_map(|&(a, b)| match (inside(a), inside(b)) {
                (true, false) => Some(b),
                (false, true) => Some(a),
                _ => None,
            })
            .collect()
    }

    fn linked_regions(&self) -> Vec<bool> {
        let mut linked = vec![false; self.regions.len()];
        for &(a, b) in &self.links {
            for c in [a, b] {
                if let Cell::Region(r) = self.cells[c] {
                    linked[r] = true;
                }
            }
        }
        linked
    }

    /// Carves a randomized cheapest path from region `from` to `goal`, turning
    /// empty cells into corridor and recording the links along it.
    fn route(&mut self, rng: &mut Rng, from: usize, goal: Goal, blocked: &[usize]) -> Option<()> {
        const NO_DIR: usize = 4;
        let n = self.cells.len();
        let noise: Vec<u32> = (0..n).map(|_| rng.below(90)).collect();
        let linked = self.linked_regions();
        let is_goal = |c: usize| match (goal, self.cells[c]) {
            (Goal::Region(t), Cell::Region(r)) => r == t,
            (Goal::Network, Cell::Corridor) => true,
            (Goal::Network, Cell::Region(r)) => r != from && linked[r],
            _ => false,
        };
        let passable = |c: usize| {
            !blocked.contains(&c)
                && match self.cells[c] {
                    Cell::Empty | Cell::Corridor => true,
                    Cell::Region(r) => r == from || is_goal(c) || self.regions[r].pass_through(),
                }
        };

        // Dijkstra over (cell, arrival direction) so turns can cost extra.
        let state = |c: usize, d: usize| c * 5 + d;
        let mut dist = vec![u32::MAX; n * 5];
        let mut prev = vec![usize::MAX; n * 5];
        let mut heap = BinaryHeap::new();
        for c in 0..n {
            if self.cells[c] == Cell::Region(from) {
                dist[state(c, NO_DIR)] = 0;
                heap.push(Reverse((0u32, state(c, NO_DIR))));
            }
        }
        let mut end = None;
        while let Some(Reverse((d, s))) = heap.pop() {
            if d > dist[s] {
                continue;
            }
            let (c, dir) = (s / 5, s % 5);
            if is_goal(c) {
                end = Some(s);
                break;
            }
            for nd in 0..4 {
                let Some(nc) = self.neighbor(c, nd) else { continue };
                if !passable(nc) {
                    continue;
                }
                let mut cost = match self.cells[nc] {
                    Cell::Empty => 100 + noise[nc],
                    Cell::Corridor => 55,
                    Cell::Region(r) if r == from => 0,
                    Cell::Region(_) => 40,
                };
                if matches!(self.cells[nc], Cell::Empty | Cell::Corridor) && dir != NO_DIR && dir != nd {
                    cost += 60;
                }
                let ns = state(nc, nd);
                if d + cost < dist[ns] {
                    dist[ns] = d + cost;
                    prev[ns] = s;
                    heap.push(Reverse((d + cost, ns)));
                }
            }
        }

        let mut path = Vec::new();
        let mut s = end?;
        while s != usize::MAX {
            path.push(s / 5);
            s = prev[s];
        }
        path.reverse();
        for w in path.windows(2) {
            let (a, b) = (w[0], w[1]);
            let same_region = matches!((self.cells[a], self.cells[b]), (Cell::Region(x), Cell::Region(y)) if x == y);
            if !same_region {
                self.links.insert((a.min(b), a.max(b)));
            }
        }
        for &c in &path {
            if self.cells[c] == Cell::Empty {
                self.cells[c] = Cell::Corridor;
            }
        }
        Some(())
    }

    /// Walkable neighbors: linked cells and adjacent cells of the same region.
    fn adjacency(&self) -> Vec<Vec<usize>> {
        let mut adj = vec![Vec::new(); self.cells.len()];
        for &(a, b) in &self.links {
            adj[a].push(b);
            adj[b].push(a);
        }
        for c in 0..self.cells.len() {
            if let Cell::Region(r) = self.cells[c] {
                for d in 0..4 {
                    if let Some(nc) = self.neighbor(c, d) {
                        if self.cells[nc] == Cell::Region(r) {
                            adj[c].push(nc);
                        }
                    }
                }
            }
        }
        adj
    }

    /// Path length in cells between the centers of two regions.
    fn distance(&self, from: usize, to: usize) -> Option<u32> {
        let adj = self.adjacency();
        let (fx, fy) = self.regions[from].center();
        let (tx, ty) = self.regions[to].center();
        let (start, goal) = (self.idx(fx, fy), self.idx(tx, ty));
        let mut dist = vec![u32::MAX; self.cells.len()];
        dist[start] = 0;
        let mut queue = VecDeque::from([start]);
        while let Some(c) = queue.pop_front() {
            if c == goal {
                return Some(dist[c]);
            }
            for &nc in &adj[c] {
                if dist[nc] == u32::MAX {
                    dist[nc] = dist[c] + 1;
                    queue.push_back(nc);
                }
            }
        }
        None
    }

    /// Lower is better: CT should reach each site a few cells before T, and the
    /// T routes to the sites should take about the same time.
    fn score(&self) -> f32 {
        let (t, ct) = (self.find(Role::TSpawn).unwrap(), self.find(Role::CtSpawn).unwrap());
        let d = |x, y| self.distance(x, y).map_or(1000.0, |v| v as f32);
        let sites = self.sites();
        let from_t: Vec<f32> = sites.iter().map(|&s| d(t, s)).collect();
        let from_ct: Vec<f32> = sites.iter().map(|&s| d(ct, s)).collect();
        let spread = |v: &[f32]| {
            v.iter().copied().fold(f32::MIN, f32::max) - v.iter().copied().fold(f32::MAX, f32::min)
        };
        const CT_LEAD: f32 = 4.0;
        let late_ct: f32 = from_t.iter().zip(&from_ct).map(|(t, c)| (c - t + CT_LEAD).max(0.0)).sum();
        let corridors = self.cells.iter().filter(|c| **c == Cell::Corridor).count() as f32;
        spread(&from_t) * 1.5 + late_ct * 2.0 + spread(&from_ct) * 0.5
            // Mildly prefer layouts that use more of the grid.
            - corridors * 0.05
    }

    /// Floor level per cell. Regions keep their level; corridors are smoothed
    /// between them so that linked cells differ by at most one step.
    fn levels(&self) -> Vec<i32> {
        let mut level: Vec<i32> = self
            .cells
            .iter()
            .map(|c| match c {
                Cell::Region(r) => self.regions[*r].level,
                _ => 0,
            })
            .collect();
        let mut links_of = vec![Vec::new(); self.cells.len()];
        for &(a, b) in &self.links {
            links_of[a].push(b);
            links_of[b].push(a);
        }
        let corridors: Vec<usize> = (0..self.cells.len()).filter(|&c| self.cells[c] == Cell::Corridor).collect();
        for _ in 0..30 {
            for &c in &corridors {
                if !links_of[c].is_empty() {
                    let sum: i32 = links_of[c].iter().map(|&o| level[o]).sum();
                    level[c] = (sum as f32 / links_of[c].len() as f32).round() as i32;
                }
            }
        }
        // Region levels are 0..=2, so level 1 is always within a step of both.
        for _ in 0..10 {
            let mut fixed = true;
            for &(a, b) in &self.links {
                if (level[a] - level[b]).abs() > 1 {
                    fixed = false;
                    let c = if self.cells[a] == Cell::Corridor { a } else { b };
                    level[c] = 1;
                }
            }
            if fixed {
                break;
            }
        }
        level
    }

    // -----------------------------------------------------------------------
    // Plan → MapDocument

    fn build(&self, p: &Params) -> MapDocument {
        let cs = p.cell_size;
        let cw = p.corridor_width.clamp(64.0, cs);
        let levels = self.levels();
        let mut doc = MapDocument::new("generated");
        let mut cell_area: Vec<Option<AreaId>> = vec![None; self.cells.len()];

        let mut room_no = 0;
        for (ri, r) in self.regions.iter().enumerate().filter(|(_, r)| r.alive) {
            let (kind, name) = match r.role {
                Role::TSpawn => (AreaKind::TSpawn, "T Spawn".to_owned()),
                Role::CtSpawn => (AreaKind::CtSpawn, "CT Spawn".to_owned()),
                Role::Site(i) => {
                    let kind = AreaKind::BOMBSITES[i as usize];
                    (kind, kind.label().to_owned())
                }
                Role::Mid => (AreaKind::Open, "Mid".to_owned()),
                Role::Room => {
                    room_no += 1;
                    if r.open_air {
                        (AreaKind::Open, format!("Courtyard {room_no}"))
                    } else {
                        (AreaKind::Room, format!("Room {room_no}"))
                    }
                }
            };
            let min = Vec2::new(r.x as f32, r.y as f32) * cs;
            let max = Vec2::new((r.x + r.w) as f32, (r.y + r.h) as f32) * cs;
            let id = doc.add_rect_area(kind, min, max, r.level as f32 * LEVEL_STEP, r.height);
            doc.area_mut(id).unwrap().name = name;
            for (c, slot) in cell_area.iter_mut().enumerate() {
                if self.cells[c] == Cell::Region(ri) {
                    *slot = Some(id);
                }
            }
        }

        for c in 0..self.cells.len() {
            if self.cells[c] != Cell::Corridor {
                continue;
            }
            let mut dirs = [false; 4];
            for (d, open) in dirs.iter_mut().enumerate() {
                if let Some(nc) = self.neighbor(c, d) {
                    *open = self.links.contains(&(c.min(nc), c.max(nc)));
                }
            }
            let (x, y) = self.xy(c);
            let poly = corridor_polygon(Vec2::new(x as f32, y as f32) * cs, cs, cw, dirs);
            let id = doc.add_area(AreaKind::Corridor, poly, levels[c] as f32 * LEVEL_STEP, p.corridor_height);
            cell_area[c] = Some(id);
        }

        for &(a, b) in &self.links {
            let (Some(area_a), Some(area_b)) = (cell_area[a], cell_area[b]) else { continue };
            // `b > a`, so `b` is east of or north of `a`.
            let (ax, ay) = self.xy(a);
            let (bx, by) = self.xy(b);
            let (start, along) = if bx > ax {
                (Vec2::new(bx as f32, ay as f32) * cs, Vec2::Y)
            } else {
                (Vec2::new(ax as f32, by as f32) * cs, Vec2::X)
            };
            let mid = start + along * cs / 2.0;
            let (s0, s1) = (mid - along * cw / 2.0, mid + along * cw / 2.0);
            let (fa, fb) = (doc.area(area_a).unwrap(), doc.area(area_b).unwrap());
            let bottom = fa.floor_z.max(fb.floor_z);
            let top = fa.ceiling_z.min(fb.ceiling_z);
            for id in [area_a, area_b] {
                add_opening(&mut doc, id, s0, s1, bottom, top);
            }
        }

        let center = Vec2::new(self.cols as f32, self.rows as f32) * cs / 2.0;
        for (role, class) in [(Role::TSpawn, classnames::T_SPAWN), (Role::CtSpawn, classnames::CT_SPAWN)] {
            let Some(r) = self.find(role).map(|i| &self.regions[i]) else { continue };
            let min = Vec2::new(r.x as f32, r.y as f32) * cs;
            let max = Vec2::new((r.x + r.w) as f32, (r.y + r.h) as f32) * cs;
            let z = r.level as f32 * LEVEL_STEP;
            for pos in spawn_points(min, max, p.spawns_per_team as usize) {
                let to_center = center - pos;
                let yaw = to_center.y.atan2(to_center.x).to_degrees().round();
                doc.add_entity(class, pos.extend(z), yaw);
            }
        }
        doc
    }
}

/// Outline of a corridor cell: a `width` wide square in the middle of the cell
/// plus an arm to the cell border for every open direction (E, N, W, S).
/// Counter-clockwise, without duplicate or collinear vertices.
fn corridor_polygon(min: Vec2, cell: f32, width: f32, open: [bool; 4]) -> Vec<Vec2> {
    let max = min + Vec2::splat(cell);
    if width >= cell {
        return vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)];
    }
    let c = min + Vec2::splat(cell / 2.0);
    let h = width / 2.0;
    let v = Vec2::new;
    let mut pts = vec![v(c.x + h, c.y - h)];
    if open[0] {
        pts.extend([v(max.x, c.y - h), v(max.x, c.y + h)]);
    }
    pts.push(v(c.x + h, c.y + h));
    if open[1] {
        pts.extend([v(c.x + h, max.y), v(c.x - h, max.y)]);
    }
    pts.push(v(c.x - h, c.y + h));
    if open[2] {
        pts.extend([v(min.x, c.y + h), v(min.x, c.y - h)]);
    }
    pts.push(v(c.x - h, c.y - h));
    if open[3] {
        pts.extend([v(c.x - h, min.y), v(c.x + h, min.y)]);
    }
    simplify(pts)
}

/// Drops repeated and collinear vertices.
fn simplify(mut pts: Vec<Vec2>) -> Vec<Vec2> {
    loop {
        let n = pts.len();
        if n <= 3 {
            return pts;
        }
        let redundant = (0..n).find(|&i| {
            let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            a.distance(b) < 1e-3 || (b - a).perp_dot(c - b).abs() < 1e-3
        });
        match redundant {
            Some(i) => {
                pts.remove(i);
            }
            None => return pts,
        }
    }
}

/// Opens the segment `s0`-`s1` (which lies on one of the area's edges) between
/// the absolute heights `bottom` and `top`.
fn add_opening(doc: &mut MapDocument, id: AreaId, s0: Vec2, s1: Vec2, bottom: f32, top: f32) {
    let area = doc.area(id).unwrap();
    let found = (0..area.polygon.len()).find_map(|e| {
        let (p, q) = area.edge(e);
        let len = p.distance(q);
        let on_edge = |s| distance_to_segment(s, p, q).0 < 0.5;
        if len <= 0.0 || !on_edge(s0) || !on_edge(s1) {
            return None;
        }
        let dir = (q - p) / len;
        let (t0, t1) = ((s0 - p).dot(dir), (s1 - p).dot(dir));
        Some((e, t0.min(t1).max(0.0), (t1 - t0).abs(), len))
    });
    let Some((edge, offset, width, len)) = found else {
        debug_assert!(false, "opening {s0}-{s1} is not on an edge of {}", area.name);
        return;
    };
    let (bottom, top) = (bottom - area.floor_z, top - area.floor_z);
    let full = width >= len - 0.5 && bottom <= 0.01 && top >= area.height() - 0.01;
    doc.add_connection(Connection {
        id: ConnectionId(0),
        kind: if full { ConnectionKind::Open } else { ConnectionKind::Doorway },
        area: id,
        edge,
        offset: if full { 0.0 } else { offset },
        width: if full { len } else { width },
        bottom,
        top,
    });
}

/// Up to `n` spawn positions on a 64-unit grid inside the rectangle, nearest
/// to its center first, with room for the player hull.
fn spawn_points(min: Vec2, max: Vec2, n: usize) -> Vec<Vec2> {
    const SPACING: f32 = 64.0;
    let inset = metrics::HULL_WIDTH;
    let center = (min + max) / 2.0;
    let half = ((max - min) / 2.0 - Vec2::splat(inset)).max(Vec2::ZERO);
    let (kx, ky) = ((half.x / SPACING) as i32, (half.y / SPACING) as i32);
    let mut pts: Vec<Vec2> = (-ky..=ky)
        .flat_map(|j| (-kx..=kx).map(move |i| center + Vec2::new(i as f32, j as f32) * SPACING))
        .collect();
    pts.sort_by(|a, b| a.distance_squared(center).total_cmp(&b.distance_squared(center)));
    pts.truncate(n);
    pts
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_core::geometry::signed_area;

    fn generated(seed: u64) -> Generated {
        generate(&Params { seed, ..Params::default() }).expect("generation failed")
    }

    #[test]
    fn same_seed_same_map() {
        assert_eq!(generated(42).doc, generated(42).doc);
        assert_ne!(generated(42).doc, generated(43).doc);
    }

    #[test]
    fn many_seeds_and_sizes_produce_valid_maps() {
        for size in MapSize::ALL {
            let (cols, rows) = size.grid();
            for seed in 0..15 {
                let g = generate(&Params { seed, cols, rows, ..Params::default() })
                    .unwrap_or_else(|| panic!("{size:?} seed {seed} failed"));
                check(&g.doc);
                assert!(g.report.sites.len() >= 2);
                for s in &g.report.sites {
                    assert!(s.from_t > 0.0 && s.from_ct > 0.0, "{size:?} {seed}: {:?}", g.report);
                }
            }
        }
    }

    #[test]
    fn extra_bombsites_when_they_fit() {
        let (cols, rows) = MapSize::Large.grid();
        let mut four = 0;
        for seed in 0..10 {
            let p = Params { seed, cols, rows, extra_bombsite_chance: 1.0, ..Params::default() };
            let g = generate(&p).unwrap();
            check(&g.doc);
            assert_eq!(g.report.requested_sites, 4);
            assert!(g.report.sites.len() >= 3, "seed {seed}: {}", g.report.summary());
            four += (g.report.sites.len() == 4) as u32;
        }
        assert!(four > 0, "no large map fit four sites");
        // Never more than asked for.
        let g = generate(&Params { max_bombsites: 2, extra_bombsite_chance: 1.0, ..Params::default() }).unwrap();
        assert_eq!(g.report.sites.len(), 2);
    }

    #[test]
    fn some_default_seeds_have_extra_sites() {
        let extra = (0..30).filter(|&seed| generated(seed).report.requested_sites > 2).count();
        assert!((3..=20).contains(&extra), "{extra} of 30 seeds");
    }

    #[test]
    fn flat_option_keeps_everything_at_zero() {
        let g = generate(&Params { height_variation: false, ..Params::default() }).unwrap();
        assert!(g.doc.areas.iter().all(|a| a.floor_z == 0.0));
    }

    fn check(doc: &MapDocument) {
        let kinds: Vec<AreaKind> = doc.areas.iter().map(|a| a.kind).collect();
        let count = |k| kinds.iter().filter(|x| **x == k).count();
        for k in [AreaKind::TSpawn, AreaKind::CtSpawn, AreaKind::BombsiteA, AreaKind::BombsiteB] {
            assert_eq!(count(k), 1, "{k:?}");
        }
        // Site letters are contiguous: no D without C.
        assert!(count(AreaKind::BombsiteC) <= 1 && count(AreaKind::BombsiteD) <= count(AreaKind::BombsiteC));
        for a in &doc.areas {
            assert!(a.polygon.len() >= 4, "{}", a.name);
            assert!(signed_area(&a.polygon) > 0.0, "{} not ccw", a.name);
            assert!(a.height() >= metrics::HULL_HEIGHT);
        }
        for c in &doc.connections {
            let area = doc.area(c.area).unwrap();
            assert!(c.edge < area.polygon.len());
            let (p, q) = area.edge(c.edge);
            assert!(c.offset >= 0.0 && c.offset + c.width <= p.distance(q) + 0.01);
            assert!(c.bottom <= metrics::STEP_HEIGHT, "unwalkable step in {}", area.name);
            assert!(c.top - c.bottom >= metrics::HULL_HEIGHT, "opening too low in {}", area.name);
        }
        // Every opening has a matching opening on the neighbor's side.
        assert_eq!(doc.connections.len() % 2, 0);
        let t = doc.entities.iter().filter(|e| e.classname == classnames::T_SPAWN).count();
        let ct = doc.entities.iter().filter(|e| e.classname == classnames::CT_SPAWN).count();
        assert_eq!((t, ct), (5, 5));
        for e in &doc.entities {
            let area = doc.area_at(e.origin.truncate()).expect("spawn outside the map");
            assert!(matches!(area.kind, AreaKind::TSpawn | AreaKind::CtSpawn));
            assert_eq!(area.floor_z, e.origin.z);
        }
    }

    #[test]
    fn corridor_shapes() {
        let s = |open| corridor_polygon(Vec2::ZERO, 256.0, 128.0, open);
        assert_eq!(s([true, false, true, false]).len(), 4); // straight
        assert_eq!(s([true, true, false, false]).len(), 6); // L
        assert_eq!(s([true, true, true, false]).len(), 8); // T
        assert_eq!(s([true; 4]).len(), 12); // cross
        for open in [[true, false, false, false], [true, true, true, true], [false, true, false, true]] {
            let p = s(open);
            assert!(signed_area(&p) > 0.0);
        }
    }
}
