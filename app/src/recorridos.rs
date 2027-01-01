//! Recorridos precisos de los jugadores, formato "TRY3". Se quedan en el PC de cada uno (matches/*.tray) para poder calcular
//! métricas nuevas con partidas antiguas; a la base común solo va el resumen (`resumen_mov` en analysis.rs).
//!
//! Cada tramo (jugador vivo en una ronda) se simplifica con Douglas-Peucker sincronizado en el tiempo, se redondea a una
//! rejilla y se guardan las diferencias con un codificador aritmético adaptativo (como el de LZMA) con contexto:
//! cuánto se mueve alguien depende sobre todo del tiempo transcurrido entre puntos.
//!
//!   cabecera: "TRY3", rejilla de posición en unidades (u8), rejilla de la mira en décimas de grado (u8)
//!   codificado: nº de jugadores y su posición en la fila de la partida (255 = no está); nº de tramos;
//!     por tramo: ronda, jugador, nº de puntos de posición y (Δmuestra, Δx, Δy, Δz) de cada uno,
//!     nº de puntos de mira y (Δmuestra, Δyaw, Δpitch). Muestras de 1/16 s. admin/recorridos.py lo lee.

/// Medido con 4 partidas reales (CS2COACH_MEDIR=1 cs2coach --analizar DEMO): ~162 KB por partida, con un error medio de 1,3 unidades
/// (3 cm) y 0,3° (95 %: 3 unidades y 0,75°). Con 16 unidades y 4°, lo que se subía antes, eran ~75 KB y cuatro veces más error.
pub const POR_DEFECTO: Tol = Tol { pos: 4.0, mira: 1.0, q_pos: 2, q_mira: 5 };

#[derive(Clone, Copy)]
pub struct Tol { pub pos: f64, pub mira: f64, pub q_pos: u8, pub q_mira: u8 }

#[derive(Default, Clone)]
pub struct Tramo { pub ronda: u32, pub jugador: u32, pub t: Vec<i64>, pub pos: Vec<[f64; 3]>, pub mira: Vec<[f64; 3]> }

// ---------- codificador aritmético binario ----------
struct Modelo(Vec<u16>);
impl Modelo { fn new() -> Self { Modelo(vec![1024; 8 * 64 * 512]) } }

struct Enc { low: u64, range: u32, cache: u8, n: u64, out: Vec<u8> }
impl Enc {
    fn new(out: Vec<u8>) -> Self { Enc { low: 0, range: u32::MAX, cache: 0, n: 1, out } }
    fn shift(&mut self) {
        if self.low < 0xFF00_0000 || self.low > 0xFFFF_FFFF {
            let c = (self.low >> 32) as u8;
            let mut b = self.cache;
            while self.n > 0 { self.out.push(b.wrapping_add(c)); b = 0xFF; self.n -= 1; }
            self.cache = (self.low >> 24) as u8;
        }
        self.n += 1;
        self.low = (self.low & 0x00FF_FFFF) << 8;
    }
    fn fin(mut self) -> Vec<u8> { for _ in 0..5 { self.shift(); } self.out }
}
struct Dec<'a> { code: u32, range: u32, b: &'a [u8], i: usize }
impl<'a> Dec<'a> {
    fn new(b: &'a [u8]) -> Self {
        let mut d = Dec { code: 0, range: u32::MAX, b, i: 0 };
        for _ in 0..5 { d.code = (d.code << 8) | d.next(); }
        d
    }
    fn next(&mut self) -> u32 { let x = self.b.get(self.i).copied().unwrap_or(0); self.i += 1; x as u32 }
}
/// el mismo recorrido de bits sirve para codificar y descodificar: `bit` recibe el valor (o lo devuelve)
trait Coder { fn bit(&mut self, p: &mut u16, b: u32) -> u32; }
impl Coder for Enc {
    fn bit(&mut self, p: &mut u16, b: u32) -> u32 {
        let r = (self.range >> 11) * *p as u32;
        if b == 0 { self.range = r; *p += (2048 - *p) >> 5; } else { self.low += r as u64; self.range -= r; *p -= *p >> 5; }
        while self.range < 1 << 24 { self.range <<= 8; self.shift(); }
        b
    }
}
impl Coder for Dec<'_> {
    fn bit(&mut self, p: &mut u16, _: u32) -> u32 {
        let r = (self.range >> 11) * *p as u32;
        let b = if self.code < r { self.range = r; *p += (2048 - *p) >> 5; 0 } else { self.code -= r; self.range -= r; *p -= *p >> 5; 1 };
        while self.range < 1 << 24 { self.range <<= 8; self.code = (self.code << 8) | self.next(); }
        b
    }
}

