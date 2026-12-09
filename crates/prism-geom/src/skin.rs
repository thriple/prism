//! A skin through rows with its ends held (Loft & Sweep Controls part 2):
//! the loft leaves its first and last row along a given direction (and
//! bend), cubic across.

use prism_math::DVec3;

use crate::nurbs::{Nurbs, basis, collocation, solve, solve_many, span};
use crate::patch::NurbsSurface;

/// What a skin does at one of its two end rows. The vectors are one per
/// control point of the row: the first (and second) derivative across, as
/// [`Nurbs::field`] makes them.
#[derive(Clone, Debug, PartialEq)]
pub enum SkinEnd {
    Free,
    Tangent(Vec<DVec3>),
    Curvature(Vec<DVec3>, Vec<DVec3>),
}

impl SkinEnd {
    fn extra(&self) -> usize {
        match self {
            SkinEnd::Free => 0,
            SkinEnd::Tangent(_) => 1,
            SkinEnd::Curvature(..) => 2,
        }
    }
}

impl Nurbs {
    /// Vectors on this curve's control points that make the field `f`
    /// along it, for a derivative across a surface whose row this is (the
    /// weights' own derivatives taken as zero). Close to `f` everywhere
    /// when `f` is smooth; exact at the Greville points. None for a closed
    /// smooth curve.
    pub fn field(&self, f: &dyn Fn(f64) -> DVec3) -> Option<Vec<DVec3>> {
        if self.is_periodic() {
            return None;
        }
        let (at, rows) = collocation(self.degree(), self.knots())?;
        let weight = |t: f64| {
            let k = span(self.degree(), self.knots(), self.points().len(), t);
            let b = basis(self.degree(), self.knots(), k, t);
            (0..=self.degree())
                .map(|r| b[r] * self.weights()[k - self.degree() + r])
                .sum::<f64>()
        };
        solve(rows, at.iter().map(|t| f(*t) * weight(*t)).collect())
    }
}

