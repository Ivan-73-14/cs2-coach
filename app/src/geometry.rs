// Copiado de awpy (https://github.com/pnxenopoulos/awpy), licencia MIT, (c) 2020-2026 Peter Xenopoulos.
//! Map collision geometry and line-of-sight queries.
//!
//! `awpy-data` extracts each map's `world_physics` collision mesh — reduced to
//! the *visual* occluders (clip brushes, sky, and see-through surfaces removed),
//! deduplicated, and stored as a compact indexed triangle mesh. This module
//! loads that mesh and answers visibility queries: given two world points, is
//! the straight segment between them unobstructed?
//!
//! Coordinates are Hammer units, Z-up — the same frame as
//! [`Entity::world_position`](crate::Entity::world_position), so entity
//! positions can be passed in directly.
//!
//! Ray casts are accelerated by a bounding-volume hierarchy (BVH) over the
//! triangles, so a query is `O(log n)` in the triangle count rather than
//! `O(n)`.
//!
//! ```
//! use awpy::geometry::{Mesh, VisibilityMesh};
//!
//! // A single wall quad in the x = 0 plane, spanning y,z in [-10, 10].
//! let mesh = Mesh {
//!     vertices: vec![
//!         [0.0, -10.0, -10.0],
//!         [0.0, 10.0, -10.0],
//!         [0.0, 10.0, 10.0],
//!         [0.0, -10.0, 10.0],
//!     ],
//!     triangles: vec![[0, 1, 2], [0, 2, 3]],
//! };
//! let vis = VisibilityMesh::build(mesh);
//!
//! // Opposite sides of the wall: blocked.
//! assert!(!vis.is_visible([-5.0, 0.0, 0.0], [5.0, 0.0, 0.0]));
//! // Same side: clear.
//! assert!(vis.is_visible([-5.0, 0.0, 0.0], [-5.0, 5.0, 0.0]));
//! ```

use std::path::Path;

#[derive(Debug)]
pub enum Error { Parse { context: String }, Io(std::io::Error) }
impl From<std::io::Error> for Error { fn from(e: std::io::Error) -> Self { Error::Io(e) } }
pub type Result<T> = std::result::Result<T, Error>;

/// Magic bytes at the start of an awpy `.mesh` file.
const MAGIC: &[u8; 4] = b"AWMH";
/// Mesh format version this loader understands.
const FORMAT_VERSION: u32 = 1;

/// Maximum triangles in a BVH leaf before it is split.
const LEAF_SIZE: usize = 4;
/// Segment fraction ignored at each endpoint, so a point resting on a surface
/// doesn't count as occluding the segment that starts or ends there.
const SEG_EPS: f32 = 1e-4;
/// Determinant below which a ray is treated as parallel to a triangle.
const PARALLEL_EPS: f32 = 1e-8;

pub(crate) type Vec3 = [f32; 3];

#[inline]
pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub(crate) fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// An axis-aligned bounding box.
#[derive(Clone, Copy, Debug)]
struct Aabb {
    min: Vec3,
    max: Vec3,
}

impl Aabb {
    /// An inverted (empty) box that grows to fit whatever is added to it.
    const EMPTY: Aabb = Aabb {
        min: [f32::INFINITY; 3],
        max: [f32::NEG_INFINITY; 3],
    };

    #[inline]
    fn expand(&mut self, p: Vec3) {
        for (a, &c) in p.iter().enumerate() {
            self.min[a] = self.min[a].min(c);
            self.max[a] = self.max[a].max(c);
        }
    }

    #[inline]
    fn union(&self, other: &Aabb) -> Aabb {
        let mut out = *self;
        out.expand(other.min);
        out.expand(other.max);
        out
    }

    #[inline]
    fn centroid(&self) -> Vec3 {
        [
            0.5 * (self.min[0] + self.max[0]),
            0.5 * (self.min[1] + self.max[1]),
            0.5 * (self.min[2] + self.max[2]),
        ]
    }

    /// Axis (0=x, 1=y, 2=z) along which the box is widest.
    #[inline]
    fn longest_axis(&self) -> usize {
        let ext = [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ];
        if ext[0] >= ext[1] && ext[0] >= ext[2] {
            0
        } else if ext[1] >= ext[2] {
            1
        } else {
            2
        }
    }

