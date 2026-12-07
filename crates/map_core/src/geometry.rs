//! 2D polygon helpers for the layout.

use glam::Vec2;

/// Shoelace formula. Positive for counter-clockwise polygons.
pub fn signed_area(poly: &[Vec2]) -> f32 {
    let n = poly.len();
    (0..n)
        .map(|i| poly[i].perp_dot(poly[(i + 1) % n]))
        .sum::<f32>()
        * 0.5
}

pub fn make_ccw(poly: &mut [Vec2]) {
    if signed_area(poly) < 0.0 {
        poly.reverse();
    }
}

/// Even-odd ray casting. Points exactly on an edge may go either way.
pub fn point_in_polygon(p: Vec2, poly: &[Vec2]) -> bool {
    let n = poly.len();
    let mut inside = false;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Distance from `p` to segment `a`-`b`, and the parameter `t` (0..=1) of the closest point.
pub fn distance_to_segment(p: Vec2, a: Vec2, b: Vec2) -> (f32, f32) {
    let ab = b - a;
    let len2 = ab.length_squared();
    let t = if len2 > 0.0 { ((p - a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    ((a + ab * t).distance(p), t)
}

/// Ear-clipping triangulation of a simple counter-clockwise polygon.
/// Returns index triples into `poly`, counter-clockwise.
pub fn triangulate(poly: &[Vec2]) -> Vec<[u32; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if signed_area(poly) < 0.0 {
        idx.reverse();
    }
    let mut tris = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let (ip, ic, inx) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (poly[ip], poly[ic], poly[inx]);
            // convex corner?
            if (b - a).perp_dot(c - b) <= 1e-6 {
                continue;
            }
            // no other vertex inside the candidate ear
            let blocked = idx.iter().any(|&k| {
                k != ip && k != ic && k != inx && point_in_triangle(poly[k], a, b, c)
            });
            if blocked {
                continue;
            }
            tris.push([ip as u32, ic as u32, inx as u32]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            // Degenerate input (collinear points or self-intersection): fall back to a fan.
            break;
        }
    }
    for i in 1..idx.len().saturating_sub(1) {
        tris.push([idx[0] as u32, idx[i] as u32, idx[i + 1] as u32]);
    }
    tris
}

fn point_in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let d1 = (b - a).perp_dot(p - a);
    let d2 = (c - b).perp_dot(p - b);
    let d3 = (a - c).perp_dot(p - c);
    d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l_shape() -> Vec<Vec2> {
        // Concave L, counter-clockwise.
        vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(200.0, 0.0),
            Vec2::new(200.0, 100.0),
            Vec2::new(100.0, 100.0),
            Vec2::new(100.0, 200.0),
            Vec2::new(0.0, 200.0),
        ]
    }

    #[test]
    fn area_sign() {
        let mut p = l_shape();
        assert_eq!(signed_area(&p), 30000.0);
        p.reverse();
        assert!(signed_area(&p) < 0.0);
        make_ccw(&mut p);
        assert!(signed_area(&p) > 0.0);
    }

    #[test]
    fn concave_triangulation_covers_area() {
        let p = l_shape();
        let tris = triangulate(&p);
        assert_eq!(tris.len(), 4);
        let total: f32 = tris
            .iter()
            .map(|t| signed_area(&[p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]]))
            .sum();
        assert!((total - 30000.0).abs() < 1e-2);
        // every triangle is CCW
        for t in &tris {
            assert!(signed_area(&[p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]]) > 0.0);
        }
    }

    #[test]
    fn point_in_concave() {
        let p = l_shape();
        assert!(point_in_polygon(Vec2::new(50.0, 150.0), &p));
        assert!(!point_in_polygon(Vec2::new(150.0, 150.0), &p));
    }
}
