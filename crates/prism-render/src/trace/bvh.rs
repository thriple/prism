//! The tree of boxes that finds which triangle a ray meets. Built on the
//! CPU by the surface-area rule, walked by `trace.wgsl`. Pure: the same
//! triangles give the same tree.

use glam::Vec3;

/// The most triangles in a leaf, unless they cannot be told apart.
const LEAF: usize = 4;
const BINS: usize = 12;
/// Past this depth a node is simply halved, so the tree is never deeper
/// than the shader's stack.
const DEEP: usize = 32;
/// The shader's stack.
pub const STACK: usize = 64;

/// A node: `count` 0 has children `first` and `first + 1`, else it is a
/// leaf of `count` triangles from `first`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Node {
    pub lo: [f32; 3],
    pub first: u32,
    pub hi: [f32; 3],
    pub count: u32,
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: Vec3,
    hi: Vec3,
}

impl Bounds {
    const NONE: Bounds = Bounds {
        lo: Vec3::splat(f32::MAX),
        hi: Vec3::splat(f32::MIN),
    };
    fn add(&mut self, b: &Bounds) {
        self.lo = self.lo.min(b.lo);
        self.hi = self.hi.max(b.hi);
    }
    fn area(&self) -> f32 {
        let d = (self.hi - self.lo).max(Vec3::ZERO);
        d.x * d.y + d.y * d.z + d.z * d.x
    }
}

/// The tree over `tris`, and the order its leaves list them in.
pub fn build(tris: &[[Vec3; 3]]) -> (Vec<Node>, Vec<u32>) {
    let boxes: Vec<Bounds> = tris
        .iter()
        .map(|t| Bounds {
            lo: t[0].min(t[1]).min(t[2]),
            hi: t[0].max(t[1]).max(t[2]),
        })
        .collect();
    let mid: Vec<Vec3> = boxes.iter().map(|b| (b.lo + b.hi) * 0.5).collect();
    let mut order: Vec<u32> = (0..tris.len() as u32).collect();
    let mut nodes = vec![Node {
        lo: [0.0; 3],
        first: 0,
        hi: [0.0; 3],
        count: 0,
    }];
    // (node, first, end, depth)
    let mut todo = vec![(0usize, 0usize, tris.len(), 0usize)];
    while let Some((at, a, b, depth)) = todo.pop() {
        let mut all = Bounds::NONE;
        let mut centres = Bounds::NONE;
        for &i in &order[a..b] {
            let i = i as usize;
            all.add(&boxes[i]);
            centres.add(&Bounds {
                lo: mid[i],
                hi: mid[i],
            });
        }
        if a == b {
            (all.lo, all.hi) = (Vec3::ZERO, Vec3::ZERO);
        }
        nodes[at].lo = all.lo.to_array();
        nodes[at].hi = all.hi.to_array();
        let split = if b - a <= LEAF {
            None
        } else if depth >= DEEP {
            Some(halve(&mut order[a..b], &mid, &centres))
        } else {
            sah(&mut order[a..b], &boxes, &mid, &centres)
                .or_else(|| Some(halve(&mut order[a..b], &mid, &centres)))
        };
        let Some(k) = split else {
            nodes[at].first = a as u32;
            nodes[at].count = (b - a) as u32;
            continue;
        };
        let left = nodes.len();
        nodes.extend([nodes[at]; 2]);
        nodes[at].first = left as u32;
        nodes[at].count = 0;
        todo.push((left, a, a + k, depth + 1));
        todo.push((left + 1, a + k, b, depth + 1));
    }
    (nodes, order)
}

/// Half the triangles each side, along the longest way.
fn halve(order: &mut [u32], mid: &[Vec3], centres: &Bounds) -> usize {
    let d = centres.hi - centres.lo;
    let axis = d.max_position();
    let k = order.len() / 2;
    order.select_nth_unstable_by(k, |a, b| {
        mid[*a as usize][axis]
            .total_cmp(&mid[*b as usize][axis])
            .then(a.cmp(b))
    });
    k
}