    /// Does the ray `origin + t*dir` intersect this box for some `t` in
    /// `[t0, t1]`? Uses the branchless slab test; `dir` components of zero are
    /// handled correctly via IEEE infinities.
    #[inline]
    #[allow(clippy::needless_range_loop)]
    fn hit(&self, origin: Vec3, dir: Vec3, t0: f32, t1: f32) -> bool {
        let mut tmin = t0;
        let mut tmax = t1;
        for a in 0..3 {
            let inv = 1.0 / dir[a];
            let mut ta = (self.min[a] - origin[a]) * inv;
            let mut tb = (self.max[a] - origin[a]) * inv;
            if inv < 0.0 {
                std::mem::swap(&mut ta, &mut tb);
            }
            tmin = tmin.max(ta);
            tmax = tmax.min(tb);
            if tmax < tmin {
                return false;
            }
        }
        true
    }
}

/// An indexed triangle mesh in Hammer units (Z-up).
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    /// Vertex positions.
    pub vertices: Vec<Vec3>,
    /// Triangles, as triples of indices into [`vertices`](Mesh::vertices).
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    /// Parse a mesh from the compact awpy `.mesh` byte layout.
    ///
    /// Layout (little-endian): `b"AWMH"`, `version: u32`, `n_verts: u32`,
    /// `n_tris: u32`, then `n_verts * 3` `f32` positions and `n_tris * 3`
    /// `u32` indices.
    ///
    /// # Errors
    ///
    /// Returns an error if the header is invalid, the data is incomplete,
    /// a count exceeds the supported size, or a triangle index is invalid.
    pub fn from_bytes(data: &[u8]) -> Result<Mesh> {
        if data.starts_with(b"AWMQ") {
            return Self::parse_quantized(data);
        }
        Self::parse_mesh(data, MAGIC)
    }

    /// Formato compacto propio ("AWMQ", v1): vértices redondeados a 1 unidad (≈2 cm), ordenados por
    /// primer uso y guardados como diferencias zigzag-varint por eje; índices como "0 = vértice nuevo,
    /// k = el k-ésimo vértice anterior". Se comprime aparte (xz).
    pub(crate) fn parse_quantized(data: &[u8]) -> Result<Mesh> {
        let parse = |context: &str| Error::Parse { context: format!("mesh q: {context}") };
        if data.len() < 16 { return Err(parse("truncated header")); }
        let word = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        if word(4) != 1 { return Err(parse("unsupported version")); }
        let (nv, nt) = (word(8) as usize, word(12) as usize);
        let mut i = 16usize;
        let mut next = || -> Result<u64> {
            let (mut x, mut sh) = (0u64, 0u32);
            loop {
                let c = *data.get(i).ok_or_else(|| parse("truncated body"))?;
                i += 1;
                if sh > 63 { return Err(parse("bad varint")); }
                x |= ((c & 0x7f) as u64) << sh;
                sh += 7;
                if c < 0x80 { return Ok(x); }
            }
        };
        let mut vertices = vec![[0f32; 3]; nv];
        for axis in 0..3 {
            let mut acc = 0i64;
            for v in vertices.iter_mut() {
                let u = next()?;
                acc += ((u >> 1) as i64) ^ -((u & 1) as i64);
                v[axis] = acc as f32;
            }
        }
        let mut triangles = Vec::with_capacity(nt);
        let mut count = 0u64;
        for _ in 0..nt {
            let mut t = [0u32; 3];
            for k in t.iter_mut() {
                let c = next()?;
                if c == 0 { *k = count as u32; count += 1; } else {
                    if c > count { return Err(parse("bad back-reference")); }
                    *k = (count - c) as u32;
                }
            }
            if t.iter().any(|&x| x as usize >= nv) { return Err(parse("triangle index out of range")); }
            triangles.push(t);
        }
        Ok(Mesh { vertices, triangles })
    }

    pub(crate) fn parse_mesh(data: &[u8], magic: &[u8; 4]) -> Result<Mesh> {
        let parse = |context: &str| Error::Parse {
            context: format!("mesh: {context}"),
        };
        if data.len() < 16 {
            return Err(parse("truncated header"));
        }
        if &data[..4] != magic {
            return Err(parse(&format!(
                "bad magic (expected {})",
                String::from_utf8_lossy(magic)
            )));
        }
        let (header, _) = data[..16].as_chunks::<4>();
        let version = u32::from_le_bytes(header[1]);
        if version != FORMAT_VERSION {
            return Err(parse(&format!("unsupported version {version}")));
        }
        let vertex_count = u32::from_le_bytes(header[2]);
        let n_verts =
            usize::try_from(vertex_count).map_err(|_| parse("vertex count out of range"))?;
        let n_tris = usize::try_from(u32::from_le_bytes(header[3]))
            .map_err(|_| parse("triangle count out of range"))?;
        let verts_bytes = n_verts
            .checked_mul(12)
            .ok_or_else(|| parse("vertex size overflow"))?;
        let tris_bytes = n_tris
            .checked_mul(12)
            .ok_or_else(|| parse("triangle size overflow"))?;
        let body_size = verts_bytes
            .checked_add(tris_bytes)
            .ok_or_else(|| parse("body size overflow"))?;
        let body = data[16..]
            .get(..body_size)
            .ok_or_else(|| parse("truncated body"))?;
        let (vertex_data, triangle_data) = body.split_at(verts_bytes);

        let mut vertices = Vec::with_capacity(n_verts);
        for vertex in vertex_data.as_chunks::<12>().0 {
            let (coordinates, _) = vertex.as_chunks::<4>();
            vertices.push([coordinates[0], coordinates[1], coordinates[2]].map(f32::from_le_bytes));
        }

        let mut triangles = Vec::with_capacity(n_tris);
        for triangle in triangle_data.as_chunks::<12>().0 {
            let (indices, _) = triangle.as_chunks::<4>();
            let triangle = [indices[0], indices[1], indices[2]].map(u32::from_le_bytes);
            if triangle.iter().any(|&index| index >= vertex_count) {
                return Err(parse("triangle index out of range"));
            }
            triangles.push(triangle);
        }

        Ok(Mesh {
            vertices,
            triangles,
        })
    }

    /// Load a mesh from an awpy `.mesh` file.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or parsed.
    pub fn from_file(path: &Path) -> Result<Mesh> {
        Mesh::from_bytes(&std::fs::read(path)?)
    }
}

