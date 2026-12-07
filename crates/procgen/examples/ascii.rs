use map_core::AreaKind;
fn main() {
    let seed: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let p = procgen::Params { seed, ..Default::default() };
    let g = procgen::generate(&p).unwrap();
    let step = 64.0;
    let (w, h) = ((p.cols as f32 * p.cell_size / step) as i32, (p.rows as f32 * p.cell_size / step) as i32);
    for y in (0..h).rev() {
        let mut line = String::new();
        for x in 0..w {
            let pt = map_core::Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * step;
            line.push(match g.doc.area_at(pt) {
                None => ' ',
                Some(a) => match a.kind {
                    AreaKind::TSpawn => 'T', AreaKind::CtSpawn => 'C', AreaKind::BombsiteA => 'A', AreaKind::BombsiteB => 'B', AreaKind::BombsiteC => 'c', AreaKind::BombsiteD => 'd',
                    AreaKind::Open => 'o', AreaKind::Room => 'r', AreaKind::Corridor => (b'0' + (a.floor_z / 16.0) as u8) as char,
                },
            });
        }
        println!("{line}");
    }
    println!("{} areas, {} openings; {}", g.doc.areas.len(), g.doc.connections.len(), g.report.summary());
}