/// The cheapest of the splits at the bins' edges; `None` when every
/// triangle has the same middle.
fn sah(order: &mut [u32], boxes: &[Bounds], mid: &[Vec3], centres: &Bounds) -> Option<usize> {
    let mut best: Option<(f32, usize, usize)> = None;
    let size = centres.hi - centres.lo;
    let bin = |i: u32, axis: usize| {
        let t = (mid[i as usize][axis] - centres.lo[axis]) / size[axis];
        ((t * BINS as f32) as usize).min(BINS - 1)
    };
    for axis in 0..3 {
        if size[axis] <= 0.0 {
            continue;
        }
        let mut bins = [(Bounds::NONE, 0usize); BINS];
        for &i in order.iter() {
            let b = &mut bins[bin(i, axis)];
            b.0.add(&boxes[i as usize]);
            b.1 += 1;
        }
        // The cost of everything from bin k on.
        let mut after = [0.0f32; BINS];
        let (mut right, mut n) = (Bounds::NONE, 0);
        for k in (1..BINS).rev() {
            right.add(&bins[k].0);
            n += bins[k].1;
            after[k] = if n == 0 {
                f32::MAX
            } else {
                right.area() * n as f32
            };
        }
        let (mut left, mut n) = (Bounds::NONE, 0);
        for k in 1..BINS {
            left.add(&bins[k - 1].0);
            n += bins[k - 1].1;
            if n == 0 || after[k] == f32::MAX {
                continue;
            }
            let cost = left.area() * n as f32 + after[k];
            if best.is_none_or(|(c, ..)| cost < c) {
                best = Some((cost, axis, k));
            }
        }
    }
    let (_, axis, k) = best?;
    // Those before the edge first, in their old order.
    let (l, r): (Vec<u32>, Vec<u32>) = order.iter().partition(|i| bin(**i, axis) < k);
    order[..l.len()].copy_from_slice(&l);
    order[l.len()..].copy_from_slice(&r);
    Some(l.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(t: &[Vec3; 3], o: Vec3, d: Vec3) -> Option<f32> {
        let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
        let p = d.cross(e2);
        let det = e1.dot(p);
        if det == 0.0 {
            return None;
        }
        let s = o - t[0];
        let u = s.dot(p) / det;
        let q = s.cross(e1);
        let v = d.dot(q) / det;
        let k = e2.dot(q) / det;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && k > 0.0).then_some(k)
    }

    fn in_box(n: &Node, o: Vec3, d: Vec3) -> bool {
        let a = (Vec3::from_array(n.lo) - o) / d;
        let b = (Vec3::from_array(n.hi) - o) / d;
        let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
        far >= near.max(0.0)
    }

    /// A fixed run of numbers from 0 to 1.
    struct Dice(u32);
    impl Dice {
        fn roll(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
            let x = (self.0 >> ((self.0 >> 28) + 4)) ^ self.0;
            (x.wrapping_mul(277_803_737) >> 8) as f32 / 16_777_216.0
        }
        fn point(&mut self) -> Vec3 {
            Vec3::new(self.roll(), self.roll(), self.roll())
        }
    }

    /// The tree finds the same nearest triangle as testing every one, its
    /// leaves hold each triangle once, and it fits the shader's stack.
    #[test]
    fn the_tree_finds_what_every_triangle_does() {
        let mut dice = Dice(7);
        for (n, spread) in [(0, 1.0), (1, 1.0), (3, 1.0), (700, 0.1), (700, 1.0)] {
            let tris: Vec<[Vec3; 3]> = (0..n)
                .map(|_| {
                    let p = dice.point();
                    [
                        p,
                        p + (dice.point() - 0.5) * spread,
                        p + (dice.point() - 0.5) * spread,
                    ]
                })
                .collect();
            let (nodes, order) = build(&tris);
            let mut seen = order.clone();
            seen.sort_unstable();
            assert_eq!(seen, (0..n as u32).collect::<Vec<_>>());
            for _ in 0..200 {
                let o = dice.point() * 3.0 - 1.0;
                let d = (dice.point() - o).normalize();
                let want = tris
                    .iter()
                    .filter_map(|t| hit(t, o, d))
                    .min_by(f32::total_cmp);
                let mut got: Option<f32> = None;
                let mut stack = vec![0usize];
                while let Some(i) = stack.pop() {
                    let node = &nodes[i];
                    if !in_box(node, o, d) {
                        continue;
                    }
                    if node.count == 0 && n > 0 {
                        stack.extend([node.first as usize, node.first as usize + 1]);
                        continue;
                    }
                    for k in node.first..node.first + node.count {
                        let t = hit(&tris[order[k as usize] as usize], o, d);
                        got = [got, t].into_iter().flatten().min_by(f32::total_cmp);
                    }
                }
                assert_eq!(got, want);
            }
        }
    }

    /// Triangles all in one place, and ones that get ever smaller toward a
    /// corner, still give a tree the shader's stack can hold.
    #[test]
    fn awkward_triangles_stay_shallow() {
        let t = |p: Vec3, s: f32| [p, p + Vec3::X * s, p + Vec3::Y * s];
        let same = vec![t(Vec3::ONE, 1.0); 1000];
        let shrinking: Vec<_> = (0..1000)
            .map(|k| {
                let s = 0.9f32.powi(k);
                t(Vec3::splat(s), s)
            })
            .collect();
        for tris in [same, shrinking] {
            let (nodes, _) = build(&tris);
            let mut deepest = 0;
            let mut stack = vec![(0usize, 1usize)];
            while let Some((i, d)) = stack.pop() {
                deepest = deepest.max(d);
                if nodes[i].count == 0 {
                    let f = nodes[i].first as usize;
                    stack.extend([(f, d + 1), (f + 1, d + 1)]);
                }
            }
            assert!(deepest < STACK, "{deepest}");
        }
    }
}