/// A BVH node. Leaves store a run of triangles in the reordered index array;
/// internal nodes store their two child indices.
#[derive(Clone, Copy, Debug)]
struct BvhNode {
    aabb: Aabb,
    /// Leaf: first triangle in `order`. Internal: unused.
    start: u32,
    /// Number of triangles in a leaf; `0` marks an internal node.
    count: u32,
    /// Internal: left child index in `nodes`.
    left: u32,
    /// Internal: right child index in `nodes`.
    right: u32,
}

impl BvhNode {
    #[inline]
    fn is_leaf(&self) -> bool {
        self.count > 0
    }
}

/// A [`Mesh`] with a BVH built over it, ready for visibility queries.
pub struct VisibilityMesh {
    vertices: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    nodes: Vec<BvhNode>,
    /// Triangle indices, reordered so each leaf owns a contiguous run.
    order: Vec<u32>,
}

impl VisibilityMesh {
    /// Visit triangles whose bounding boxes can intersect the query box.
    /// Stop when the visitor returns true.
    fn visit_box(&self, min: Vec3, max: Vec3, mut test: impl FnMut([Vec3; 3]) -> bool) -> bool {
        fn visit(
            mesh: &VisibilityMesh,
            i: u32,
            min: Vec3,
            max: Vec3,
            test: &mut impl FnMut([Vec3; 3]) -> bool,
        ) -> bool {
            let node = &mesh.nodes[i as usize];
            if (0..3).any(|a| node.aabb.max[a] < min[a] || node.aabb.min[a] > max[a]) {
                return false;
            }
            if node.is_leaf() {
                return mesh.order[node.start as usize..(node.start + node.count) as usize]
                    .iter()
                    .any(|&i| test(mesh.triangles[i as usize].map(|j| mesh.vertices[j as usize])));
            }
            visit(mesh, node.left, min, max, test) || visit(mesh, node.right, min, max, test)
        }
        !self.nodes.is_empty() && visit(self, 0, min, max, &mut test)
    }

    /// Highest walkable surface in this vertical interval at (x, y).
    pub(crate) fn floor(&self, x: f32, y: f32, low: f32, high: f32) -> Option<f32> {
        let mut floor: Option<f32> = None;
        let top = [x, y, high];
        self.visit_box([x, y, low], top, |[a, b, c]| {
            let normal = cross(sub(b, a), sub(c, a));
            if normal[2] * normal[2] >= 0.5 * dot(normal, normal)
                && let Some(t) = moller_trumbore(top, [0., 0., -1.], a, b, c)
                && (0.0..=high - low).contains(&t)
            {
                floor = Some(floor.map_or(high - t, |z| z.max(high - t)));
            }
            false
        });
        floor
    }