fn bits(x: u64) -> usize { (64 - x.leading_zeros()) as usize }
/// natural: nº de bits en un árbol y luego los 3 bits altos con modelo propio. 512 probabilidades por contexto
fn nat<C: Coder>(c: &mut C, m: &mut Modelo, campo: usize, ctx: usize, x: u64) -> u64 {
    let base = (campo * 64 + ctx) * 512;
    let p = &mut m.0[base..base + 512];
    let n = bits(x + 1) as u32; // 1..=32
    let mut k = 1usize;
    for i in (0..5).rev() { k = k * 2 + c.bit(&mut p[k], (n - 1) >> i & 1) as usize; }
    let n = k - 32 + 1;
    let (mut v, mut pre) = (1u64, 1usize);
    for i in (0..n - 1).rev() {
        let alto = n - 2 - i;
        let q = if alto < 3 { 32 + n * 8 + pre } else { 300 + i };
        let b = c.bit(&mut p[q], ((x + 1) >> i & 1) as u32) as u64;
        v = v * 2 + b;
        if alto < 2 { pre = pre * 2 + b as usize; }
    }
    v - 1
}
fn ent<C: Coder>(c: &mut C, m: &mut Modelo, campo: usize, ctx: usize, sg: usize, x: i64) -> i64 {
    let a = nat(c, m, campo, ctx, x.unsigned_abs()) as i64;
    if a == 0 { return 0; }
    let base = (campo * 64 + ctx) * 512 + 400 + sg;
    if c.bit(&mut m.0[base], (x < 0) as u32) == 1 { -a } else { a }
}
fn signo(x: i64) -> usize { (x.signum() + 1) as usize }

/// tramo ya simplificado y en la rejilla: (muestra, x, y, z) y (muestra, yaw, pitch)
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Rejilla { pub ronda: u32, pub jugador: u32, pub pos: Vec<[i64; 4]>, pub mira: Vec<[i64; 3]> }