impl NurbsSurface {
    /// The surface through `rows` (alike: the same degree, knots and
    /// count, none closed smooth) at `params` (rising, 0 to 1), its u along
    /// the rows and v across, and at each end free or held by `ends`.
    /// Cubic across where there are rows enough. None if it cannot be
    /// made.
    pub fn skin_ends(rows: &[Nurbs], params: &[f64], ends: [&SkinEnd; 2]) -> Option<NurbsSurface> {
        let m = rows.len();
        let first = rows.first()?;
        if m < 2
            || params.len() != m
            || params.windows(2).any(|w| w[1] <= w[0])
            || rows.iter().any(|r| {
                r.is_periodic()
                    || r.degree() != first.degree()
                    || r.knots() != first.knots()
                    || r.points().len() != first.points().len()
            })
        {
            return None;
        }
        let nu = first.points().len();
        for e in ends {
            let ok = match e {
                SkinEnd::Free => true,
                SkinEnd::Tangent(d) => d.len() == nu,
                SkinEnd::Curvature(d, a) => d.len() == nu && a.len() == nu,
            };
            if !ok {
                return None;
            }
        }
        let (e0, e1) = (ends[0].extra(), ends[1].extra());
        let n = m + e0 + e1;
        let p = (n - 1).min(3);
        let (lo, hi) = (params[0], params[m - 1]);
        // Knots by averaging the params, the held ends counted again.
        let mut list = vec![lo; e0];
        list.extend_from_slice(params);
        list.extend(std::iter::repeat_n(hi, e1));
        let mut knots = vec![lo; p + 1];
        for j in 1..n - p {
            knots.push(list[j..j + p].iter().sum::<f64>() / p as f64);
        }
        knots.extend(std::iter::repeat_n(hi, p + 1));
        // The equations: through each row, and the derivatives held.
        let mut a: Vec<Vec<f64>> = Vec::with_capacity(n);
        let mut rhs: Vec<Vec<DVec3>> = vec![Vec::with_capacity(n); 2 * nu];
        let mut push = |row: Vec<f64>, pts: &dyn Fn(usize) -> (DVec3, f64)| {
            a.push(row);
            for i in 0..nu {
                let (x, w) = pts(i);
                rhs[2 * i].push(x);
                rhs[2 * i + 1].push(DVec3::new(w, 0.0, 0.0));
            }
        };
        for (j, (r, t)) in rows.iter().zip(params).enumerate() {
            let k = span(p, &knots, n, *t);
            let b = basis(p, &knots, k, *t);
            let mut row = vec![0.0; n];
            row[k - p..=k].copy_from_slice(&b[..=p]);
            push(row, &|i| (r.points()[i] * r.weights()[i], r.weights()[i]));
            let end = if j == 0 {
                Some((ends[0], 0usize, 1.0))
            } else if j == m - 1 {
                Some((ends[1], n - 1, -1.0))
            } else {
                None
            };
            let Some((held, at, dir)) = end else { continue };
            // Toward the inside from control point `at`: `s` steps in.
            let idx = |s: usize| if dir > 0.0 { at + s } else { at - s };
            // The knot span lengths the end derivatives use.
            let gap = |s: usize| {
                if dir > 0.0 {
                    knots[p + 1 + s] - knots[1 + s]
                } else {
                    knots[n - 1 + p - s] - knots[n - 1 - s]
                }
            };
            let first_d = |s: usize| p as f64 / gap(s);
            match held {
                SkinEnd::Free => {}
                SkinEnd::Tangent(d) => {
                    let c = first_d(0) * dir;
                    let mut row = vec![0.0; n];
                    row[idx(1)] = c;
                    row[idx(0)] = -c;
                    push(row, &|i| (d[i], 0.0));
                }
                SkinEnd::Curvature(d, acc) => {
                    let c = first_d(0) * dir;
                    let mut row = vec![0.0; n];
                    row[idx(1)] = c;
                    row[idx(0)] = -c;
                    push(row, &|i| (d[i], 0.0));
                    if p < 2 {
                        return None;
                    }
                    let (fa, fb) = (first_d(0), first_d(1));
                    let f = (p - 1) as f64
                        / if dir > 0.0 {
                            knots[p + 1] - knots[2]
                        } else {
                            knots[n - 1 + p - 1] - knots[n - 1]
                        };
                    let mut row = vec![0.0; n];
                    row[idx(0)] = f * fa;
                    row[idx(1)] = -f * (fa + fb);
                    row[idx(2)] = f * fb;
                    push(row, &|i| (acc[i], 0.0));
                }
            }
        }
        let sol = solve_many(a, rhs)?;
        let mut points = Vec::with_capacity(nu * n);
        let mut weights = Vec::with_capacity(nu * n);
        for i in 0..nu {
            for j in 0..n {
                let w = sol[2 * i + 1][j].x;
                if w <= 0.0 {
                    return None;
                }
                points.push(sol[2 * i][j] / w);
                weights.push(w);
            }
        }
        NurbsSurface::new(
            [first.degree(), p],
            [first.knots().to_vec(), knots],
            [nu, n],
            points,
            weights,
            [false, false],
        )
    }