    /// Test a player volume against triangles with the separating axis theorem.
    pub(crate) fn intersects_box(&self, min: Vec3, max: Vec3) -> bool {
        let center = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
        let half: Vec3 = std::array::from_fn(|i| (max[i] - min[i]) * 0.5);
        self.visit_box(min, max, |tri| {
            let [a, b, c] = tri.map(|v| sub(v, center));
            let separated = |axis: Vec3| {
                let (p, q, r) = (dot(a, axis), dot(b, axis), dot(c, axis));
                let radius = dot(half, axis.map(f32::abs));
                p.min(q).min(r) > radius || p.max(q).max(r) < -radius
            };
            let axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
            let edges = [sub(b, a), sub(c, b), sub(a, c)];
            !axes.into_iter().any(separated)
                && !separated(cross(edges[0], edges[1]))
                && !edges
                    .iter()
                    .any(|&edge| axes.iter().any(|&axis| separated(cross(edge, axis))))
        })
    }

    /// Load a mesh file and build its BVH.
    pub fn from_file(path: &Path) -> Result<VisibilityMesh> {
        Ok(VisibilityMesh::build(Mesh::from_file(path)?))
    }

    /// Number of triangles in the mesh.
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// Build a BVH over `mesh` using top-down median/midpoint splits.
    pub fn build(mesh: Mesh) -> VisibilityMesh {
        let Mesh {
            vertices,
            triangles,
        } = mesh;
        let n = triangles.len();

        // Per-triangle bounds and centroids, computed once.
        let mut tri_aabb = Vec::with_capacity(n);
        let mut centroid = Vec::with_capacity(n);
        for t in &triangles {
            let mut bb = Aabb::EMPTY;
            bb.expand(vertices[t[0] as usize]);
            bb.expand(vertices[t[1] as usize]);
            bb.expand(vertices[t[2] as usize]);
            centroid.push(bb.centroid());
            tri_aabb.push(bb);
        }

        let mut order: Vec<u32> = (0..n as u32).collect();
        let mut nodes = Vec::new();
        if n > 0 {
            build_recursive(&mut nodes, &mut order, 0, n, &centroid, &tri_aabb);
        }

        VisibilityMesh {
            vertices,
            triangles,
            nodes,
            order,
        }
    }

    /// Is the straight segment from `a` to `b` clear of geometry?
    pub fn is_visible(&self, a: Vec3, b: Vec3) -> bool {
        !self.is_occluded(a, b)
    }

    /// Does any triangle block the segment from `a` to `b`?
    pub fn is_occluded(&self, a: Vec3, b: Vec3) -> bool {
        // A small stack easily covers realistic depths.
        self.occluded_with(a, b, &mut Vec::with_capacity(64))
    }

    /// Batch form of [`is_occluded`](Self::is_occluded): `out[i]` says whether
    /// the segment from `a[i]` to `b[i]` is blocked.
    ///
    /// `a` holds either one point shared by every segment or one point per
    /// segment. Each answer equals `is_occluded` on the same pair, bit for bit,
    /// and one traversal stack serves the whole batch. `VisibilityMesh` is
    /// `Sync`, so a large batch can be split into chunks run on separate
    /// threads.
    ///
    /// ```
    /// use awpy::geometry::{Mesh, VisibilityMesh};
    ///
    /// let vis = VisibilityMesh::build(Mesh {
    ///     vertices: vec![[0.0, -10.0, -10.0], [0.0, 10.0, -10.0], [0.0, 0.0, 10.0]],
    ///     triangles: vec![[0, 1, 2]],
    /// });
    /// let eye = [[-5.0, 0.0, 0.0]];
    /// let targets = [[5.0, 0.0, 0.0], [-5.0, 5.0, 0.0]];
    /// let mut out = [false; 2];
    /// vis.occluded_into(&eye, &targets, &mut out);
    /// assert_eq!(out, [true, false]);
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if `a.len()` is neither 1 nor `b.len()`, or if
    /// `out.len() != b.len()`.
    pub fn occluded_into(&self, a: &[Vec3], b: &[Vec3], out: &mut [bool]) {
        assert!(
            a.len() == 1 || a.len() == b.len(),
            "expected 1 or {} start points, got {}",
            b.len(),
            a.len()
        );
        assert_eq!(out.len(), b.len(), "expected one output slot per segment");
        let mut stack = Vec::with_capacity(64);
        if let [eye] = a {
            for (o, &q) in out.iter_mut().zip(b) {
                *o = self.occluded_with(*eye, q, &mut stack);
            }
        } else {
            for ((o, &p), &q) in out.iter_mut().zip(a).zip(b) {
                *o = self.occluded_with(p, q, &mut stack);
            }
        }
    }