fn cuerpo<C: Coder>(c: &mut C, orden: &mut Vec<u32>, tr: &mut Vec<Rejilla>) {
    let m = &mut Modelo::new();
    let n = nat(c, m, 0, 0, orden.len() as u64) as usize;
    orden.resize(n, 0);
    for o in orden.iter_mut() { *o = nat(c, m, 0, 1, *o as u64) as u32; }
    let k = nat(c, m, 0, 2, tr.len() as u64) as usize;
    tr.resize(k, Rejilla::default());
    let (mut pr, mut t0) = (0u32, 0i64);
    for s in tr.iter_mut() {
        s.ronda = pr.wrapping_add(nat(c, m, 0, 3, s.ronda.wrapping_sub(pr) as u64) as u32);
        pr = s.ronda;
        s.jugador = nat(c, m, 0, 4, s.jugador as u64) as u32;
        let np = nat(c, m, 0, 5, s.pos.len() as u64) as usize;
        s.pos.resize(np, [0; 4]);
        let (mut a, mut d) = ([t0, 0, 0, 0], [0i64; 4]);
        for (i, q) in s.pos.iter_mut().enumerate() {
            let e = [q[0] - a[0], q[1] - a[1], q[2] - a[2], q[3] - a[3]];
            let ini = i == 0;
            let bt = |x: i64| bits(x.unsigned_abs()).min(7);
            let dt = ent(c, m, 1, if ini { 63 } else { bt(d[0]) }, 0, e[0]);
            let dx = ent(c, m, 2, if ini { 63 } else { bt(dt) }, signo(d[1]), e[1]);
            let dy = ent(c, m, 3, if ini { 63 } else { bt(dt) * 4 + (bt(dx) / 2).min(3) }, signo(d[2]), e[2]);
            let dz = ent(c, m, 4, if ini { 63 } else { bt(dt) * 2 + (d[3] != 0) as usize }, signo(d[3]), e[3]);
            d = [dt, dx, dy, dz];
            for j in 0..4 { a[j] += d[j]; }
            *q = a;
            if ini { t0 = a[0]; }
        }
        let nv = nat(c, m, 0, 6, s.mira.len() as u64) as usize;
        s.mira.resize(nv, [0; 3]);
        let (mut a, mut d) = ([t0, 0, 0], [0i64; 3]);
        for (i, q) in s.mira.iter_mut().enumerate() {
            let e = [q[0] - a[0], q[1] - a[1], q[2] - a[2]];
            let ini = i == 0;
            let bt = |x: i64| bits(x.unsigned_abs()).min(7);
            let dt = ent(c, m, 5, if ini { 63 } else { bt(d[0]) }, 0, e[0]);
            let dy = ent(c, m, 6, if ini { 63 } else { bt(dt) * 4 + (bt(d[1]) / 2).min(3) }, signo(d[1]), e[1]);
            let dp = ent(c, m, 7, if ini { 63 } else { bt(dt).min(3) * 8 + bt(dy) }, signo(d[2]), e[2]);
            d = [dt, dy, dp];
            for j in 0..3 { a[j] += d[j]; }
            *q = a;
        }
    }
}

/// Douglas-Peucker sincronizado en el tiempo: se quitan puntos mientras la posición interpolada en el mismo instante
/// no se aleje más de `eps` de la real. Devuelve los índices que se conservan.
fn sed_dp(t: &[i64], p: &[[f64; 3]], eps: f64) -> Vec<usize> {
    let n = p.len();
    if n <= 2 { return (0..n).collect(); }
    let mut keep = vec![false; n];
    keep[0] = true; keep[n - 1] = true;
    let mut st = vec![(0usize, n - 1)];
    while let Some((a, b)) = st.pop() {
        if b <= a + 1 { continue; }
        let span = (t[b] - t[a]).max(1) as f64;
        let (mut best, mut bi) = (0.0, 0);
        for i in a + 1..b {
            let f = (t[i] - t[a]) as f64 / span;
            let d = (0..3).map(|c| { let q = p[a][c] + f * (p[b][c] - p[a][c]); (p[i][c] - q).powi(2) }).sum::<f64>().sqrt();
            if d > best { best = d; bi = i; }
        }
        if best > eps { keep[bi] = true; st.push((a, bi)); st.push((bi, b)); }
    }
    (0..n).filter(|&i| keep[i]).collect()
}

/// giro continuo: yaw sin saltos de 360 → 0 para que la simplificación vea giros reales
fn continuo(v: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let mut un = v.to_vec();
    for i in 1..un.len() {
        let d = (un[i][0] - un[i - 1][0] + 180.0).rem_euclid(360.0) - 180.0;
        un[i][0] = un[i - 1][0] + d;
    }
    un
}

pub fn simplificar(tr: &[Tramo], tol: Tol) -> Vec<Rejilla> {
    let (qp, qm) = (tol.q_pos as f64, tol.q_mira as f64 / 10.0);
    tr.iter().map(|s| {
        let un = continuo(&s.mira);
        let q = |x: f64, g: f64| (x / g).round() as i64;
        Rejilla {
            ronda: s.ronda, jugador: s.jugador,
            pos: sed_dp(&s.t, &s.pos, tol.pos).into_iter().map(|i| [s.t[i], q(s.pos[i][0], qp), q(s.pos[i][1], qp), q(s.pos[i][2], qp)]).collect(),
            mira: sed_dp(&s.t, &un, tol.mira).into_iter().map(|i| [s.t[i], q(un[i][0], qm), q(un[i][1], qm)]).collect(),
        }
    }).collect()
}