    /// A closed loft (Loft & Sweep Controls part 4): the surface through
    /// `rows` (alike) at `params` (rising, from 0, below 1) and back
    /// through the first row at 1, cubic across and as smooth at that seam
    /// as anywhere else. None if it cannot be made.
    pub fn skin_closed(rows: &[Nurbs], params: &[f64]) -> Option<NurbsSurface> {
        let n = rows.len();
        let first = rows.first()?;
        if n < 2
            || params.len() != n
            || params[0] != 0.0
            || params[n - 1] >= 1.0
            || params.windows(2).any(|w| w[1] <= w[0])
            || rows.iter().any(|r| {
                r.is_periodic() != first.is_periodic()
                    || r.degree() != first.degree()
                    || r.knots() != first.knots()
                    || r.points().len() != first.points().len()
            })
        {
            return None;
        }
        let nu = first.points().len();
        let p = 3;
        // The knots repeat each turn: knot i is at the params, a whole turn
        // added for each time round.
        let (ni, pi) = (n as isize, p as isize);
        let t = |i: isize| params[i.rem_euclid(ni) as usize] + i.div_euclid(ni) as f64;
        // An open curve over one turn and `p` spans more each way, so 0 and
        // 1 are inside it: its control point `c` is the turn's point
        // `(c - p) mod n`.
        let count = n + 3 * p;
        let knots: Vec<f64> = (0..count + p + 1).map(|k| t(k as isize - 2 * pi)).collect();
        let q = |c: usize| (c as isize - pi).rem_euclid(ni) as usize;
        // Through row j at its param, in homogeneous coordinates.
        let mut a = vec![vec![0.0; n]; n];
        for (j, row) in a.iter_mut().enumerate() {
            let k = span(p, &knots, count, params[j]);
            let b = basis(p, &knots, k, params[j]);
            for (r, v) in b.iter().enumerate().take(p + 1) {
                row[q(k - p + r)] += v;
            }
        }
        let mut rhs: Vec<Vec<DVec3>> = vec![Vec::with_capacity(n); 2 * nu];
        for r in rows {
            for i in 0..nu {
                rhs[2 * i].push(r.points()[i] * r.weights()[i]);
                rhs[2 * i + 1].push(DVec3::new(r.weights()[i], 0.0, 0.0));
            }
        }
        let sol = solve_many(a, rhs)?;
        // Each column across, cut to 0..1 (which clamps it there).
        let mut cols = Vec::with_capacity(nu);
        for i in 0..nu {
            let mut pts = Vec::with_capacity(count);
            let mut ws = Vec::with_capacity(count);
            for c in 0..count {
                let w = sol[2 * i + 1][q(c)].x;
                if w <= 0.0 {
                    return None;
                }
                pts.push(sol[2 * i][q(c)] / w);
                ws.push(w);
            }
            cols.push(Nurbs::new(p, knots.clone(), pts, ws, false)?.between(0.0, 1.0)?);
        }
        let nv = cols[0].points().len();
        let mut points = Vec::with_capacity(nu * nv);
        let mut weights = Vec::with_capacity(nu * nv);
        for c in &cols {
            points.extend_from_slice(c.points());
            weights.extend_from_slice(c.weights());
        }
        NurbsSurface::new(
            [first.degree(), p],
            [first.knots().to_vec(), cols[0].knots().to_vec()],
            [nu, nv],
            points,
            weights,
            [first.is_periodic(), false],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(y: f64, z: f64) -> Nurbs {
        Nurbs::open(
            &[
                DVec3::new(0.0, y, z),
                DVec3::new(1.0, y, z + 0.3),
                DVec3::new(2.0, y, z),
            ],
            2,
        )
        .unwrap()
    }

    /// The derivative across at (u, v), and the second, by small steps.
    fn across(s: &NurbsSurface, u: f64, v: f64) -> (DVec3, DVec3) {
        let h = 1e-4;
        let (a, b) = if v < 0.5 { (v, v + h) } else { (v - h, v) };
        let (_, _, d) = s.eval_d(u, v);
        let (_, _, da) = s.eval_d(u, a);
        let (_, _, db) = s.eval_d(u, b);
        (d, (db - da) / h)
    }

    #[test]
    fn a_skin_leaves_its_ends_as_held() {
        let rows = [row(0.0, 0.0), row(2.0, 1.0), row(4.0, 0.0)];
        let params = [0.0, 0.5, 1.0];
        let up = DVec3::new(0.0, 1.0, 3.0);
        let d0 = rows[0].field(&|_| up).unwrap();
        let back = DVec3::new(0.0, 4.0, 0.0);
        let bend = DVec3::new(0.0, 0.0, 2.0);
        let d1 = rows[2].field(&|_| back).unwrap();
        let a1 = rows[2].field(&|_| bend).unwrap();
        let s = NurbsSurface::skin_ends(
            &rows,
            &params,
            [&SkinEnd::Tangent(d0), &SkinEnd::Curvature(d1, a1)],
        )
        .unwrap();
        for u in [0.0, 0.3, 0.5, 1.0] {
            for (r, v) in rows.iter().zip(params) {
                assert!(s.eval(u, v).distance(r.eval(u)) < 1e-9, "through the rows");
            }
            let (d, _) = across(&s, u, 0.0);
            assert!(d.distance(up) < 1e-9, "{d}");
            let (d, a) = across(&s, u, 1.0);
            assert!(d.distance(back) < 1e-9, "{d}");
            assert!(a.distance(bend) < 0.02, "{a}");
        }
        // Free at both ends: still through the rows.
        let free =
            NurbsSurface::skin_ends(&rows, &params, [&SkinEnd::Free, &SkinEnd::Free]).unwrap();
        assert!(free.eval(0.5, 0.5).distance(rows[1].eval(0.5)) < 1e-9);
        // Two rows, both ends held: a cubic between them.
        let two = [row(0.0, 0.0), row(2.0, 0.0)];
        let d = two[0].field(&|_| up).unwrap();
        let s = NurbsSurface::skin_ends(
            &two,
            &[0.0, 1.0],
            [&SkinEnd::Tangent(d.clone()), &SkinEnd::Tangent(d)],
        )
        .unwrap();
        assert_eq!(s.degree()[1], 3);
        assert!(across(&s, 0.4, 1.0).0.distance(up) < 1e-9);
    }

    #[test]
    fn a_field_on_a_rational_row_is_exact_at_its_greville_points_and_close_between() {
        let arc = Nurbs::arc(DVec3::ZERO, DVec3::Z, DVec3::X, std::f64::consts::FRAC_PI_2).unwrap();
        // Out from the centre, in the plane.
        let f = |t: f64| arc.eval(t).normalize();
        let d = arc.field(&f).unwrap();
        let rows = [
            arc.clone(),
            arc.transformed(&prism_math::DAffine3::from_translation(DVec3::Z)),
        ];
        let s = NurbsSurface::skin_ends(&rows, &[0.0, 1.0], [&SkinEnd::Tangent(d), &SkinEnd::Free])
            .unwrap();
        let (lo, hi) = arc.domain();
        for k in 0..=10 {
            let t = lo + (hi - lo) * k as f64 / 10.0;
            let (dv, _) = across(&s, t, 0.0);
            assert!(dv.normalize().dot(f(t)) > 0.995, "{t}: {dv}");
        }
    }

    /// A closed skin passes through every row, comes back to the first,
    /// and turns as smoothly there as anywhere.
    #[test]
    fn a_closed_skin_is_smooth_at_its_seam() {
        let rows = [row(0.0, 0.0), row(1.0, 1.0), row(0.0, 2.0), row(-1.0, 1.0)];
        let params = [0.0, 0.2, 0.5, 0.7];
        let s = NurbsSurface::skin_closed(&rows, &params).unwrap();
        for (r, v) in rows.iter().zip(params) {
            for u in [0.0, 0.3, 1.0] {
                assert!(s.eval(u, v).distance(r.eval(u)) < 1e-9);
            }
        }
        for u in [0.0, 0.5, 1.0] {
            assert!(s.eval(u, 1.0).distance(rows[0].eval(u)) < 1e-9);
            let (_, _, d0) = s.eval_d(u, 0.0);
            let (_, _, d1) = s.eval_d(u, 1.0);
            assert!(d0.distance(d1) < 1e-6 * d0.length(), "{d0} {d1}");
            // And the second derivative: across a little way each side.
            let h = 1e-4;
            let (_, _, a) = s.eval_d(u, h);
            let (_, _, b) = s.eval_d(u, 1.0 - h);
            let (k0, k1) = ((a - d0) / h, (d1 - b) / h);
            assert!(k0.distance(k1) < 1e-2 * k0.length().max(1.0), "{k0} {k1}");
        }
    }
}