    /// The traversal behind every occlusion query. `stack` is scratch space,
    /// cleared on entry, so callers can reuse one buffer across queries.
    fn occluded_with(&self, a: Vec3, b: Vec3, stack: &mut Vec<u32>) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let dir = sub(b, a);
        if dir == [0.0, 0.0, 0.0] {
            return false;
        }

        // Iterative traversal.
        stack.clear();
        stack.push(0);
        while let Some(ni) = stack.pop() {
            let node = self.nodes[ni as usize];
            if !node.aabb.hit(a, dir, 0.0, 1.0) {
                continue;
            }
            if node.is_leaf() {
                let lo = node.start as usize;
                let hi = lo + node.count as usize;
                for &ti in &self.order[lo..hi] {
                    let t = self.triangles[ti as usize];
                    let (v0, v1, v2) = (
                        self.vertices[t[0] as usize],
                        self.vertices[t[1] as usize],
                        self.vertices[t[2] as usize],
                    );
                    if let Some(u) = moller_trumbore(a, dir, v0, v1, v2)
                        && u > SEG_EPS
                        && u < 1.0 - SEG_EPS
                    {
                        return true;
                    }
                }
            } else {
                stack.push(node.left);
                stack.push(node.right);
            }
        }
        false
    }
}

/// Möller–Trumbore ray/triangle intersection (two-sided). Returns the ray
/// parameter `t` (as a fraction of `dir`) of the hit, if any.
#[inline]
fn moller_trumbore(origin: Vec3, dir: Vec3, v0: Vec3, v1: Vec3, v2: Vec3) -> Option<f32> {
    let e1 = sub(v1, v0);
    let e2 = sub(v2, v0);
    let p = cross(dir, e2);
    let det = dot(e1, p);
    if det.abs() < PARALLEL_EPS {
        return None;
    }
    let inv_det = 1.0 / det;
    let s = sub(origin, v0);
    let u = dot(s, p) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(dir, q) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(dot(e2, q) * inv_det)
}

/// Recursively build BVH nodes over `order[start..end]`, returning the index
/// of the created node. Reorders `order` in place so each leaf is contiguous.
fn build_recursive(
    nodes: &mut Vec<BvhNode>,
    order: &mut [u32],
    start: usize,
    end: usize,
    centroid: &[Vec3],
    tri_aabb: &[Aabb],
) -> u32 {
    let mut bounds = Aabb::EMPTY;
    for &ti in &order[start..end] {
        bounds = bounds.union(&tri_aabb[ti as usize]);
    }

    let node_idx = nodes.len() as u32;
    nodes.push(BvhNode {
        aabb: bounds,
        start: start as u32,
        count: (end - start) as u32,
        left: 0,
        right: 0,
    });

    if end - start <= LEAF_SIZE {
        return node_idx;
    }

    // Split at the midpoint of the centroid bounds along their longest axis.
    let mut cbounds = Aabb::EMPTY;
    for &ti in &order[start..end] {
        cbounds.expand(centroid[ti as usize]);
    }
    let axis = cbounds.longest_axis();
    let split = 0.5 * (cbounds.min[axis] + cbounds.max[axis]);

    let mut mid = start
        + partition_by(&mut order[start..end], |ti| {
            centroid[ti as usize][axis] < split
        });

    // Degenerate split (all on one side): fall back to the median.
    if mid == start || mid == end {
        order[start..end].sort_unstable_by(|&a, &b| {
            centroid[a as usize][axis]
                .partial_cmp(&centroid[b as usize][axis])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        mid = start + (end - start) / 2;
    }

    let left = build_recursive(nodes, order, start, mid, centroid, tri_aabb);
    let right = build_recursive(nodes, order, mid, end, centroid, tri_aabb);
    let node = &mut nodes[node_idx as usize];
    node.left = left;
    node.right = right;
    node.count = 0; // now an internal node
    node_idx
}

/// In-place partition: move elements satisfying `pred` to the front, returning
/// how many there are.
fn partition_by<F: Fn(u32) -> bool>(slice: &mut [u32], pred: F) -> usize {
    let mut i = 0;
    for j in 0..slice.len() {
        if pred(slice[j]) {
            slice.swap(i, j);
            i += 1;
        }
    }
    i
}