pub fn codificar(orden: &[u32], tr: &[Tramo], tol: Tol) -> Vec<u8> {
    let mut o = b"TRY3".to_vec();
    o.push(tol.q_pos); o.push(tol.q_mira);
    let mut e = Enc::new(o);
    cuerpo(&mut e, &mut orden.to_vec(), &mut simplificar(tr, tol));
    e.fin()
}

#[allow(dead_code)]
pub fn descodificar(b: &[u8]) -> Option<(Vec<u32>, Vec<Rejilla>)> {
    if b.get(..4)? != b"TRY3" { return None; }
    let (mut o, mut t) = (vec![], vec![]);
    cuerpo(&mut Dec::new(b.get(6..)?), &mut o, &mut t);
    Some((o, t))
}

/// error real de cada opción frente a las muestras originales: (tamaño, posición media/p95/máx en unidades, mira media/p95/máx en grados)
pub fn medir(orden: &[u32], tr: &[Tramo], tol: Tol) -> (usize, [f64; 3], [f64; 3]) {
    let b = codificar(orden, tr, tol);
    let (_, r) = descodificar(&b).unwrap();
    let interp = |p: &[(i64, [f64; 3])], t: i64| {
        let j = p.partition_point(|x| x.0 < t).min(p.len() - 1);
        if j == 0 || p[j].0 == t { return p[j].1; }
        let (a, c) = (&p[j - 1], &p[j]);
        let f = (t - a.0) as f64 / (c.0 - a.0) as f64;
        [0, 1, 2].map(|k| a.1[k] + f * (c.1[k] - a.1[k]))
    };
    let d = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
    let (mut ep, mut ev) = (vec![], vec![]);
    let (qp, qm) = (tol.q_pos as f64, tol.q_mira as f64 / 10.0);
    for (s, g) in tr.iter().zip(&r) {
        let pp: Vec<_> = g.pos.iter().map(|q| (q[0], [q[1] as f64 * qp, q[2] as f64 * qp, q[3] as f64 * qp])).collect();
        let vv: Vec<_> = g.mira.iter().map(|q| (q[0], [q[1] as f64 * qm, q[2] as f64 * qm, 0.0])).collect();
        let un = continuo(&s.mira);
        for i in 0..s.t.len() { ep.push(d(interp(&pp, s.t[i]), s.pos[i])); ev.push(d(interp(&vv, s.t[i]), un[i])); }
    }
    let est = |v: &mut Vec<f64>| { v.sort_by(f64::total_cmp); [v.iter().sum::<f64>() / v.len() as f64, v[v.len() * 95 / 100], *v.last().unwrap()] };
    (b.len(), est(&mut ep), est(&mut ev))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ida_y_vuelta() {
        let tr: Vec<Tramo> = (0..12u32).map(|k| {
            let n = 1 + (k as i64 * 37) % 200;
            Tramo { ronda: 1 + k / 3, jugador: k % 10, t: (0..n).map(|i| 5000 + k as i64 * 400 + i).collect(),
                pos: (0..n).map(|i| [-1500.0 + (i * i % 91) as f64 * 9.0, 800.0 - i as f64 * 15.0, (i / 50) as f64 * 64.0]).collect(),
                mira: (0..n).map(|i| [((i * 23) as f64 + 180.0).rem_euclid(360.0) - 180.0, (i % 30) as f64 - 15.0, 0.0]).collect() }
        }).collect();
        let orden = [3, 1, 0, 2, 255, 4];
        let (o, r) = descodificar(&codificar(&orden, &tr, POR_DEFECTO)).unwrap();
        assert_eq!(o, orden);
        assert_eq!(r, simplificar(&tr, POR_DEFECTO));
        let (_, p, v) = medir(&orden, &tr, POR_DEFECTO);
        assert!(p[2] <= 4.0 + 2.0 * 0.87 && v[2] <= 1.0 + 0.5 * 0.71, "{p:?} {v:?}");
    }
}
