//! Análisis de una demo: métricas de los 10 jugadores (port de analyze.py, mismas definiciones).
use crate::demo::{Demo, Ev};
use crate::geometry::VisibilityMesh;
use crate::recorridos::{self, Tramo};
use ahash::{AHashMap, AHashSet};
use serde_json::{json, Map, Value};

const TICKRATE: i32 = 64;
const STEP: i32 = 4;
const SPS: usize = (TICKRATE / STEP) as usize; // muestras por segundo
const HEAR_DIST: f64 = 1100.0;
const SHIFT_DIST: f64 = 1500.0; // a más distancia, un enemigo localizado no oye tus pasos
const FLOOR_DEG: f64 = 12.0;
const NO_GUN: &[&str] = &["knife", "bayonet", "grenade", "flashbang", "smokegrenade", "molotov", "incgrenade", "decoy", "c4", "taser", "healthshot"];
const AUTO: &[&str] = &["ak47", "m4a1", "m4a1_silencer", "galilar", "famas", "aug", "sg556", "mac10", "mp9", "mp7", "mp5sd", "ump45", "p90", "bizon", "m249", "negev", "cz75a"];
const SHOTGUN: &[&str] = &["nova", "xm1014", "mag7", "sawedoff"];
const NADE_DMG: &[&str] = &["hegrenade", "inferno", "molotov", "incgrenade", "planted_c4", ""];

fn max_speed(w: &str) -> f64 {
    match w {
        "ak47" | "galilar" | "scar20" | "g3sg1" => 215.0,
        "m4a1" | "m4a1_silencer" => 225.0,
        "famas" | "aug" | "revolver" | "mp7" => 220.0,
        "sg556" => 210.0,
        "awp" => 200.0,
        "ssg08" | "deagle" | "ump45" | "p90" => 230.0,
        "mp5sd" => 235.0,
        "m249" => 195.0,
        "negev" => 150.0,
        "glock" | "hkp2000" | "usp_silencer" | "p250" | "fiveseven" | "tec9" | "cz75a" | "elite" | "mac10" | "mp9" | "bizon" => 240.0,
        _ => 230.0,
    }
}

/// "TopofMid" -> "Top of Mid", "BombsiteB" -> "Bombsite B"
fn pretty_place(x: &str) -> String {
    let c: Vec<char> = x.chars().collect();
    let mut o = String::new();
    for (i, ch) in c.iter().enumerate() {
        if i > 0 && ch.is_uppercase() && (c[i - 1].is_lowercase() || c[i - 1].is_ascii_digit()) { o.push(' '); }
        if i > 0 && ch.is_ascii_digit() && c[i - 1].is_alphabetic() { o.push(' '); }
        o.push(*ch);
    }
    o.replace("Topof", "Top of").replace(" Of ", " of ")
}

fn pretty_weapon(w: &str) -> String {
    match w {
        "ak47" => "AK-47", "m4a1" => "M4A4", "m4a1_silencer" => "M4A1-S", "usp_silencer" => "USP-S", "hkp2000" => "P2000", "glock" => "Glock",
        "deagle" => "Desert Eagle", "awp" => "AWP", "ssg08" => "SSG 08", "galilar" => "Galil", "famas" => "FAMAS", "aug" => "AUG", "sg556" => "SG 553",
        "p250" => "P250", "fiveseven" => "Five-SeveN", "tec9" => "Tec-9", "cz75a" => "CZ75", "elite" => "Dual Berettas", "mac10" => "MAC-10", "mp9" => "MP9",
        "mp7" => "MP7", "mp5sd" => "MP5-SD", "ump45" => "UMP-45", "p90" => "P90", "bizon" => "PP-Bizon", "revolver" => "R8",
        _ => return w.to_uppercase(),
    }.to_string()
}

fn no_gun(w: &str) -> bool {
    NO_GUN.iter().any(|x| w.contains(x))
}

fn ang_diff(a: f64, b: f64) -> f64 {
    (a - b + 180.0).rem_euclid(360.0) - 180.0
}

fn view_to(s: [f64; 3], d: [f64; 3]) -> (f64, f64) {
    let (dx, dy, dz) = (d[0] - s[0], d[1] - s[1], d[2] - s[2]);
    (dy.atan2(dx).to_degrees(), -(dz.atan2(dx.hypot(dy))).to_degrees())
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn seg_point_dist(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let dd = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2] + 1e-9;
    let t = ((ac[0] * ab[0] + ac[1] * ab[1] + ac[2] * ab[2]) / dd).clamp(0.0, 1.0);
    dist([a[0] + t * ab[0], a[1] + t * ab[1], a[2] + t * ab[2]], c)
}

/// Douglas-Peucker en el plano: deja solo los puntos donde cambia el recorrido
fn simplify(p: &[[f64; 3]], eps: f64) -> Vec<[f64; 3]> {
    if p.len() < 3 { return p.to_vec(); }
    let mut keep = vec![false; p.len()];
    keep[0] = true;
    keep[p.len() - 1] = true;
    let mut st = vec![(0usize, p.len() - 1)];
    while let Some((a, b)) = st.pop() {
        let (ax, ay, bx, by) = (p[a][0], p[a][1], p[b][0], p[b][1]);
        let (dx, dy) = (bx - ax, by - ay);
        let l = (dx * dx + dy * dy).sqrt().max(1e-9);
        let (mut best, mut bi) = (0.0, 0);
        for i in a + 1..b {
            let d = ((p[i][0] - ax) * dy - (p[i][1] - ay) * dx).abs() / l;
            if d > best { best = d; bi = i; }
        }
        if best > eps { keep[bi] = true; st.push((a, bi)); st.push((bi, b)); }
    }
    p.iter().zip(keep).filter(|(_, k)| *k).map(|(q, _)| *q).collect()
}

fn median(v: &[f64]) -> f64 {
    let mut x: Vec<f64> = v.iter().copied().filter(|y| !y.is_nan()).collect();
    if x.is_empty() {
        return 0.0;
    }
    x.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = x.len();
    if n % 2 == 1 { x[n / 2] } else { (x[n / 2 - 1] + x[n / 2]) / 2.0 }
}

/// primer índice con v[i] >= x (np.searchsorted, lado izquierdo)
fn ss<T: PartialOrd + Copy>(v: &[T], x: T) -> usize {
    v.partition_point(|y| *y < x)
}

/// estado muestreado (T muestras × N jugadores)
struct S {
    p: Vec<u64>,
    idx: AHashMap<u64, usize>,
    ticks: Vec<i32>,
    t: usize,
    n: usize,
    x: Vec<f64>, y: Vec<f64>, z: Vec<f64>, pitch: Vec<f64>, yaw: Vec<f64>, team: Vec<f64>,
    alive: Vec<bool>, walk: Vec<bool>, duck: Vec<bool>, live: Vec<bool>,
    spotted: Vec<Vec<u64>>,
    rnd: Vec<i32>,
    speed: Vec<f64>,
}

impl S {
    #[inline] fn i(&self, t: usize, p: usize) -> usize { t * self.n + p }
    fn eye(&self, t: usize, p: usize) -> [f64; 3] {
        let k = self.i(t, p);
        [self.x[k], self.y[k], self.z[k] + if self.duck[k] { 46.0 } else { 64.0 }]
    }
    fn ns(&self, tick: i32) -> usize {
        ss(&self.ticks, tick).min(self.t - 1)
    }
    fn team(&self, t: usize, p: usize) -> f64 { self.team[self.i(t, p)] }
    fn alive(&self, t: usize, p: usize) -> bool { self.alive[self.i(t, p)] }
    fn yaw_off(&self, t: usize, v: usize, q: usize) -> f64 {
        let (yw, _) = view_to(self.eye(t, v), self.eye(t, q));
        ang_diff(self.yaw[self.i(t, v)], yw).abs()
    }
}

// NaN != x es cierto en numpy; replicamos esa semántica
fn ne(a: f64, b: f64) -> bool { !(a == b) }

// ---------- efecto de humos y fuegos ----------
const R_HUMO: f64 = 140.0;
const R_FUEGO: f64 = 150.0;

/// Una granada que ocupa un sitio durante un rato (humo o fuego)
struct Zona { quien: usize, t0: usize, t1: usize, c: [f64; 3], r: f64 }

/// Lo que consigue un humo, en muestras (`SPS` por segundo) o en número de rivales
#[derive(Default)]
struct EfectoHumo { tapa: u32, puerta: u32, frena: u32, cruza: u32 }

impl EfectoHumo {
    /// medio segundo tapando a un rival que miraba hacia uno de los tuyos, un segundo cerrando un paso que vigiláis,
    /// o un rival que iba corriendo y se para o se da la vuelta. `cruza` es solo informativo: en los mismos sitios sin humo
    /// pasa igual de a menudo, así que no demuestra que el humo hiciera algo
    fn util(&self) -> bool { self.tapa as usize >= SPS / 2 || self.puerta as usize >= SPS || self.frena > 0 }
}

fn libre(mesh: &VisibilityMesh, a: [f64; 3], b: [f64; 3]) -> bool {
    mesh.is_visible([a[0] as f32, a[1] as f32, a[2] as f32], [b[0] as f32, b[1] as f32, b[2] as f32])
}

/// Rivales que iban corriendo hacia la zona y, sin llegar a pisarla ni tener a nadie a la vista, se paran o se dan la vuelta.
/// `hasta`: última muestra en la que puede empezar la aproximación. Comprobado con 5 partidas contra los mismos sitios sin granada:
/// con fuego se frena el 56 % (sin él, 16-24 %); con humo solo se distingue si les cae delante, en los 3 primeros segundos (31 % y ~17 %).
fn frenados(s: &S, mesh: &VisibilityMesh, en_duelo: &dyn Fn(usize, usize) -> bool, z: &Zona, hasta: usize) -> u32 {
    const D: usize = SPS / 4; // la velocidad se mide en cuartos de segundo
    let lado = s.team(z.t0, z.quien);
    let vel = |t: usize, p: usize| { let (a, b) = (s.i(t - D, p), s.i(t, p)); [(s.x[b] - s.x[a]) * 4.0, (s.y[b] - s.y[a]) * 4.0] };
    let hacia = |t: usize, p: usize| { let k = s.i(t, p); [z.c[0] - s.x[k], z.c[1] - s.y[k]] };
    let frena = |p: usize, t: usize| -> bool {
        let fin = t + 5 * SPS / 2;
        if t < D || fin >= s.t || s.rnd[fin] != s.rnd[t] || !s.alive(t, p) || !s.alive(t + 2 * SPS, p) || !ne(s.team(t, p), lado) { return false; }
        let (v, h) = (vel(t, p), hacia(t, p));
        let (sp, dh) = (v[0].hypot(v[1]), h[0].hypot(h[1]));
        if !(sp > 130.0 && sp < 450.0) || dh < z.r + 20.0 || dh > z.r + 400.0 || (s.z[s.i(t, p)] - z.c[2]).abs() > 120.0 { return false; }
        // su camino pasa por la zona
        if v[0] * h[0] + v[1] * h[1] <= 0.0 || (v[0] * h[1] - v[1] * h[0]).abs() / sp > z.r * 0.8 { return false; }
        if (t..=fin).any(|u| { let h = hacia(u, p); h[0].hypot(h[1]) < z.r - 10.0 }) { return false; }
        let para = (t + 1..=t + SPS).any(|u| {
            let (v, h) = (vel(u, p), hacia(u, p));
            let sp = v[0].hypot(v[1]);
            sp < 50.0 || (sp > 100.0 && (v[0] * h[0] + v[1] * h[1]) / (sp * h[0].hypot(h[1])) < -0.3)
        });
        para && !(t..=t + SPS).any(|u| en_duelo(u, p)) && libre(mesh, s.eye(t, p), [z.c[0], z.c[1], z.c[2] + 50.0])
    };
    (0..s.n).filter(|&p| p != z.quien && (z.t0..z.t1.min(hasta)).any(|t| frena(p, t))).count() as u32
}

/// `golpes(a, v)`: ticks en los que `a` hizo daño a `v`, en orden
fn efecto_humo(s: &S, mesh: &VisibilityMesh, en_duelo: &dyn Fn(usize, usize) -> bool, golpes: &dyn Fn(usize, usize) -> Vec<i32>, z: &Zona) -> EfectoHumo {
    let mut o = EfectoHumo { frena: frenados(s, mesh, en_duelo, z, z.t0 + 3 * SPS), ..Default::default() };
    let lado = s.team(z.t0, z.quien);
    let centro = [z.c[0], z.c[1], z.c[2] + 60.0];
    let suyo = |t: usize, p: usize| s.alive(t, p) && s.team(t, p) == lado;
    let rival = |t: usize, q: usize| s.alive(t, q) && ne(s.team(t, q), lado);
    let lleno = z.t0 + SPS; // tarda alrededor de un segundo en abrirse
    for q in 0..s.n {
        let mut dentro: Option<(usize, usize)> = None; // (entra, última muestra dentro)
        for t in lleno..z.t1 {
            if !rival(t, q) { continue; }
            let ojo = s.eye(t, q);
            if dist(ojo, centro) < R_HUMO {
                dentro = Some((dentro.map_or(t, |d| d.0), t));
                continue;
            }
            // tapa: mira hacia uno de los tuyos, sin pared en medio, y el humo se lo esconde
            if (0..s.n).any(|p| suyo(t, p) && s.yaw_off(t, q, p) < 45.0 && seg_point_dist(ojo, s.eye(t, p), centro) < R_HUMO && libre(mesh, ojo, s.eye(t, p))) {
                o.tapa += 1;
                continue;
            }
            // puerta: tiene delante el paso tapado y al otro lado hay alguien de los tuyos esperando
            let d = [centro[0] - ojo[0], centro[1] - ojo[1]];
            let l = d[0].hypot(d[1]);
            if l > 900.0 || (ojo[2] - centro[2]).abs() > 150.0 || ang_diff(s.yaw[s.i(t, q)], view_to(ojo, centro).0).abs() > 30.0 { continue; }
            let detras = [centro[0] + d[0] / l * 250.0, centro[1] + d[1] / l * 250.0, centro[2]];
            let espera = (0..s.n).any(|p| suyo(t, p) && { let e = s.eye(t, p); dist(e, centro) < 600.0 && d[0] * (e[0] - centro[0]) + d[1] * (e[1] - centro[1]) > 0.0 });
            if espera && libre(mesh, ojo, detras) { o.puerta += 1; }
        }
        // cruza: desde que entra hasta 2 s después de salir, uno de los tuyos le da antes de que él le dé a nadie
        if let Some((a, b)) = dentro {
            let (a, b) = (s.ticks[a], s.ticks[b] + 2 * TICKRATE);
            let primero = |x: usize, y: usize| golpes(x, y).into_iter().find(|h| *h >= a && *h <= b);
            let mios = || (0..s.n).filter(|&p| s.team(z.t0, p) == lado);
            let da = mios().filter_map(|p| primero(p, q)).min();
            let recibe = mios().filter_map(|p| primero(q, p)).min();
            if da.is_some_and(|d| recibe.map_or(true, |r| d < r)) { o.cruza += 1; }
        }
    }
    o
}

pub struct Extra {
    pub fecha: i64,
    pub me: u64,
    pub demo_name: String,
}

pub fn analyze(bytes: &[u8], mesh_for: &dyn Fn(&str) -> Option<VisibilityMesh>, ex: &Extra) -> Result<Value, String> {
    let d = Demo::new(bytes);
    let header = d.header();
    let map_name = header.get("map_name").cloned().unwrap_or_default();
    let evn = ["player_death", "player_hurt", "weapon_fire", "player_footstep", "player_blind", "round_freeze_end",
        "round_officially_ended", "smokegrenade_detonate", "smokegrenade_expired", "rank_update", "round_announce_match_start", "bomb_planted",
        "flashbang_detonate", "hegrenade_detonate", "inferno_startburn", "inferno_expire", "round_end"];
    let ev = d.events(&evn)?;
    let e = |n: &str| -> &Vec<Ev> { &ev[n] };
    let last = e("player_death").iter().chain(e("round_officially_ended").iter()).map(|x| x.tick).max().unwrap_or(0);

    let mut freeze: Vec<i32> = e("round_freeze_end").iter().map(|x| x.tick).collect();
    freeze.sort();
    let start_tick = e("round_announce_match_start").iter().map(|x| x.tick).max().unwrap_or(*freeze.first().unwrap_or(&0));
    freeze.retain(|&f| f >= start_tick);
    let n_rounds = freeze.len().max(1) as f64;

    // ticks exactos extra: primeros disparos (counter-strafe) y muertes (inventario)
    let mut fires_by: AHashMap<u64, Vec<(i32, String)>> = AHashMap::default();
    for r in e("weapon_fire") {
        if r.tick < start_tick { continue; }
        let w = r.s("weapon").replace("weapon_", "");
        if no_gun(&w) { continue; }
        fires_by.entry(r.sid("user_steamid")).or_default().push((r.tick, w));
    }
    let mut firsts: Vec<(u64, i32, String)> = vec![];
    for (s, g) in &fires_by {
        let mut prev = i32::MIN / 2;
        for (t, w) in g {
            if (t - prev) as f64 > 0.35 * TICKRATE as f64 { firsts.push((*s, *t, w.clone())); }
            prev = *t;
        }
    }
    let deaths: Vec<&Ev> = e("player_death").iter().filter(|r| r.tick >= start_tick).collect();
    let mut extra: AHashSet<i32> = AHashSet::default();
    for (_, t, _) in &firsts { extra.insert(*t); extra.insert(t - 2); }
    for r in &deaths { extra.insert(r.tick - 2); }
    for &f in &freeze { extra.insert(f + 3 * TICKRATE); } // valor del equipo comprado
    let mut want: Vec<i32> = (0..=last + STEP).step_by(STEP as usize).collect();
    want.extend(extra.iter().copied());
    want.sort(); want.dedup();
    let props = ["X", "Y", "Z", "pitch", "yaw", "is_walking", "is_alive", "ducking", "team_num", "active_weapon_name",
        "approximate_spotted_by", "is_freeze_period", "is_warmup_period", "total_rounds_played", "last_place_name", "health",
        "inventory", "team_rounds_total", "current_equip_value"];
    let tb = d.ticks(&props, want)?;
    let (tt, sid, names_c) = (tb.f("tick"), tb.u("steamid"), tb.s("name"));
    let (cx, cy, cz) = (tb.f("X"), tb.f("Y"), tb.f("Z"));

    // posiciones exactas en ticks extra; inventario
    let mut pos: AHashMap<(u64, i32), [f64; 3]> = AHashMap::default();
    let mut inv: AHashMap<(u64, i32), &Vec<String>> = AHashMap::default();
    let invc = tb.ls("inventory");
    let ceq = tb.f("current_equip_value");
    let mut equip: AHashMap<(u64, i32), f64> = AHashMap::default();
    for k in 0..tb.n {
        let tk = tt[k] as i32;
        if extra.contains(&tk) {
            pos.insert((sid[k], tk), [cx[k], cy[k], cz[k]]);
            if let Some(v) = invc.get(k) { inv.insert((sid[k], tk), v); }
            if let Some(&q) = ceq.get(k) { if !q.is_nan() { equip.insert((sid[k], tk), q); } }
        }
    }

    // ---- tabla muestreada ----
    let mut players: Vec<u64> = sid.iter().copied().collect::<AHashSet<_>>().into_iter().collect();
    players.sort_by_key(|s| s.to_string());
    let idx: AHashMap<u64, usize> = players.iter().enumerate().map(|(i, s)| (*s, i)).collect();
    let mut names: AHashMap<u64, String> = AHashMap::default();
    for k in 0..tb.n { names.entry(sid[k]).or_insert_with(|| names_c.get(k).cloned().unwrap_or_default()); }
    let mut tl: Vec<i32> = tt.iter().map(|x| *x as i32).filter(|x| x % STEP == 0).collect::<AHashSet<_>>().into_iter().collect();
    tl.sort();
    let tpos: AHashMap<i32, usize> = tl.iter().enumerate().map(|(i, t)| (*t, i)).collect();
    let (t_n, n_n) = (tl.len(), players.len());
    if t_n < 2 || n_n == 0 { return Err("demo vacía".into()); }
    let sz = t_n * n_n;
    let mut s = S {
        p: players.clone(), idx: idx.clone(), ticks: tl.clone(), t: t_n, n: n_n,
        x: vec![f64::NAN; sz], y: vec![f64::NAN; sz], z: vec![f64::NAN; sz], pitch: vec![f64::NAN; sz], yaw: vec![f64::NAN; sz],
        team: vec![f64::NAN; sz], alive: vec![false; sz], walk: vec![false; sz], duck: vec![false; sz], live: vec![false; sz],
        spotted: vec![vec![]; sz], rnd: vec![0; t_n], speed: vec![f64::NAN; sz],
    };
    let mut place = vec![String::new(); sz];
    let mut trt = vec![f64::NAN; sz];
    let (cp_, cyaw, cteam, cal, cwk, cdk, cfz, cwu, crd, cpl, csp, ctr) = (tb.f("pitch"), tb.f("yaw"), tb.f("team_num"), tb.b("is_alive"),
        tb.b("is_walking"), tb.b("ducking"), tb.b("is_freeze_period"), tb.b("is_warmup_period"), tb.f("total_rounds_played"),
        tb.s("last_place_name"), tb.lu("approximate_spotted_by"), tb.f("team_rounds_total"));
    for k in 0..tb.n {
        let Some(&t) = tpos.get(&(tt[k] as i32)) else { continue };
        let i = t * n_n + idx[&sid[k]];
        s.x[i] = cx[k]; s.y[i] = cy[k]; s.z[i] = cz[k]; s.pitch[i] = cp_[k]; s.yaw[i] = cyaw[k]; s.team[i] = cteam[k];
        s.alive[i] = cal[k].unwrap_or(false); s.walk[i] = cwk[k].unwrap_or(false); s.duck[i] = cdk[k].unwrap_or(false);
        s.live[i] = !(cfz[k].unwrap_or(true) || cwu[k].unwrap_or(true));
        s.rnd[t] = if crd[k].is_nan() { 1 } else { crd[k] as i32 + 1 };
        place[i] = cpl.get(k).cloned().unwrap_or_default();
        s.spotted[i] = csp.get(k).cloned().unwrap_or_default();
        trt[i] = ctr.get(k).copied().unwrap_or(f64::NAN);
    }
    for t in 1..t_n {
        for p in 0..n_n {
            let (a, b) = ((t - 1) * n_n + p, t * n_n + p);
            let v = (s.x[b] - s.x[a]).hypot(s.y[b] - s.y[a]) * (TICKRATE / STEP) as f64;
            s.speed[b] = if v > 450.0 { f64::NAN } else { v };
        }
    }
    let live_any: Vec<bool> = (0..t_n).map(|t| (0..n_n).any(|p| s.live[t * n_n + p])).collect();
    let live_a: Vec<bool> = (0..sz).map(|i| s.live[i] && s.alive[i] && s.ticks[i / n_n] >= start_tick).collect();
    // distancia al enemigo vivo más cercano
    let mut edist = vec![f64::INFINITY; sz];
    for t in 0..t_n {
        for p in 0..n_n {
            for q in 0..n_n {
                if p == q { continue; }
                let (a, b) = (t * n_n + p, t * n_n + q);
                let dd = ((s.x[a] - s.x[b]).powi(2) + (s.y[a] - s.y[b]).powi(2) + (s.z[a] - s.z[b]).powi(2)).sqrt();
                if ne(s.team[a], s.team[b]) && s.alive[b] && dd < edist[a] { edist[a] = dd; }
            }
        }
    }

    // información: para cada jugador y momento, ¿hay algún enemigo vivo del que su equipo no sepa dónde está?
    // (visto por alguien del equipo en los últimos 5 s = localizado). sin_info[k] = hay enemigos sin localizar;
    // dist_conocida[k] = distancia al enemigo localizado más cercano
    let mut sin_info = vec![false; sz];
    let mut visto: Vec<[usize; 2]> = vec![[usize::MAX; 2]; n_n]; // [visto por T, visto por CT] (índice de muestra)
    for t in 0..t_n {
        for q in 0..n_n {
            for v in &s.spotted[t * n_n + q] {
                if let Some(&vi) = idx.get(v) {
                    let tm = s.team(t, vi);
                    if tm == 2.0 { visto[q][0] = t; } else if tm == 3.0 { visto[q][1] = t; }
                }
            }
        }
        for p in 0..n_n {
            let k = t * n_n + p;
            let tm = s.team[k];
            let lado = if tm == 2.0 { 0 } else if tm == 3.0 { 1 } else { continue };
            sin_info[k] = (0..n_n).any(|q| q != p && s.alive(t, q) && ne(s.team(t, q), tm)
                && (visto[q][lado] == usize::MAX || t > visto[q][lado] + 5 * SPS));
        }
    }

    // detalle solo del jugador objetivo: momentos concretos y puntos para el mapa
    let im = idx.get(&ex.me).copied();
    let mut ejemplos: AHashMap<&'static str, Vec<String>> = AHashMap::default();
    let mut exm = |k: &'static str, txt: String| { let v = ejemplos.entry(k).or_default(); if v.len() < 6 { v.push(txt); } };
    let (mut ruido, mut shiftp): (Vec<[i32; 4]>, Vec<[i32; 4]>) = (vec![], vec![]);
    let when = |tick: i32| -> String {
        let r = s.rnd[s.ns(tick)];
        match freeze.iter().filter(|&&f| f <= tick).last() {
            Some(f) => { let el = (tick - f) / TICKRATE; format!("Ronda {r}, {}:{:02}", el / 60, el % 60) }
            None => format!("Ronda {r}"),
        }
    };
    let round_of = |tick: i32| -> i32 { freeze.iter().rposition(|&f| f <= tick).map(|i| i as i32 + 1).unwrap_or(0) };
    let pl = |t: usize, p: usize| -> String { let x = &place[t * n_n + p]; if x.is_empty() { "?".into() } else { pretty_place(x) } };
    let nm = |p: usize| -> String { names.get(&players[p]).cloned().unwrap_or_else(|| "?".into()) };
    let pt = |t: usize, p: usize| -> [i32; 3] { let k = t * n_n + p; [s.x[k] as i32, s.y[k] as i32, s.z[k] as i32] };

    let mut m: Vec<AHashMap<&'static str, f64>> = vec![AHashMap::default(); n_n];
    macro_rules! add { ($p:expr, $k:expr, $v:expr) => {{ let __v = $v; *m[$p].entry($k).or_insert(0.0) += __v; }} }
    macro_rules! set { ($p:expr, $k:expr, $v:expr) => {{ let __v = $v; m[$p].insert($k, __v); }} }
    macro_rules! get { ($p:expr, $k:expr) => { *m[$p].get($k).unwrap_or(&0.0) } }

    // ---------- 1. Mirar al suelo ----------
    for i in 0..n_n {
        let (mut mv, mut mvf, mut ct, mut ctf, mut pits) = (0.0, 0.0, 0.0, 0.0, vec![]);
        for t in 0..t_n {
            let k = t * n_n + i;
            if live_a[k] && s.speed[k] > 100.0 {
                mv += 1.0; pits.push(s.pitch[k]);
                if s.pitch[k] > FLOOR_DEG { mvf += 1.0; }
                if edist[k] < 1500.0 { ct += 1.0; if s.pitch[k] > FLOOR_DEG { ctf += 1.0; } }
            }
        }
        set!(i, "suelo_pct", if mv > 0.0 { mvf / mv * 100.0 } else { 0.0 });
        set!(i, "suelo_contacto_pct", if ct > 0.0 { ctf / ct * 100.0 } else { 0.0 });
        set!(i, "pitch_mov_mediana", median(&pits));
        if Some(i) == im {
            let bad = |t: usize| { let k = t * n_n + i; live_a[k] && s.speed[k] > 100.0 && edist[k] < 1500.0 && s.pitch[k] > FLOOR_DEG };
            let mut t = 0;
            while t < t_n {
                if bad(t) {
                    let mut u2 = t;
                    while u2 < t_n && bad(u2) { u2 += 1; }
                    if u2 - t >= 8 {
                        exm("suelo_contacto_pct", format!("{} · {}: {:.1} s moviéndote con la mira hacia el suelo y un enemigo a {:.0} u",
                            when(s.ticks[t]), pl(t, i), (u2 - t) as f64 * STEP as f64 / TICKRATE as f64, edist[t * n_n + i]));
                    }
                    t = u2;
                }
                t += 1;
            }
        }
    }

    // ---------- 2. Pasos con contexto ----------
    let plants: Vec<i32> = e("bomb_planted").iter().map(|x| x.tick).collect();
    let planted = |tick: i32| { let r = s.rnd[s.ns(tick)]; plants.iter().any(|&pt| s.rnd[s.ns(pt)] == r && pt <= tick) };
    let fs: Vec<(i32, u64)> = e("player_footstep").iter().filter(|r| r.tick >= start_tick).map(|r| (r.tick, r.sid("user_steamid"))).collect();
    let fs_t: Vec<i32> = fs.iter().map(|x| x.0).collect();
    let shots: Vec<(i32, u64)> = e("weapon_fire").iter().map(|r| (r.tick, r.sid("user_steamid"))).collect();
    let hurts: Vec<(i32, u64)> = e("player_hurt").iter().map(|r| (r.tick, r.sid("attacker_steamid"))).collect();
    let hurt_t: Vec<i32> = hurts.iter().map(|x| x.0).collect();
    let shot_t: Vec<i32> = shots.iter().map(|x| x.0).collect();
    for i in 0..n_n { set!(i, "pasos_total", 0.0); set!(i, "pasos_cerca_enemigo", 0.0); set!(i, "pasos_malos", 0.0); }
    let mut last_ex = i32::MIN / 2;
    for &(tick, who) in &fs {
        let Some(&i) = idx.get(&who) else { continue };
        add!(i, "pasos_total", 1.0);
        let t = s.ns(tick);
        if !(edist[t * n_n + i] < HEAR_DIST) { continue; }
        add!(i, "pasos_cerca_enemigo", 1.0);
        if planted(tick) { continue; }
        let my = s.team(t, i);
        let t4 = t.saturating_sub(4 * SPS);
        let seen = (t4..=t).any(|u| s.spotted[u * n_n + i].iter().any(|v| idx.get(v).map_or(false, |&vi| ne(s.team(u, vi), my))));
        if seen { continue; }
        let mates: AHashSet<u64> = (0..n_n).filter(|&k| k != i && s.team(t, k) == my && s.alive(t, k) && dist(s.eye(t, i), s.eye(t, k)) < 700.0)
            .map(|k| players[k]).collect();
        if !mates.is_empty() {
            let (lo, hi) = (ss(&fs_t, tick - TICKRATE), ss(&fs_t, tick + TICKRATE));
            if fs[lo..hi].iter().any(|x| mates.contains(&x.1)) { continue; }
        }
        let (lo, hi) = (ss(&shot_t, tick - 3 * TICKRATE), ss(&shot_t, tick));
        let fight = shots[lo..hi].iter().any(|x| idx.get(&x.1).map_or(false, |&xi| s.alive(t, xi) && dist(s.eye(t, i), s.eye(t, xi)) < 1200.0));
        if fight { continue; }
        // correr uno o dos metros para asomar rápido y matar no es un error: si justo después hace daño, no cuenta
        let (lo, hi) = (ss(&hurt_t, tick), ss(&hurt_t, tick + 5 * TICKRATE / 2));
        if hurts[lo..hi].iter().any(|x| x.1 == who) { continue; }
        add!(i, "pasos_malos", 1.0);
        if Some(i) == im {
            { let q = pt(t, i); ruido.push([q[0], q[1], q[2], round_of(tick)]); }
            if tick - last_ex > 5 * TICKRATE {
                exm("pasos_cerca_por_ronda", format!("{} · {}: corres solo, sin que te hayan visto, con un enemigo a {:.0} u", when(tick), pl(t, i), edist[t * n_n + i]));
                last_ex = tick;
            }
        }
    }
    for i in 0..n_n {
        // shift innecesario = andando sin necesidad: todos los enemigos vivos están localizados y ninguno lo bastante cerca
        // para oírte. Si alguno no está localizado (no se sabe dónde está), ir en shift es lo correcto aunque esté lejos.
        let inutil = |t: usize| { let k = t * n_n + i; live_a[k] && s.walk[k] && s.speed[k] > 40.0 && !sin_info[k] && edist[k] > SHIFT_DIST };
        let slow = (0..t_n).filter(|&t| inutil(t)).count() as f64;
        let sec = slow * STEP as f64 / TICKRATE as f64;
        if Some(i) == im {
            let mut last = usize::MAX;
            for t in 0..t_n {
                if inutil(t) && (last == usize::MAX || t >= last + SPS / 2) && shiftp.len() < 400 {
                    { let q = pt(t, i); shiftp.push([q[0], q[1], q[2], round_of(s.ticks[t])]); }
                    last = t;
                }
            }
        }
        set!(i, "shift_innecesario_s", sec);
        set!(i, "shift_innecesario_ronda", sec / n_rounds);
        set!(i, "pasos_cerca_por_ronda", get!(i, "pasos_malos") / n_rounds);
    }

    // ---------- 3. Counter-strafe ----------
    for i in 0..n_n { set!(i, "disparos", 0.0); set!(i, "disparos_moviendo", 0.0); set!(i, "disparos_aire", 0.0); }
    for (who, tick, w) in &firsts {
        let (Some(a), Some(b), Some(&i)) = (pos.get(&(*who, tick - 2)), pos.get(&(*who, *tick)), idx.get(who)) else { continue };
        let v = (b[0] - a[0]).hypot(b[1] - a[1]) * TICKRATE as f64 / 2.0;
        if !(v <= 450.0) { continue; }
        let lim = 0.34 * max_speed(w);
        add!(i, "disparos", 1.0);
        if (b[2] - a[2]).abs() > 3.0 { add!(i, "disparos_aire", 1.0); }
        if v > lim {
            add!(i, "disparos_moviendo", 1.0);
            if Some(i) == im && v > lim * 1.5 {
                exm("strafe_ok_pct", format!("{} · {}: primer disparo con {} a {v:.0} u/s (preciso solo por debajo de {lim:.0})", when(*tick), pl(s.ns(*tick), i), pretty_weapon(w)));
            }
        }
    }
    for i in 0..n_n {
        let dsp = get!(i, "disparos");
        set!(i, "strafe_mal_pct", if dsp > 0.0 { get!(i, "disparos_moviendo") / dsp * 100.0 } else { 0.0 });
    }

    // ---------- 4. Línea de visión ----------
    let exp: AHashMap<i64, i32> = e("smokegrenade_expired").iter().map(|r| (r.n("entityid") as i64, r.tick)).collect();
    let smokes: Vec<(i32, i32, [f64; 3])> = e("smokegrenade_detonate").iter()
        .map(|r| (r.tick, *exp.get(&(r.n("entityid") as i64)).unwrap_or(&(r.tick + 22 * TICKRATE)), [r.n("x"), r.n("y"), r.n("z") + 60.0])).collect();
    let mesh = mesh_for(&map_name);
    // sin la malla 3D del mapa solo queda el "spotted" del radar, demasiado basto para medir visión
    let sin_malla = mesh.is_none();
    let mut vis: Vec<Vec<(u8, u8, bool)>> = vec![vec![]; t_n];
    let mut smoke_block = vec![0u32; smokes.len()]; // muestras en las que cada humo cortó una línea de visión entre rivales
    for t in 0..t_n {
        if !live_any[t] { continue; }
        for v in 0..n_n {
            if !s.alive(t, v) { continue; }
            for q in v + 1..n_n {
                if !s.alive(t, q) || !ne(s.team(t, v), s.team(t, q)) { continue; }
                let (a, b) = (s.eye(t, v), s.eye(t, q));
                let mut o = match &mesh {
                    Some(mm) => mm.is_visible([a[0] as f32, a[1] as f32, a[2] as f32], [b[0] as f32, b[1] as f32, b[2] as f32]),
                    None => s.spotted[t * n_n + q].contains(&players[v]),
                };
                if o {
                    let tick = s.ticks[t];
                    for (si, (t0, t1, c)) in smokes.iter().enumerate() {
                        if t0 + 3 * TICKRATE <= tick && tick <= *t1 && seg_point_dist(a, b, *c) < 140.0 { o = false; smoke_block[si] += 1; break; }
                    }
                }
                vis[t].push((v as u8, q as u8, o));
                vis[t].push((q as u8, v as u8, o));
            }
        }
    }
    let visible = |t: usize, v: usize, q: usize| vis[t].iter().any(|&(a, b, o)| a as usize == v && b as usize == q && o);

    let (mut errs, mut verr, mut fuera) = (vec![vec![]; n_n], vec![vec![]; n_n], vec![0.0; n_n]);
    // limpieza de ángulos: al avanzar, ¿el enemigo que te pilla estaba dentro de tu ángulo de visión?
    // Solo cuentan los que te tocaba limpiar a ti. Fuera quedan:
    //  · compañero: en los 8 s anteriores un compañero vivo pasó por ese sitio, o lo tuvo a la vista y mirando hacia allí
    //  · recién llegado: el rival no estaba ahí un segundo antes (se ha movido más de 150 u): mirar esa esquina no habría servido
    let (mut av_n, mut av_mal) = (vec![0.0; n_n], vec![0.0; n_n]);
    let (mut av_comp, mut av_lleg) = (vec![0.0; n_n], vec![0.0; n_n]);
    let limpio_companero = |t: usize, v: usize, sitio: [f64; 3]| (0..n_n).any(|c| c != v && !ne(s.team(t, c), s.team(t, v))
        && (t.saturating_sub(8 * SPS)..t).step_by(SPS / 4).any(|u| {
            if !s.alive(u, c) || s.rnd[u] != s.rnd[t] { return false; }
            let o = s.eye(u, c);
            let d = dist(o, sitio);
            if d < 200.0 { return true; }
            if d > 2000.0 || ang_diff(s.yaw[u * n_n + c], view_to(o, sitio).0).abs() > 40.0 { return false; }
            mesh.as_ref().map_or(false, |m| m.is_visible([o[0] as f32, o[1] as f32, o[2] as f32], [sitio[0] as f32, sitio[1] as f32, sitio[2] as f32]))
        }));
    let mut last_vis: AHashMap<(u8, u8), usize> = AHashMap::default();
    let mut episodes: AHashMap<(usize, usize), Vec<usize>> = AHashMap::default();
    let mut last_v: AHashMap<(u8, u8), usize> = AHashMap::default();
    for t in 0..t_n {
        if s.ticks[t] < start_tick { continue; }
        for &(v, q, o) in &vis[t] {
            if !o { continue; }
            let pv = last_v.get(&(v, q)).copied();
            if pv.map_or(true, |p| t - p > SPS) { episodes.entry((v as usize, q as usize)).or_default().push(t); }
            last_v.insert((v, q), t);
            if !live_any[t] { continue; }
            let prev = last_vis.insert((v, q), t);
            if prev.map_or(false, |p| t - p <= SPS) { continue; }
            let (v, q) = (v as usize, q as usize);
            let (sr, ds) = (s.eye(t, v), s.eye(t, q));
            if dist(sr, ds) < 250.0 { continue; }
            let (yw, pw) = view_to(sr, ds);
            let k = t * n_n + v;
            let ey = ang_diff(s.yaw[k], yw);
            let ep = s.pitch[k] - pw;
            let antes = t.saturating_sub(SPS);
            if s.speed[k] <= 100.0 {
                // parado no estás avanzando: no hay ángulo que limpiar
            } else if s.rnd[antes] != s.rnd[t] || dist(s.eye(antes, q), ds) > 150.0 {
                av_lleg[v] += 1.0;
            } else if limpio_companero(t, v, ds) {
                av_comp[v] += 1.0;
            } else {
                av_n[v] += 1.0;
                if ey.abs() > 45.0 {
                    av_mal[v] += 1.0;
                    if Some(v) == im {
                        exm("angulos_pct", format!("{} · {}: avanzando, te aparece {} a {:.0}° de tu mira", when(s.ticks[t]), pl(t, v), nm(q), ey.abs()));
                    }
                }
            }
            if ey.abs() > 53.0 { fuera[v] += 1.0; continue; }
            errs[v].push(ey.hypot(ep));
            verr[v].push(ep);
        }
    }
    for i in 0..n_n {
        let n = errs[i].len() as f64;
        set!(i, "cp_n", n);
        set!(i, "cp_mediana", median(&errs[i]));
        set!(i, "cp_buena_pct", if n > 0.0 { errs[i].iter().filter(|x| **x < 5.0).count() as f64 / n * 100.0 } else { 0.0 });
        set!(i, "cp_vertical_mediana", median(&verr[i]));
        set!(i, "aparece_fuera_pct", if fuera[i] + n > 0.0 { fuera[i] / (fuera[i] + n) * 100.0 } else { 0.0 });
        set!(i, "angulos_n", av_n[i]);
        set!(i, "angulos_companero", av_comp[i]);
        set!(i, "angulos_recien_llegado", av_lleg[i]);
        set!(i, "angulos_pct", if av_n[i] > 0.0 { av_mal[i] / av_n[i] * 100.0 } else { 0.0 });
    }

    // ---------- 4b. TTD, reacción, precisión, recoil, giros ----------
    let hurt: Vec<&Ev> = e("player_hurt").iter().filter(|r| r.tick >= start_tick).collect();
    let mut hurt_by: AHashMap<(u64, u64), Vec<i32>> = AHashMap::default();
    let mut hurt_w: AHashMap<u64, Vec<(i32, String)>> = AHashMap::default();
    for r in &hurt {
        hurt_by.entry((r.sid("attacker_steamid"), r.sid("user_steamid"))).or_default().push(r.tick);
        hurt_w.entry(r.sid("attacker_steamid")).or_default().push((r.tick, r.s("weapon")));
    }
    let mut ttd = vec![vec![]; n_n];
    let mut react = vec![vec![]; n_n];
    let gun_fires: AHashMap<u64, Vec<(i32, String)>> = fires_by.iter()
        .map(|(k, v)| (*k, v.iter().filter(|(_, w)| !SHOTGUN.contains(&w.as_str())).cloned().collect())).collect();
    for (&(v, q), starts) in &episodes {
        let hs = hurt_by.get(&(players[v], players[q]));
        let ft: Vec<i32> = gun_fires.get(&players[v]).map(|f| f.iter().map(|x| x.0).collect()).unwrap_or_default();
        for &t in starts {
            if s.yaw_off(t, v, q) > 53.0 { continue; }
            let tick = s.ticks[t];
            if let Some(hs) = hs {
                let j = ss(hs, tick);
                if j < hs.len() && hs[j] - tick <= 3 * TICKRATE { ttd[v].push((hs[j] - tick) as f64 / TICKRATE as f64 * 1000.0); }
            }
            let j = ss(&ft, tick);
            if j < ft.len() && ft[j] - tick <= 2 * TICKRATE { react[v].push((ft[j] - tick) as f64 / TICKRATE as f64 * 1000.0); }
        }
    }
    for i in 0..n_n {
        set!(i, "reaccion_ms", median(&react[i]));
        set!(i, "reaccion_n", react[i].len() as f64);
        set!(i, "ttd_ms", median(&ttd[i]));
        set!(i, "ttd_n", ttd[i].len() as f64);
        let mut hv = hurt_w.get(&players[i]).cloned().unwrap_or_default();
        hv.sort();
        let ht: Vec<i32> = hv.iter().map(|h| h.0).collect();
        let (mut sh, mut hi_, mut fsh, mut fhi, mut ssh, mut shi) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        if let Some(fv) = gun_fires.get(&players[i]) {
            let (mut pt, mut pw, mut k) = (i32::MIN / 2, String::new(), 0);
            for (tick, w) in fv {
                k = if *w == pw && (tick - pt) as f64 <= 0.25 * TICKRATE as f64 { k + 1 } else { 1 };
                pt = *tick; pw = w.clone();
                let t = s.ns(*tick);
                if !(0..n_n).any(|q| q != i && visible(t, i, q)) { continue; }
                let (lo, hi) = (ss(&ht, *tick), ss(&ht, tick + 3));
                let hit = hv[lo..hi].iter().any(|h| !NADE_DMG.contains(&h.1.as_str()));
                let hf = hit as i32 as f64;
                sh += 1.0; hi_ += hf;
                if k == 1 { fsh += 1.0; fhi += hf; }
                if k >= 4 && AUTO.contains(&w.as_str()) { ssh += 1.0; shi += hf; }
            }
        }
        set!(i, "precision_pct", if sh > 0.0 { hi_ / sh * 100.0 } else { 0.0 }); set!(i, "precision_n", sh);
        set!(i, "primer_disparo_pct", if fsh > 0.0 { fhi / fsh * 100.0 } else { 0.0 }); set!(i, "primer_disparo_n", fsh);
        set!(i, "recoil_pct", if ssh > 0.0 { shi / ssh * 100.0 } else { 0.0 }); set!(i, "recoil_n", ssh);
        set!(i, "giro_tarde", 0.0); set!(i, "giro_ok", 0.0);
    }
    let win = 3 * SPS;
    for r in &deaths {
        let (v, a) = (r.sid("user_steamid"), r.sid("attacker_steamid"));
        let (Some(&iv), Some(&ia)) = (idx.get(&v), idx.get(&a)) else { continue };
        if v == a { continue; }
        let td = s.ns(r.tick);
        if let Some(t0) = episodes.get(&(iv, ia)).and_then(|st| st.iter().filter(|&&t| t + win >= td && t <= td).last().copied()) {
            if s.yaw_off(t0, iv, ia) > 60.0 && ((td - t0) as f64) * STEP as f64 >= 0.3 * TICKRATE as f64 {
                if !(t0..=td).any(|u| s.yaw_off(u, iv, ia) < 20.0) {
                    add!(iv, "giro_tarde", 1.0);
                    if Some(iv) == im {
                        exm("giro", format!("{} · {}: {} aparece a {:.0}° de tu mira y no llegas a girarte", when(r.tick), pl(td, iv), nm(ia), s.yaw_off(t0, iv, ia)));
                    }
                }
            }
        }
        if let Some(t0) = episodes.get(&(ia, iv)).and_then(|st| st.iter().filter(|&&t| t + win >= td && t <= td).last().copied()) {
            if s.yaw_off(t0, ia, iv) > 60.0 { add!(ia, "giro_ok", 1.0); }
        }
    }

    // ---------- 4b.2. Aim a matar y disparos innecesarios ----------
    // Cada bala, tras quitar las de después de acabar la ronda, es una de tres:
    //  · a matar: hay un rival visible (ni pared ni humo) y la mira está sobre él o casi. Solo estas cuentan para el aim.
    //  · con motivo: impacta, o en los últimos 3 s tu equipo ha visto, u oído disparar o correr, a un rival en esa dirección.
    //  · sin motivo: nada de lo anterior. Se perdonan las 3 primeras de cada tanda (prefire, comprobar una esquina).
    let rend_t: Vec<i32> = { let mut v: Vec<i32> = e("round_end").iter().map(|r| r.tick).collect(); v.sort(); v };
    let acabada = |tick: i32| match freeze.iter().rev().find(|&&f| f <= tick) {
        None => true,
        Some(&f) => { let j = ss(&rend_t, f); j < rend_t.len() && rend_t[j] <= tick }
    };
    // grados entre la mira de i (muestra t) y un punto
    let desvio = |t: usize, i: usize, d: [f64; 3]| {
        let (yw, pw) = view_to(s.eye(t, i), d);
        ang_diff(s.yaw[t * n_n + i], yw).hypot(s.pitch[t * n_n + i] - pw)
    };
    for i in 0..n_n {
        let ht: Vec<i32> = { let mut v: Vec<i32> = hurt_w.get(&players[i]).map(|h| h.iter().filter(|x| !NADE_DMG.contains(&x.1.as_str())).map(|x| x.0).collect()).unwrap_or_default(); v.sort(); v };
        let (mut aim_n, mut aim_hit, mut mal, mut mal_humo, mut fin, mut total) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut prev, mut tanda, mut avisada) = (i32::MIN / 2, 0, false);
        for (tick, _) in gun_fires.get(&players[i]).map(|v| v.as_slice()).unwrap_or(&[]) {
            let (tick, t) = (*tick, s.ns(*tick));
            total += 1.0;
            if acabada(tick) { fin += 1.0; continue; }
            if tick - prev > TICKRATE { tanda = 0; avisada = false; }
            prev = tick;
            let (lo, hi) = (ss(&ht, tick), ss(&ht, tick + 3));
            let hit = hi > lo;
            let rivales: Vec<usize> = (0..n_n).filter(|&q| q != i && s.alive(t, q) && ne(s.team(t, q), s.team(t, i))).collect();
            // margen: 6°, y más de cerca, donde un cuerpo ocupa mucho más ángulo
            let a_matar = rivales.iter().any(|&q| {
                let d = s.eye(t, q);
                visible(t, i, q) && desvio(t, i, d) < (80.0f64).atan2(dist(s.eye(t, i), d)).to_degrees().max(6.0)
            });
            if a_matar { aim_n += 1.0; if hit { aim_hit += 1.0; } }
            let desde = t.saturating_sub(3 * SPS);
            let motivo = hit || a_matar || (0..n_n).any(|q| {
                if q == i || !ne(s.team(t, q), s.team(t, i)) { return false; }
                // visto por ti o por un compañero hace poco, hacia donde disparas
                if (desde..=t).any(|u| s.alive(u, q) && desvio(t, i, s.eye(u, q)) < 15.0
                    && (visible(u, i, q) || s.spotted[u * n_n + q].iter().any(|p| idx.get(p).map_or(false, |&c| !ne(s.team(u, c), s.team(t, i)))))) { return true; }
                // oído: ha disparado (a menos de 2500 u) o corrido cerca, hacia donde disparas
                let oido = |v: &[(i32, u64)], vt: &[i32], lejos: f64| {
                    let (lo, hi) = (ss(vt, tick - 3 * TICKRATE), ss(vt, tick));
                    v[lo..hi].iter().any(|x| x.1 == players[q] && { let u = s.ns(x.0); let d = s.eye(u, q); dist(s.eye(t, i), d) < lejos && desvio(t, i, d) < 20.0 })
                };
                oido(&shots, &shot_t, 2500.0) || oido(&fs, &fs_t, HEAR_DIST)
            });
            if motivo { continue; }
            tanda += 1;
            if tanda <= 3 { continue; }
            mal += 1.0;
            // ¿a un humo? la línea de tiro pasa por uno activo
            let k = t * n_n + i;
            let (y, p) = (s.yaw[k].to_radians(), s.pitch[k].to_radians());
            let o = s.eye(t, i);
            let f = [o[0] + 3000.0 * p.cos() * y.cos(), o[1] + 3000.0 * p.cos() * y.sin(), o[2] - 3000.0 * p.sin()];
            let humo = smokes.iter().any(|(t0, t1, c)| *t0 <= tick && tick <= *t1 && seg_point_dist(o, f, *c) < 140.0);
            if humo { mal_humo += 1.0; }
            if Some(i) == im && !avisada && tanda >= 6 {
                avisada = true;
                exm("disparos_innecesarios_ronda", format!("{} · {}: {} sin ninguna pista de que haya un rival ahí", when(tick), pl(t, i), if humo { "disparas varias balas a un humo" } else { "disparas varias balas seguidas" }));
            }
        }
        set!(i, "aim_n", aim_n);
        set!(i, "aim_pct", if aim_n > 0.0 { aim_hit / aim_n * 100.0 } else { 0.0 });
        set!(i, "disparos_innecesarios", mal);
        set!(i, "disparos_innecesarios_humo", mal_humo);
        set!(i, "disparos_innecesarios_ronda", mal / n_rounds);
        set!(i, "disparos_fin_ronda", fin);
        set!(i, "balas", total);
    }

    // ---------- 4b'. Duelos cara a cara ----------
    // Un duelo es una muerte con arma en la que, en los 3 s anteriores, los dos se vieron y el que muere llegó a tener
    // al rival a menos de 45° de su mira: se encontraron de frente (no por la espalda ni sin verle). Gana el que mata.
    let mut duelo_rival: Vec<Vec<(usize, bool)>> = vec![vec![]; n_n];   // (rival, ganado)
    for r in &deaths {
        let w = r.s("weapon");
        if ["hegrenade", "inferno", "molotov", "incgrenade", "world", "planted_c4"].contains(&w.as_str()) { continue; }
        let (v, a) = (r.sid("user_steamid"), r.sid("attacker_steamid"));
        let (Some(&iv), Some(&ia)) = (idx.get(&v), idx.get(&a)) else { continue };
        let td = s.ns(r.tick);
        if v == a || s.team(td, iv) == s.team(td, ia) { continue; }
        let t0 = td.saturating_sub(win);
        if !(t0..=td).any(|u| visible(u, iv, ia) && s.yaw_off(u, iv, ia) < 45.0) { continue; }
        duelo_rival[ia].push((iv, true));
        duelo_rival[iv].push((ia, false));
    }
    for i in 0..n_n {
        let (n, g) = (duelo_rival[i].len() as f64, duelo_rival[i].iter().filter(|x| x.1).count() as f64);
        set!(i, "duelos_n", n);
        set!(i, "duelos_pct", if n > 0.0 { g / n * 100.0 } else { 0.0 });
    }

    // ---------- 4c. Utilidad ----------
    let ukeys = ["flash_tiradas", "humo_tiradas", "he_tiradas", "molotov_tiradas", "decoy_tiradas", "flash_enemigos_s", "flash_enemigos_n",
        "flash_equipo_s", "flash_equipo_n", "flash_utiles", "flash_asistencias", "he_dmg", "he_impactos", "molotov_dmg", "muertes_con_utilidad", "utilidad_perdida"];
    let kefecto = ["humo_utiles", "humo_tapado_s", "humo_frena", "humo_cruza", "molotov_utiles", "molotov_frena"]; // solo con la malla del mapa
    let mut u: Vec<AHashMap<&'static str, f64>> = (0..n_n).map(|_| ukeys.iter().map(|k| (*k, 0.0)).collect()).collect();
    for r in e("weapon_fire").iter().filter(|r| r.tick >= start_tick) {
        let k = match r.s("weapon").as_str() {
            "weapon_flashbang" => "flash_tiradas", "weapon_smokegrenade" => "humo_tiradas", "weapon_hegrenade" => "he_tiradas",
            "weapon_molotov" | "weapon_incgrenade" => "molotov_tiradas", "weapon_decoy" => "decoy_tiradas", _ => continue,
        };
        if let Some(&i) = idx.get(&r.sid("user_steamid")) { *u[i].get_mut(k).unwrap() += 1.0; }
    }
    let mut eff: AHashSet<(usize, i64)> = AHashSet::default();
    let blinds: Vec<&Ev> = e("player_blind").iter().filter(|r| r.tick >= start_tick).collect();
    for r in &blinds {
        let (a, v) = (r.sid("attacker_steamid"), r.sid("user_steamid"));
        let (Some(&ia), Some(&iv)) = (idx.get(&a), idx.get(&v)) else { continue };
        if a == v { continue; }
        let t = s.ns(r.tick);
        if !s.alive(t, iv) { continue; }
        let dur = r.n("blind_duration");
        if s.team(t, ia) == s.team(t, iv) {
            *u[ia].get_mut("flash_equipo_s").unwrap() += dur;
            if dur > 1.0 { *u[ia].get_mut("flash_equipo_n").unwrap() += 1.0; }
        } else {
            *u[ia].get_mut("flash_enemigos_s").unwrap() += dur;
            if dur > 1.0 { *u[ia].get_mut("flash_enemigos_n").unwrap() += 1.0; eff.insert((ia, r.n("entityid") as i64)); }
        }
    }
    for (ia, _) in &eff { *u[*ia].get_mut("flash_utiles").unwrap() += 1.0; }
    for r in &deaths {
        if r.b("assistedflash") { if let Some(&i) = idx.get(&r.sid("assister_steamid")) { *u[i].get_mut("flash_asistencias").unwrap() += 1.0; } }
    }
    for r in &hurt {
        let (a, v) = (r.sid("attacker_steamid"), r.sid("user_steamid"));
        let (Some(&ia), Some(&iv)) = (idx.get(&a), idx.get(&v)) else { continue };
        if a == v { continue; }
        let t = s.ns(r.tick);
        if s.team(t, ia) == s.team(t, iv) { continue; }
        let dmg = r.n("dmg_health").min(100.0);
        match r.s("weapon").as_str() {
            "hegrenade" => { *u[ia].get_mut("he_dmg").unwrap() += dmg; *u[ia].get_mut("he_impactos").unwrap() += 1.0; }
            "inferno" | "molotov" | "incgrenade" => { *u[ia].get_mut("molotov_dmg").unwrap() += dmg; }
            _ => {}
        }
    }
    // efecto de humos y fuegos: por evento, en el mismo orden que `e(...)`
    let dmg_by = |i: usize, t0: i32, t1: i32, ws: &[&str]| -> i64 {
        hurt.iter().filter(|h| h.tick >= t0 && h.tick <= t1 && ws.contains(&h.s("weapon").as_str()) && h.sid("attacker_steamid") == players[i])
            .filter(|h| idx.get(&h.sid("user_steamid")).map_or(false, |&iv| ne(s.team(s.ns(h.tick), iv), s.team(s.ns(h.tick), i))))
            .map(|h| h.n("dmg_health").min(100.0) as i64).sum()
    };
    let fin_fuego: AHashMap<(i64, i32), i32> = { // el mismo entityid se reutiliza: vale el primer final posterior
        let ex = e("inferno_expire");
        e("inferno_startburn").iter().filter_map(|r| ex.iter().find(|x| x.tick > r.tick && x.n("entityid") == r.n("entityid"))
            .map(|x| ((r.n("entityid") as i64, r.tick), x.tick.min(r.tick + 8 * TICKRATE)))).collect()
    };
    let (mut ef_humo, mut ef_fuego): (Vec<Option<EfectoHumo>>, Vec<Option<u32>>) = (vec![], vec![]);
    {
        let en_duelo = |t: usize, p: usize| vis[t].iter().any(|&(a, _, o)| a as usize == p && o);
        let golpes = |a: usize, v: usize| hurt_by.get(&(players[a], players[v])).cloned().unwrap_or_default();
        let zona = |r: &Ev, fin: i32, radio: f64| -> Option<Zona> {
            if r.tick < start_tick { return None; }
            let (t0, quien) = (s.ns(r.tick), *idx.get(&r.sid("user_steamid"))?);
            let t1 = (t0..=s.ns(fin)).take_while(|&t| s.rnd[t] == s.rnd[t0] && live_any[t]).last()?;
            Some(Zona { quien, t0, t1, c: [r.n("x"), r.n("y"), r.n("z")], r: radio })
        };
        for (r, sm) in e("smokegrenade_detonate").iter().zip(&smokes) {
            let z = mesh.as_ref().and_then(|mm| Some((mm, zona(r, sm.1, R_HUMO)?)));
            ef_humo.push(z.map(|(mm, z)| {
                let o = efecto_humo(&s, mm, &en_duelo, &golpes, &z);
                let q = &mut u[z.quien];
                for (k, v) in [("humo_utiles", o.util() as i32 as f64), ("humo_tapado_s", (o.tapa + o.puerta) as f64 / SPS as f64), ("humo_frena", o.frena as f64), ("humo_cruza", o.cruza as f64)] {
                    *q.entry(k).or_insert(0.0) += v;
                }
                o
            }));
        }
        for r in e("inferno_startburn") {
            let fin = *fin_fuego.get(&(r.n("entityid") as i64, r.tick)).unwrap_or(&(r.tick + 7 * TICKRATE));
            let z = mesh.as_ref().and_then(|mm| Some((mm, zona(r, fin, R_FUEGO)?)));
            ef_fuego.push(z.map(|(mm, z)| {
                let n = frenados(&s, mm, &en_duelo, &z, z.t1);
                let util = n > 0 || dmg_by(z.quien, r.tick, r.tick + 7 * TICKRATE, &["inferno", "molotov", "incgrenade"]) > 0;
                *u[z.quien].entry("molotov_utiles").or_insert(0.0) += util as i32 as f64;
                *u[z.quien].entry("molotov_frena").or_insert(0.0) += n as f64;
                n
            }));
        }
        // sin malla no se sabe: no se guardan, para no enseñar un 0 que no es
        if !sin_malla { for q in u.iter_mut() { for k in kefecto { q.entry(k).or_insert(0.0); } } }
    }
    for r in &deaths {
        let v = r.sid("user_steamid");
        let Some(&iv) = idx.get(&v) else { continue };
        if Some(iv) == im {
            if let Some(items) = inv.get(&(v, r.tick - 2)) {
                let g: Vec<&str> = items.iter().map(|x| x.as_str()).filter(|x| ["Flashbang", "Smoke Grenade", "High Explosive Grenade", "Molotov", "Incendiary Grenade"].contains(x)).collect();
                if !g.is_empty() {
                    let t = s.ns(r.tick);
                    exm("utilidad_valor_ronda", format!("{} · {}: mueres con {} sin usar", when(r.tick), pl(t, iv), g.join(", ")));
                }
            }
        }
        let val: f64 = inv.get(&(v, r.tick - 2)).map(|items| items.iter().map(|x| match x.as_str() {
            "Flashbang" => 200.0, "Smoke Grenade" => 300.0, "High Explosive Grenade" => 300.0, "Molotov" => 400.0,
            "Incendiary Grenade" => 500.0, "Decoy Grenade" => 50.0, _ => 0.0 }).sum()).unwrap_or(0.0);
        if val > 0.0 {
            *u[iv].get_mut("muertes_con_utilidad").unwrap() += 1.0;
            *u[iv].get_mut("utilidad_perdida").unwrap() += val;
        }
    }
    for i in 0..n_n {
        let g = |k: &str| u[i][k];
        let tir = g("flash_tiradas") + g("humo_tiradas") + g("he_tiradas") + g("molotov_tiradas");
        let val = (g("flash_enemigos_s") + 4.0 * g("flash_asistencias") + g("he_dmg") / 10.0 + g("molotov_dmg") / 10.0
            + 0.8 * g("humo_tiradas") - 0.7 * g("flash_equipo_s")) / n_rounds;
        let lost = g("utilidad_perdida");
        u[i].insert("tiradas", tir);
        u[i].insert("valor_ronda", val);
        set!(i, "utilidad_valor_ronda", val);
        set!(i, "utilidad_tiradas_ronda", tir / n_rounds);
        set!(i, "utilidad_perdida_ronda", lost / n_rounds);
    }

    // ---------- 5. Muertes, trades, minimapa ----------
    for i in 0..n_n {
        for k in ["kills", "deaths", "assists", "hs", "muertes_tradeadas", "muertes_espalda", "muertes_corriendo", "primera_muerte",
            "primera_kill", "info_ignorada", "info_ocasiones", "trades_hechos"] { set!(i, k, 0.0); }
    }
    let mut first_death: AHashSet<i32> = AHashSet::default();
    for (j, r) in deaths.iter().enumerate() {
        let (v, a, asi) = (r.sid("user_steamid"), r.sid("attacker_steamid"), r.sid("assister_steamid"));
        let t = s.ns(r.tick);
        let rd = s.rnd[t];
        if let Some(&ia) = idx.get(&a) {
            if a != v && idx.get(&v).map_or(true, |&iv| ne(s.team(t, ia), s.team(t, iv))) {
                add!(ia, "kills", 1.0);
                if r.b("headshot") { add!(ia, "hs", 1.0); }
            }
        }
        if let Some(&k) = idx.get(&asi) { add!(k, "assists", 1.0); }
        let Some(&iv) = idx.get(&v) else { continue };
        add!(iv, "deaths", 1.0);
        if first_death.insert(rd) {
            add!(iv, "primera_muerte", 1.0);
            if let Some(&ia) = idx.get(&a) { add!(ia, "primera_kill", 1.0); }
        }
        let mut traded = false;
        for r2 in &deaths[j + 1..] {
            if r2.tick - r.tick > 5 * TICKRATE { break; }
            if r2.sid("user_steamid") == a {
                if let Some(&k) = idx.get(&r2.sid("attacker_steamid")) {
                    if s.team(t, k) == s.team(t, iv) { traded = true; add!(k, "trades_hechos", 1.0); break; }
                }
            }
        }
        if traded { add!(iv, "muertes_tradeadas", 1.0); }
        let tp = t.saturating_sub(1);
        if !traded && Some(iv) == im {
            exm("trade_pct", format!("{} · {}: mueres y nadie de tu equipo devuelve la kill", when(r.tick), pl(tp, iv)));
        }
        if let Some(&ia) = idx.get(&a) {
            if s.yaw_off(tp, iv, ia) > 90.0 {
                add!(iv, "muertes_espalda", 1.0);
                if Some(iv) == im {
                    exm("espalda_pct", format!("{} · {}: te mata {} desde atrás o un lado ({:.0}° fuera de tu mira)", when(r.tick), pl(tp, iv), nm(ia), s.yaw_off(tp, iv, ia)));
                }
            }
        }
        if s.speed[tp * n_n + iv] > 150.0 { add!(iv, "muertes_corriendo", 1.0); }
        if let Some(&ia) = idx.get(&a) {
            let t3 = (t + 3 * SPS).min(t_n - 1);
            for k in 0..n_n {
                if k == iv || ne(s.team(t, k), s.team(t, iv)) || !s.alive(t, k) || !s.alive(t3, k) || !s.alive(t3, ia) { continue; }
                if dist(s.eye(t, k), s.eye(t, ia)) > 1600.0 { continue; }
                let busy = (0..n_n).any(|q| q != ia && ne(s.team(t3, q), s.team(t3, k)) && s.alive(t3, q) && s.spotted[t3 * n_n + q].contains(&players[k]));
                if busy { continue; }
                add!(k, "info_ocasiones", 1.0);
                if s.yaw_off(t3, k, ia) > 100.0 {
                    add!(k, "info_ignorada", 1.0);
                    if Some(k) == im {
                        exm("info_ignorada_pct", format!("{}: matan a {} en {}, a {:.0} u de ti, y 3 s después sigues mirando a {:.0}° de donde está el asesino (tú en {})",
                            when(r.tick), nm(iv), pl(t, ia), dist(s.eye(t, k), s.eye(t, ia)), s.yaw_off(t3, k, ia), pl(t, k)));
                    }
                }
            }
        }
    }

    // ---------- 6. Daño ----------
    for i in 0..n_n { for k in ["dmg", "dmg_he", "dmg_molotov", "flash_enemigos_s", "flash_equipo_s", "humos"] { set!(i, k, 0.0); } }
    for r in &hurt {
        let (a, v) = (r.sid("attacker_steamid"), r.sid("user_steamid"));
        let (Some(&ia), Some(&iv)) = (idx.get(&a), idx.get(&v)) else { continue };
        if a == v { continue; }
        let t = s.ns(r.tick);
        if s.team(t, ia) == s.team(t, iv) { continue; }
        let dmg = r.n("dmg_health").min(100.0);
        add!(ia, "dmg", dmg);
        match r.s("weapon").as_str() {
            "hegrenade" => add!(ia, "dmg_he", dmg),
            "inferno" | "molotov" | "incgrenade" => add!(ia, "dmg_molotov", dmg),
            _ => {}
        }
    }
    for r in &blinds {
        let (a, v) = (r.sid("attacker_steamid"), r.sid("user_steamid"));
        let (Some(&ia), Some(&iv)) = (idx.get(&a), idx.get(&v)) else { continue };
        if a == v { continue; }
        let t = s.ns(r.tick);
        if !s.alive(t, iv) { continue; }   // los muertos que miran la partida también "se ciegan"
        let k = if s.team(t, ia) == s.team(t, iv) { "flash_equipo_s" } else { "flash_enemigos_s" };
        add!(ia, k, r.n("blind_duration"));
    }
    for r in e("smokegrenade_detonate").iter().filter(|r| r.tick >= start_tick) {
        if let Some(&i) = idx.get(&r.sid("user_steamid")) { add!(i, "humos", 1.0); }
    }
    for i in 0..n_n {
        let (k, d_, dm) = (get!(i, "kills"), get!(i, "deaths"), get!(i, "dmg"));
        set!(i, "adr", dm / n_rounds);
        set!(i, "kpr", k / n_rounds);
        set!(i, "dpr", d_ / n_rounds);
        set!(i, "hs_pct", if k > 0.0 { get!(i, "hs") / k * 100.0 } else { 0.0 });
        set!(i, "trade_pct", if d_ > 0.0 { get!(i, "muertes_tradeadas") / d_ * 100.0 } else { 0.0 });
        set!(i, "espalda_pct", if d_ > 0.0 { get!(i, "muertes_espalda") / d_ * 100.0 } else { 0.0 });
        let oc = get!(i, "info_ocasiones");
        set!(i, "info_ignorada_pct", if oc > 0.0 { get!(i, "info_ignorada") / oc * 100.0 } else { 0.0 });
    }

    // ---------- 7. Premier, equipos, marcador ----------
    // rank_type_id: 11 Premier, 12 Competitivo (rango por mapa), 7 Compañeros (Wingman). Solo el de Premier es un "premier".
    let mut rank: AHashMap<u64, i64> = AHashMap::default();
    let mut rchange: AHashMap<u64, f64> = AHashMap::default();
    let mut tipo_rango: Option<i64> = None;
    for r in e("rank_update") {
        let tipo = r.n("rank_type_id") as i64;
        tipo_rango = Some(tipo);
        if tipo != 11 { continue; }
        let w = r.sid("user_steamid");
        rank.insert(w, r.n("rank_old") as i64);
        rchange.insert(w, r.n("rank_change"));
    }
    let modo = match tipo_rango {
        Some(11) => "premier",
        Some(7) => "companeros",
        Some(_) => "competitivo",
        None => if players.iter().filter(|&&p| p != 0).count() <= 4 { "companeros" } else { "premier" },
    };
    let ts = s.ns(start_tick + 5 * TICKRATE);
    let team_of: Vec<i64> = (0..n_n).map(|p| { let x = s.team(ts, p); if x.is_nan() { 0 } else { x as i64 } }).collect();
    let score = (|| {
        let tl_ = t_n - 1;
        let im = *idx.get(&ex.me)?;
        let my = s.team(tl_, im);
        let mut tr: AHashMap<i64, f64> = AHashMap::default();
        for p in 0..n_n {
            let (tm, v) = (s.team(tl_, p), trt[tl_ * n_n + p]);
            if tm.is_nan() || v.is_nan() { continue; }
            let e_ = tr.entry(tm as i64).or_insert(0.0);
            if v > *e_ { *e_ = v; }
        }
        let mine = *tr.get(&(my as i64)).unwrap_or(&0.0);
        let other = tr.iter().filter(|(k, _)| **k != my as i64).map(|(_, v)| *v).fold(f64::NAN, f64::max);
        if other.is_nan() { return None; }
        Some(json!([mine as i64, other as i64]))
    })();

    // ---------- mapa 2D por rondas (recorridos simplificados, muertes, granadas con su efecto) ----------
    let mut rondas = vec![];
    let fin_oficial: Vec<i32> = { let mut v: Vec<i32> = e("round_officially_ended").iter().map(|x| x.tick).collect(); v.sort(); v };
    for (ri, &f) in freeze.iter().enumerate() {
        let siguiente = freeze.get(ri + 1).copied().unwrap_or(s.ticks[t_n - 1]);
        // la ronda acaba al terminar oficialmente (antes del teletransporte al spawn de la siguiente)
        let end = fin_oficial.iter().copied().find(|&x| x > f && x <= siguiente).unwrap_or(siguiente);
        let (a, b) = (s.ns(f), s.ns(end));
        let mut caminos = vec![];
        for p in 0..n_n {
            if players[p] == 0 { continue; }
            let mut pts: Vec<[f64; 3]> = vec![];
            let mut t = a;
            while t < b {
                if s.alive(t, p) && !s.x[t * n_n + p].is_nan() {
                    let k = t * n_n + p;
                    // salto imposible (posición vieja antes de reaparecer): se empieza de nuevo
                    // un salto imposible solo puede ser un teletransporte: se corta ahí sin perder lo anterior
                    if pts.last().is_some_and(|q| (q[0] - s.x[k]).hypot(q[1] - s.y[k]) > 400.0) {
                        if pts.len() > 3 { break; }
                        pts.clear();
                    }
                    pts.push([s.x[k], s.y[k], s.z[k]]);
                }
                else if !pts.is_empty() { break; }
                t += 1;
            }
            if pts.len() < 2 { continue; }
            let simp = simplify(&pts, 1.0); // ~2 cm: no sale del PC, así que va con todo el detalle
            let flat: Vec<i32> = simp.iter().flat_map(|q| [q[0].round() as i32, q[1].round() as i32, (q[2] / 10.0) as i32]).collect();
            caminos.push(json!([p, flat]));
        }
        let equipos: Vec<i64> = (0..n_n).map(|p| { let x = s.team(a, p); if x.is_nan() { 0 } else { x as i64 } }).collect();
        rondas.push(json!({"n": ri + 1, "caminos": caminos, "equipos": equipos}));
    }
    let mut muertes = vec![];
    for r in &deaths {
        let (v, a) = (r.sid("user_steamid"), r.sid("attacker_steamid"));
        let Some(&iv) = idx.get(&v) else { continue };
        let tp = s.ns(r.tick).saturating_sub(1);
        let vp = pt(tp, iv);
        let (ia, ap) = match idx.get(&a) { Some(&ia) if ia != iv => (ia as i64, pt(tp, ia)), _ => (-1, [0, 0, 0]) };
        muertes.push(json!([round_of(r.tick), iv, vp[0], vp[1], vp[2] / 10, ia, ap[0], ap[1], ap[2] / 10, pretty_weapon(&r.s("weapon")), r.b("headshot")]));
    }
    // granadas: [tipo, ronda, lanzador, x, y, z/10, efecto_a, efecto_b]
    //   humo: muestras de visión cortadas · flash: rivales cegados >1 s, compañeros cegados >1 s
    //   HE: daño a rivales · fuego: daño a rivales
    //   humo y fuego, si hay malla del mapa, llevan detrás su efecto medido:
    //   humo: + [útil, muestras tapando a un rival, muestras cerrando un paso, rivales frenados, rivales que lo cruzan y reciben] · fuego: + [útil, rivales frenados]
    let mut granadas = vec![];
    let team_at = |tick: i32, p: usize| s.team(s.ns(tick), p);
    for (si, r) in e("smokegrenade_detonate").iter().enumerate() {
        if r.tick < start_tick { continue; }
        let Some(&i) = idx.get(&r.sid("user_steamid")) else { continue };
        let mut g = vec![0, round_of(r.tick) as i64, i as i64, r.n("x") as i64, r.n("y") as i64, (r.n("z") / 10.0) as i64, smoke_block.get(si).copied().unwrap_or(0) as i64, 0];
        if let Some(Some(o)) = ef_humo.get(si) { g.extend([o.util() as i64, o.tapa as i64, o.puerta as i64, o.frena as i64, o.cruza as i64]); }
        granadas.push(json!(g));
    }
    for r in e("flashbang_detonate").iter().filter(|r| r.tick >= start_tick) {
        let Some(&i) = idx.get(&r.sid("user_steamid")) else { continue };
        let ent = r.n("entityid") as i64;
        let (mut en, mut te) = (0, 0);
        for b in &blinds {
            if b.n("entityid") as i64 != ent || b.n("blind_duration") <= 1.0 || (b.tick - r.tick).abs() > 8 { continue; }
            let Some(&iv) = idx.get(&b.sid("user_steamid")) else { continue };
            if iv == i || !s.alive(s.ns(b.tick), iv) { continue; }
            if team_at(b.tick, iv) == team_at(b.tick, i) { te += 1 } else { en += 1 }
        }
        granadas.push(json!([1, round_of(r.tick), i, r.n("x") as i32, r.n("y") as i32, (r.n("z") / 10.0) as i32, en, te]));
    }
    for r in e("hegrenade_detonate").iter().filter(|r| r.tick >= start_tick) {
        let Some(&i) = idx.get(&r.sid("user_steamid")) else { continue };
        granadas.push(json!([2, round_of(r.tick), i, r.n("x") as i32, r.n("y") as i32, (r.n("z") / 10.0) as i32, dmg_by(i, r.tick, r.tick + 8, &["hegrenade"]), 0]));
    }
    for (fi, r) in e("inferno_startburn").iter().enumerate().filter(|(_, r)| r.tick >= start_tick) {
        let Some(&i) = idx.get(&r.sid("user_steamid")) else { continue };
        let dmg = dmg_by(i, r.tick, r.tick + 7 * TICKRATE, &["inferno", "molotov", "incgrenade"]);
        let mut g = vec![3, round_of(r.tick) as i64, i as i64, r.n("x") as i64, r.n("y") as i64, (r.n("z") / 10.0) as i64, dmg, 0];
        if let Some(Some(n)) = ef_fuego.get(fi) { g.extend([(dmg > 0 || *n > 0) as i64, *n as i64]); }
        granadas.push(json!(g));
    }
    let jugadores: Vec<Value> = players.iter().enumerate().map(|(i, sid)| json!([sid.to_string(), names.get(sid).cloned().unwrap_or_default(), team_of[i]])).collect();
    let mapa2d = json!({"jugadores": jugadores, "rondas": rondas, "muertes": muertes, "granadas": granadas, "yo": im});
    let tacticas = match im { Some(yo) => tactics(&s, yo, &freeze, &deaths, e("round_end"), e("bomb_planted"), &equip, &place, &idx, &players, &granadas, &names), None => Value::Null };

    let (mut rc, duelos) = rondas_comunidad(&s, &freeze, e("round_end"), &deaths, &equip, &place, &players, &idx, &rank);
    rc["mv"] = resumen_mov(&s, &freeze, &fin_oficial, e("bomb_planted"), &place, &players, &idx);

    // ---------- resumen (mismo formato que analyze.py) ----------
    const KEEP: &[&str] = &["kills", "deaths", "assists", "adr", "hs_pct", "trade_pct", "suelo_pct", "suelo_contacto_pct",
        "cp_mediana", "cp_buena_pct", "aparece_fuera_pct", "pitch_mov_mediana", "cp_vertical_mediana", "strafe_mal_pct", "pasos_cerca_por_ronda",
        "shift_innecesario_s", "espalda_pct", "info_ignorada_pct", "flash_enemigos_s", "flash_equipo_s",
        "dmg_he", "dmg_molotov", "primera_kill", "primera_muerte", "muertes_corriendo",
        "ttd_ms", "ttd_n", "giro_tarde", "giro_ok", "pasos_malos", "pasos_cerca_enemigo", "shift_innecesario_ronda",
        "utilidad_valor_ronda", "utilidad_tiradas_ronda", "utilidad_perdida_ronda", "kpr", "dpr", "info_ocasiones", "info_ignorada",
        "disparos", "muertes_tradeadas", "trades_hechos", "cp_n", "reaccion_ms", "reaccion_n", "precision_pct", "precision_n",
        "primer_disparo_pct", "primer_disparo_n", "recoil_pct", "recoil_n", "angulos_pct", "angulos_n", "duelos_n", "duelos_pct",
        "aim_pct", "aim_n", "disparos_innecesarios", "disparos_innecesarios_humo", "disparos_innecesarios_ronda", "disparos_fin_ronda", "balas", "angulos_companero", "angulos_recien_llegado"];
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    let mut plo = Map::new();
    for (i, sid) in players.iter().enumerate() {
        if *sid == 0 { continue; }
        let mut o = Map::new();
        let ut: Map<String, Value> = u[i].iter().map(|(k, v)| (k.to_string(), json!(r2(*v)))).collect();
        o.insert("utilidad".into(), Value::Object(ut));
        o.insert("name".into(), json!(names.get(sid).cloned().unwrap_or_default()));
        o.insert("team".into(), json!(team_of[i]));
        o.insert("premier".into(), rank.get(sid).map_or(Value::Null, |x| json!(x)));
        o.insert("premier_delta".into(), rchange.get(sid).map_or(Value::Null, |x| json!(x)));
        let rp: Vec<f64> = duelo_rival[i].iter().filter_map(|(q, _)| rank.get(&players[*q])).filter(|&&x| x >= 500).map(|&x| (x as f64).ln()).collect();
        o.insert("duelos_rival_premier".into(), if rp.is_empty() || sin_malla { Value::Null } else { json!((rp.iter().sum::<f64>() / rp.len() as f64).exp().round()) });
        for k in KEEP { o.insert(k.to_string(), json!(r2(get!(i, *k)))); }
        if sin_malla {
            // métricas que dependen de saber quién ve a quién: fuera (ni medias ni base común)
            for k in ["cp_mediana", "cp_buena_pct", "aparece_fuera_pct", "cp_vertical_mediana", "reaccion_ms", "ttd_ms", "angulos_pct", "duelos_pct", "aim_pct", "disparos_innecesarios_ronda"] { o.insert(k.into(), Value::Null); }
            for k in ["cp_n", "reaccion_n", "ttd_n", "angulos_n", "giro_tarde", "giro_ok", "duelos_n", "aim_n"] { o.insert(k.into(), json!(0.0)); }
        }
        // distancia mediana de tus duelos (kills y muertes) por lado, en unidades: para elegir arma
        for (side, key) in [(2usize, "duelo_t"), (3usize, "duelo_ct")] {
            o.insert(key.into(), duelos[i][side - 2].map_or(Value::Null, |x| json!(x.round())));
        }
        plo.insert(sid.to_string(), Value::Object(o));
    }
    Ok(json!({
        "calls": {}, "score": score, "tips": [], "lobby": {}, "fecha": ex.fecha,
        "demo": ex.demo_name, "map": map_name, "rounds": n_rounds as i64, "me": ex.me.to_string(),
        "players": plo, "version": env!("CARGO_PKG_VERSION"), "sin_malla": sin_malla, "modo": modo,
        "mapa2d": mapa2d, "tacticas": tacticas, "rc": rc,
        "detalle": if im.is_some() { json!({"ruido": ruido, "shift": shiftp, "ejemplos": ejemplos.into_iter().collect::<std::collections::BTreeMap<_, _>>()}) } else { Value::Null },
    }))
}


// ---------- datos por ronda para la base común (economía y defensa por spawn) ----------
/// rc = {"r": [[ganador(2=T,3=CT), compra media T, compra media CT, Premier medio T, Premier medio CT], …],
///       "d": [[ronda, spawn x/8, spawn y/8, zona a los 20 s, vivo al acabar, ganan los CT, kills], …] (un elemento por CT y ronda)}
/// duelos[p] = [mediana de distancia de sus duelos como T, como CT]
#[allow(clippy::too_many_arguments)]
fn rondas_comunidad(s: &S, freeze: &[i32], rend: &[Ev], deaths: &[&Ev], equip: &AHashMap<(u64, i32), f64>, place: &[String],
                    players: &[u64], idx: &AHashMap<u64, usize>, rank: &AHashMap<u64, i64>) -> (Value, Vec<[Option<f64>; 2]>) {
    let n_n = s.n;
    let t_last = *s.ticks.last().unwrap_or(&0);
    let mut r_out = vec![];
    let mut d_out = vec![];
    let mut dd: Vec<[Vec<f64>; 2]> = vec![[vec![], vec![]]; n_n];
    for (ri, &f) in freeze.iter().enumerate() {
        let end = freeze.get(ri + 1).copied().unwrap_or(t_last);
        let t0 = s.ns(f + TICKRATE);
        let winner = rend.iter().filter(|r| r.tick > f && r.tick <= end + TICKRATE).map(|r| match r.s("winner").as_str() { "3" | "CT" => 3, "2" | "T" | "TERRORIST" => 2, _ => 0 }).next().unwrap_or(0);
        if winner == 0 { continue; }
        let lado = |side: f64| -> Vec<usize> { (0..n_n).filter(|&p| players[p] != 0 && s.team(t0, p) == side).collect() };
        let media = |v: Vec<f64>| if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 };
        let eq = |side: f64| media(lado(side).iter().filter_map(|&p| equip.get(&(players[p], f + 3 * TICKRATE)).copied()).collect());
        let pr = |side: f64| media(lado(side).iter().filter_map(|&p| rank.get(&players[p]).copied()).filter(|&x| x > 0).map(|x| x as f64).collect());
        r_out.push(json!([winner, eq(2.0).round(), eq(3.0).round(), pr(2.0).round(), pr(3.0).round()]));
        let rd: Vec<&&Ev> = deaths.iter().filter(|r| r.tick > f && r.tick <= end).collect();
        // duelos: distancia entre los dos en el momento de la muerte
        for r in &rd {
            let (Some(&v), Some(&a)) = (idx.get(&r.sid("user_steamid")), idx.get(&r.sid("attacker_steamid"))) else { continue };
            if v == a { continue; }
            let tp = s.ns(r.tick).saturating_sub(1);
            let d = dist(s.eye(tp, v), s.eye(tp, a));
            if !d.is_finite() { continue; }
            for p in [v, a] {
                let tm = s.team(tp, p);
                if tm == 2.0 || tm == 3.0 { dd[p][tm as usize - 2].push(d); }
            }
        }
        // defensa: de qué spawn sale cada CT y dónde está a los 20 s
        let (ts, te) = (s.ns(f), s.ns(f + 20 * TICKRATE));
        let fin = s.ns(end).saturating_sub(1);
        for p in lado(3.0) {
            let k = s.i(ts, p);
            if s.x[k].is_nan() || !s.alive(ts, p) { continue; }
            let zona = if s.alive(te, p) { place[te * n_n + p].clone() } else { "muerto".into() };
            let kills = rd.iter().filter(|r| r.sid("attacker_steamid") == players[p] && idx.get(&r.sid("user_steamid")).is_some_and(|&v| s.team(t0, v) == 2.0)).count();
            d_out.push(json!([ri + 1, (s.x[k] / 8.0).round() as i32, (s.y[k] / 8.0).round() as i32, pretty_place(&zona), s.alive(fin, p) as u8, (winner == 3) as u8, kills]));
        }
    }
    let med = |v: &mut Vec<f64>| -> Option<f64> { if v.len() < 5 { return None; } v.sort_by(|a, b| a.total_cmp(b)); Some(v[v.len() / 2]) };
    let duelos = dd.iter_mut().map(|[t, c]| [med(t), med(c)]).collect();
    // los recorridos van en hexadecimal solo de paso: save_match los guarda aparte en binario (.tray); no se suben
    let tr: String = trayectorias(s, freeze, players, t_last).iter().map(|b| format!("{b:02x}")).collect();
    (json!({"r": r_out, "d": d_out, "tr": tr}), duelos)
}

// ---------- resumen de movimiento para la base común ----------
/// 89 caracteres que van tal cual en un JSON (sin comillas, barra invertida ni el separador |)
fn letra(i: usize) -> char { (35u8..=126).filter(|c| !matches!(c, b'\\' | b'|' | b'~')).nth(i).unwrap_or('!' as u8) as char }

/// Lo importante de los recorridos en ~2 KB, para estudiar rotaciones, tiempos, zonas y forma de moverse sumando muchas partidas.
/// Lo lee `resumen` en admin/recorridos.py. Jugadores en el orden de la fila de la partida (como `pack`).
///   z: nombres de zona · t: por ronda, un texto por jugador separado por |: su lado (2/3) y su zona cada 2 s mientras vive
///   c: igual, con su casilla de 256 unidades (~5 m) cada 4 s: x, y iniciales y luego un carácter por cada desplazamiento
///   b: por ronda [segundo en que se planta o -1, jugador que planta o -1, segundo en que acaba]
///   e: por jugador y lado (T, CT), en muestras de 1/16 s: quieto, andando, agachado, corriendo · compañero más cercano a <200, <500,
///      <1000, <2000, más, ninguno vivo · giro de la mira por muestra <0,5°, <2, <5, <10, <20, <45, más · mira a <-10°, <-3, <3, <10, más ·
///      y distancia recorrida en cientos de unidades
fn resumen_mov(s: &S, freeze: &[i32], fin_oficial: &[i32], plants: &[Ev], place: &[String], players: &[u64], idx: &AHashMap<u64, usize>) -> Value {
    let mut orden: Vec<(String, usize)> = players.iter().enumerate().filter(|(_, x)| **x != 0).map(|(i, x)| (x.to_string(), i)).collect();
    orden.sort();
    let t_last = *s.ticks.last().unwrap_or(&0);
    let bin = |x: f64, l: &[f64]| l.iter().position(|m| x < *m).unwrap_or(l.len());
    let mut zonas: Vec<&str> = vec![];
    let (mut zt, mut ct, mut bt) = (vec![], vec![], vec![]);
    let mut e = vec![[[0u32; 23]; 2]; orden.len()];
    let mut dist_t = vec![[0f64; 2]; orden.len()];
    for (ri, &f) in freeze.iter().enumerate() {
        let sig = freeze.get(ri + 1).copied().unwrap_or(t_last);
        let end = fin_oficial.iter().copied().find(|&x| x > f && x <= sig).unwrap_or(sig);
        let (a, b) = (s.ns(f), s.ns(end));
        let seg = |tick: i32| ((tick - f) as f64 / TICKRATE as f64).round() as i64;
        let pl = plants.iter().find(|r| r.tick > f && r.tick <= end);
        let quien = pl.and_then(|r| idx.get(&r.sid("user_steamid"))).and_then(|i| orden.iter().position(|o| o.1 == *i)).map_or(-1, |x| x as i64);
        bt.push(json!([pl.map_or(-1, |r| seg(r.tick)), quien, seg(end)]));
        let (mut zr, mut cr) = (vec![], vec![]);
        for (o, &(_, p)) in orden.iter().enumerate() {
            let vivo = |t: usize| s.alive(t, p) && !s.x[s.i(t, p)].is_nan();
            // hasta que muere (o acaba la ronda)
            let fin = (a..b).find(|&t| !vivo(t)).unwrap_or(b);
            let tm = s.team(a, p);
            if fin <= a || (tm != 2.0 && tm != 3.0) { zr.push(String::new()); cr.push(String::new()); continue; }
            let lado = if tm == 2.0 { 0 } else { 1 };
            let mut z = String::from(if lado == 0 { "2" } else { "3" });
            for t in (a..fin).step_by(2 * SPS) {
                let n = place[s.i(t, p)].as_str();
                z.push(if n.is_empty() { '!' } else { letra(zonas.iter().position(|x| *x == n).unwrap_or_else(|| { zonas.push(n); zonas.len() - 1 })) });
            }
            let casilla = |t: usize| { let k = s.i(t, p); [(s.x[k] / 256.0).floor() as i32, (s.y[k] / 256.0).floor() as i32] };
            let mut q = casilla(a).map(|x| x.clamp(-44, 44));
            let mut c: String = q.iter().map(|x| letra((x + 44) as usize)).collect();
            for t in (a..fin).step_by(4 * SPS).skip(1) {
                let n = casilla(t);
                let d = [0, 1].map(|j| (n[j] - q[j]).clamp(-4, 4));
                for j in 0..2 { q[j] += d[j]; }
                c.push(letra(((d[0] + 4) * 9 + d[1] + 4) as usize));
            }
            zr.push(z); cr.push(c);
            let h = &mut e[o][lado];
            for t in a + 1..fin {
                let (k, k0) = (s.i(t, p), s.i(t - 1, p));
                let paso = (s.x[k] - s.x[k0]).hypot(s.y[k] - s.y[k0]);
                if paso > 100.0 { continue; } // teletransporte
                dist_t[o][lado] += paso;
                let v = paso * SPS as f64;
                h[if s.duck[k] { 2 } else if v < 15.0 { 0 } else if s.walk[k] || v < 140.0 { 1 } else { 3 }] += 1;
                let cerca = orden.iter().filter(|x| x.1 != p && s.team(t, x.1) == tm && s.alive(t, x.1)).map(|x| dist(s.eye(t, p), s.eye(t, x.1)))
                    .filter(|d| d.is_finite()).fold(f64::INFINITY, f64::min);
                h[4 + if cerca.is_finite() { bin(cerca, &[200.0, 500.0, 1000.0, 2000.0]) } else { 5 }] += 1;
                let giro = (ang_diff(s.yaw[k], s.yaw[k0]) * s.pitch[k].to_radians().cos()).hypot(s.pitch[k] - s.pitch[k0]);
                h[10 + bin(giro, &[0.5, 2.0, 5.0, 10.0, 20.0, 45.0])] += 1;
                h[17 + bin(s.pitch[k], &[-10.0, -3.0, 3.0, 10.0])] += 1;
            }
        }
        zt.push(zr.join("|")); ct.push(cr.join("|"));
    }
    for (h, d) in e.iter_mut().zip(&dist_t) { for l in 0..2 { h[l][22] = (d[l] / 100.0).round() as u32; } }
    let e: Vec<Vec<Vec<u32>>> = e.iter().map(|x| x.iter().map(|l| l.to_vec()).collect()).collect();
    json!({"v": 1, "z": zonas, "t": zt, "c": ct, "b": bt, "e": e})
}

// ---------- recorridos precisos, para guardar en el PC ----------
/// Recorridos de todos los jugadores, ronda a ronda (muestras de 1/16 s), en el formato de `recorridos.rs`.
/// Los jugadores van con su posición en la fila de la partida (orden de SteamID, como `pack`).
fn trayectorias(s: &S, freeze: &[i32], players: &[u64], t_last: i32) -> Vec<u8> {
    let mut orden: Vec<String> = players.iter().filter(|&&x| x != 0).map(|x| x.to_string()).collect();
    orden.sort();
    let pos: Vec<u32> = players.iter().map(|sid| orden.iter().position(|x| *x == sid.to_string()).unwrap_or(255) as u32).collect();
    let mut out: Vec<Tramo> = vec![];
    for (ri, &f) in freeze.iter().enumerate() {
        let end = freeze.get(ri + 1).copied().unwrap_or(t_last);
        for p in 0..s.n {
            if players[p] == 0 { continue; }
            let nuevo = || Tramo { ronda: ri as u32 + 1, jugador: p as u32, ..Default::default() };
            let mut tr = nuevo();
            let mut cerrar = |tr: &mut Tramo| { let t = std::mem::replace(tr, nuevo()); if t.t.len() >= 2 { out.push(t); } };
            for t in s.ns(f)..s.ns(end) {
                let k = s.i(t, p);
                if s.alive[k] && !s.x[k].is_nan() {
                    // salto imposible (reaparición): se corta el tramo
                    if tr.pos.last().is_some_and(|q| (q[0] - s.x[k]).hypot(q[1] - s.y[k]) > 400.0) { cerrar(&mut tr); }
                    tr.t.push((s.ticks[t] / STEP) as i64);
                    tr.pos.push([s.x[k], s.y[k], s.z[k]]);
                    tr.mira.push([s.yaw[k], s.pitch[k], 0.0]);
                } else { cerrar(&mut tr); }
            }
            cerrar(&mut tr);
        }
    }
    if std::env::var("CS2COACH_MEDIR").is_ok() {
        for (pos_e, mira, q_pos, q_mira) in [(4.0, 1.0, 1, 1), (4.0, 1.0, 2, 5), (8.0, 2.0, 4, 10), (8.0, 3.0, 4, 15), (12.0, 3.0, 6, 15), (16.0, 3.0, 8, 15),
            (16.0, 4.0, 8, 20), (16.0, 5.0, 8, 25), (24.0, 5.0, 12, 25), (32.0, 8.0, 16, 40), (48.0, 10.0, 24, 50)] {
            let (n, e, v) = recorridos::medir(&pos, &out, recorridos::Tol { pos: pos_e, mira, q_pos, q_mira });
            eprintln!("{pos_e:>4}u {mira:>4}° | {:>6.1} KB | pos media {:.1} p95 {:.1} máx {:.1} | mira media {:.2} p95 {:.2} máx {:.2}", n as f64 / 1024.0, e[0], e[1], e[2], v[0], v[1], v[2]);
        }
    }
    recorridos::codificar(&pos, &out, recorridos::POR_DEFECTO)
}

// ---------- lectura táctica: por qué se pierden las rondas y tendencias de cada equipo ----------
fn compra(v: f64, pistol: bool) -> &'static str {
    if pistol { "pistolas" } else if v < 1600.0 { "eco" } else if v < 3600.0 { "forzada" } else { "compra completa" }
}

#[allow(clippy::too_many_arguments)]
fn tactics(s: &S, yo: usize, freeze: &[i32], deaths: &[&Ev], rend: &[Ev], plants: &[Ev], equip: &AHashMap<(u64, i32), f64>,
           place: &[String], idx: &AHashMap<u64, usize>, players: &[u64], granadas: &[Value], names: &AHashMap<u64, String>) -> Value {
    let n_n = s.n;
    let t_last = *s.ticks.last().unwrap_or(&0);
    let nm = |i: usize| names.get(&players[i]).cloned().unwrap_or_else(|| "?".into());
    let plc = |t: usize, p: usize| -> String { let x = &place[t * n_n + p]; if x.is_empty() { String::new() } else { pretty_place(x) } };
    let mut rondas = vec![];
    // tendencias: (lado del equipo, lugar) -> veces
    let mut plantas: AHashMap<(bool, bool, String), u32> = AHashMap::default(); // (mi equipo?, soy T?, sitio)
    let mut setups: AHashMap<(bool, String), f64> = AHashMap::default(); // (mi equipo?, lugar) -> jugadores CT medios
    let mut ct_rounds = [0u32; 2];
    let mut aperturas: AHashMap<String, [u32; 2]> = AHashMap::default(); // lugar -> [ganadas, perdidas] por mi equipo
    let mut awp: AHashMap<usize, (u32, AHashMap<String, u32>)> = AHashMap::default();
    let mut perdidas_por: AHashMap<&'static str, u32> = AHashMap::default();
    for (ri, &f) in freeze.iter().enumerate() {
        let end = freeze.get(ri + 1).copied().unwrap_or(t_last);
        let t0 = s.ns(f + TICKRATE);
        let my = s.team(t0, yo);
        if my.is_nan() { continue; }
        let mine = |p: usize| s.team(t0, p) == my;
        let soy_t = my == 2.0;
        let winner = rend.iter().filter(|r| r.tick > f && r.tick <= end + TICKRATE).map(|r| match r.s("winner").as_str() { "3" | "CT" => 3.0, "2" | "T" | "TERRORIST" => 2.0, _ => 0.0 }).next().unwrap_or(0.0);
        if winner == 0.0 { continue; }
        let gana = winner == my;
        let pistol = ri == 0 || ri == 12;
        let eq = |own: bool| -> f64 {
            let v: Vec<f64> = (0..n_n).filter(|&p| players[p] != 0 && mine(p) == own && !s.team(t0, p).is_nan())
                .filter_map(|p| equip.get(&(players[p], f + 3 * TICKRATE)).copied()).collect();
            if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 }
        };
        let (cm, cr) = (compra(eq(true), pistol), compra(eq(false), pistol));
        let rd: Vec<&&Ev> = deaths.iter().filter(|r| r.tick > f && r.tick <= end).collect();
        // muertes de mi equipo: (tick, víctima, atacante, arma, tradeada, espalda)
        let mut mias = vec![];
        for (j, r) in rd.iter().enumerate() {
            let Some(&v) = idx.get(&r.sid("user_steamid")) else { continue };
            let a = idx.get(&r.sid("attacker_steamid")).copied();
            if j == 0 {
                let tp = s.ns(r.tick).saturating_sub(1);
                let lugar = plc(tp, v);
                if !lugar.is_empty() { aperturas.entry(lugar).or_default()[if mine(v) { 1 } else { 0 }] += 1; }
            }
            if let Some(a) = a {
                if r.s("weapon") == "awp" && !mine(a) {
                    let e = awp.entry(a).or_default();
                    e.0 += 1;
                    let l = plc(s.ns(r.tick).saturating_sub(1), a);
                    if !l.is_empty() { *e.1.entry(l).or_default() += 1; }
                }
            }
            if !mine(v) { continue; }
            let traded = a.is_some_and(|a| rd[j + 1..].iter().any(|r2| r2.tick - r.tick <= 5 * TICKRATE && idx.get(&r2.sid("user_steamid")) == Some(&a)));
            let tp = s.ns(r.tick).saturating_sub(1);
            let espalda = a.is_some_and(|a| s.yaw_off(tp, v, a) > 100.0);
            // compañero vivo más cercano
            let cerca = (0..n_n).filter(|&p| p != v && mine(p) && s.alive(tp, p)).map(|p| dist(s.eye(tp, p), s.eye(tp, v))).fold(f64::INFINITY, f64::min);
            mias.push((r.tick, v, a, r.s("weapon"), traded, espalda, cerca));
        }
        // dispersión del equipo hasta el primer contacto (o 25 s)
        let first = rd.first().map(|r| r.tick).unwrap_or(end).min(f + 25 * TICKRATE);
        let (mut disp, mut nd) = (0.0, 0.0);
        let mut t = s.ns(f + 5 * TICKRATE);
        while t < s.ns(first) {
            let al: Vec<usize> = (0..n_n).filter(|&p| mine(p) && s.alive(t, p)).collect();
            if al.len() >= 3 {
                let (cx, cy) = (al.iter().map(|&p| s.x[t * n_n + p]).sum::<f64>() / al.len() as f64, al.iter().map(|&p| s.y[t * n_n + p]).sum::<f64>() / al.len() as f64);
                disp += al.iter().map(|&p| ((s.x[t * n_n + p] - cx).powi(2) + (s.y[t * n_n + p] - cy).powi(2)).sqrt()).sum::<f64>() / al.len() as f64;
                nd += 1.0;
            }
            t += SPS;
        }
        let disp = if nd > 0.0 { disp / nd } else { 0.0 };
        // planta
        let planta = plants.iter().find(|r| r.tick > f && r.tick <= end).and_then(|r| {
            let p = *idx.get(&r.sid("user_steamid"))?;
            Some((p, plc(s.ns(r.tick), p)))
        });
        if let Some((p, site)) = &planta { if !site.is_empty() { *plantas.entry((mine(*p), soy_t, site.clone())).or_default() += 1; } }
        // colocación de los CT a los 20 s
        let ts = s.ns(f + 20 * TICKRATE);
        if ts < s.t && s.ticks[ts] < first.max(f + 20 * TICKRATE) {
            for own in [true, false] {
                let ct_side = if own { !soy_t } else { soy_t };
                if !ct_side { continue; }
                ct_rounds[own as usize] += 1;
                for p in 0..n_n {
                    if players[p] == 0 || mine(p) != own || !s.alive(ts, p) { continue; }
                    let l = plc(ts, p);
                    if !l.is_empty() { *setups.entry((own, l)).or_default() += 1.0; }
                }
            }
        }
        let utilidad = granadas.iter().filter(|g| g[1].as_i64() == Some(ri as i64 + 1) && g[2].as_u64().is_some_and(|p| mine(p as usize))).count();
        // motivos de derrota
        let mut motivos: Vec<(&'static str, String)> = vec![];
        if !gana {
            let sin_trade = mias.iter().filter(|m| !m.4 && m.6 < 1000.0).count();
            let aislados = mias.iter().filter(|m| !m.4 && m.6 > 1600.0 && m.6.is_finite()).count();
            let awp_solos: Vec<_> = mias.iter().filter(|m| m.3 == "awp" && !m.4).collect();
            let rival_buy = cr == "compra completa";
            if cm == "eco" && rival_buy {
                motivos.push(("eco", "Ronda de eco contra compra completa: perderla entra dentro de lo normal. Lo importante es salvar algo o llevarse daño.".into()));
            }
            if cm == "compra completa" && (cr == "eco" || cr == "forzada") {
                motivos.push(("anti", format!("Perdisteis con compra completa contra su {cr}. Con mejores armas hay que jugar juntos y a distancia, sin regalar duelos cortos.")));
            }
            // lurker caído y luego muertes por la espalda
            if let Some(l) = mias.iter().find(|m| {
                let tp = s.ns(m.0).saturating_sub(1);
                let rest: Vec<usize> = (0..n_n).filter(|&p| p != m.1 && mine(p) && s.alive(tp, p)).collect();
                rest.len() >= 2 && {
                    let (cx, cy) = (rest.iter().map(|&p| s.x[tp * n_n + p]).sum::<f64>() / rest.len() as f64, rest.iter().map(|&p| s.y[tp * n_n + p]).sum::<f64>() / rest.len() as f64);
                    ((s.x[tp * n_n + m.1] - cx).powi(2) + (s.y[tp * n_n + m.1] - cy).powi(2)).sqrt() > 1800.0
                }
            }) {
                let luego = mias.iter().filter(|m| m.0 > l.0 && m.5).count();
                if luego > 0 {
                    motivos.push(("lurker", format!("El lurker ({}) cayó en {} y después os cogieron la espalda ({} muerte{} desde atrás). Si cae el que cubre el flanco, alguien tiene que vigilarlo.",
                        nm(l.1), plc(s.ns(l.0).saturating_sub(1), l.1), luego, if luego > 1 { "s" } else { "" })));
                }
            }
            if awp_solos.len() >= 2 {
                let a = awp_solos[0].2.unwrap();
                motivos.push(("awp", format!("Os asomasteis de uno en uno a la AWP de {}: {} muertes sin devolver. Contra una AWP: flash antes de asomar, o salir dos a la vez.", nm(a), awp_solos.len())));
            }
            if disp > 1400.0 && (cm == "forzada" || cm == "eco") && rival_buy {
                motivos.push(("disperso", format!("Estabais muy dispersos ({:.0} u de media del centro del equipo) en una {cm} contra compra completa. Con peores armas hay que juntarse y forzar duelos cortos a la vez.", disp)));
            } else if aislados >= 3 {
                motivos.push(("disperso", format!("{} muertes sin nadie a menos de 1600 u: cada uno jugó su duelo solo. Moveos por parejas para poder devolver la kill.", aislados)));
            }
            if sin_trade >= 2 {
                motivos.push(("trade", format!("{} muertes con un compañero a menos de 1000 u que no devolvió la kill en 5 s: el trade estaba ahí y no llegó.", sin_trade)));
            }
            if let Some(m0) = rd.first() {
                if idx.get(&m0.sid("user_steamid")).is_some_and(|&v| mine(v)) && motivos.iter().all(|x| x.0 == "eco") {
                    let v = idx[&m0.sid("user_steamid")];
                    motivos.push(("apertura", format!("Perdisteis el primer duelo ({} en {}) y jugasteis el resto en inferioridad.", nm(v), plc(s.ns(m0.tick).saturating_sub(1), v))));
                }
            }
            if cm == "compra completa" && utilidad < 3 {
                motivos.push(("utilidad", format!("Solo {} granada{} lanzada{} con compra completa: entrar o aguantar sin utilidad os deja a merced del rival.", utilidad, if utilidad == 1 { "" } else { "s" }, if utilidad == 1 { "" } else { "s" })));
            }
            match &planta {
                Some((p, site)) if mine(*p) => motivos.push(("postplant", format!("Plantasteis en {site} pero perdisteis el post-plant: tras plantar, separaos para cruzar fuego sobre la bomba en vez de buscar duelos."))),
                Some((_, site)) if !soy_t && {
                    let tk = plants.iter().find(|r| r.tick > f && r.tick <= end).map(|r| s.ns(r.tick)).unwrap_or(0);
                    let nos = (0..n_n).filter(|&p| mine(p) && s.alive(tk, p)).count();
                    let ellos = (0..n_n).filter(|&p| players[p] != 0 && !mine(p) && !s.team(t0, p).is_nan() && s.alive(tk, p)).count();
                    nos >= 2 && nos >= ellos
                } => motivos.push(("retake", format!("Retake perdido en {site} sin estar en inferioridad: entrad juntos y con utilidad, no de uno en uno."))),
                _ => {}
            }
            for (k, _) in &motivos { *perdidas_por.entry(k).or_default() += 1; }
        }
        rondas.push(json!({"n": ri + 1, "lado": if soy_t { "T" } else { "CT" }, "gana": gana, "compra": [cm, cr],
            "planta": planta.as_ref().map(|x| x.1.clone()), "dispersion": disp.round(), "utilidad": utilidad,
            "motivos": motivos.iter().map(|m| m.1.clone()).collect::<Vec<_>>()}));
    }
    // frases de tendencias
    let top = |m: &AHashMap<String, u32>, k: usize| -> Vec<(String, u32)> { let mut v: Vec<_> = m.iter().map(|(a, b)| (a.clone(), *b)).collect(); v.sort_by(|a, b| b.1.cmp(&a.1)); v.truncate(k); v };
    let mut tend = |own: bool| -> Vec<String> {
        let mut out = vec![];
        let atk_t = if own { true } else { false };
        let _ = atk_t;
        // ataque: dónde plantan
        let mut sitios: AHashMap<String, u32> = AHashMap::default();
        let mut t_r = 0;
        for ((m, soy_t, site), c) in &plantas { if *m == own { *sitios.entry(site.clone()).or_default() += c; let _ = soy_t; } }
        for r in &rondas { let lado_eq = if own { r["lado"] == "T" } else { r["lado"] == "CT" }; if lado_eq { t_r += 1; } }
        if t_r > 0 {
            let tot: u32 = sitios.values().sum();
            let lista = top(&sitios, 2).iter().map(|(a, b)| format!("{a} ({b})")).collect::<Vec<_>>().join(", ");
            if tot > 0 { out.push(format!("De T plantaron en {tot} de {t_r} rondas: {lista}.")); }
        }
        // defensa: colocación típica
        let n = ct_rounds[own as usize];
        if n > 0 {
            let mut v: Vec<(String, f64)> = setups.iter().filter(|((o, _), _)| *o == own).map(|((_, l), c)| (l.clone(), c / n as f64)).collect();
            v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
            let l = v.iter().filter(|x| x.1 >= 0.4).take(4).map(|(a, c)| format!("{a} ({c:.1})")).collect::<Vec<_>>();
            if !l.is_empty() { out.push(format!("De CT, a los 20 s suelen estar en: {}.", l.join(", "))); }
        }
        // AWP
        for (a, (c, lugares)) in &awp {
            if players[*a] == 0 { continue; }
            let es_mio = s.team(s.t.saturating_sub(1), *a) == s.team(s.t.saturating_sub(1), yo);
            if es_mio == own || *c < 3 { continue; }
            let l = top(lugares, 2).iter().map(|x| x.0.clone()).collect::<Vec<_>>().join(" y ");
            out.push(format!("{} mata con AWP desde {l} ({c} kills con AWP).", nm(*a)));
        }
        out
    };
    let (riv, eq) = (tend(false), tend(true));
    // hábitos de ataque para la base común: [rondas de T, plantas en A, plantas en B]
    let hab = |own: bool| -> [u32; 3] {
        let tr = rondas.iter().filter(|r| (r["lado"] == "T") == own).count() as u32;
        let (mut a, mut b) = (0, 0);
        for ((m, _, site), c) in &plantas {
            if *m != own { continue; }
            if site.ends_with(" A") || site.starts_with("A ") || site == "A" { a += c } else if site.ends_with(" B") || site.starts_with("B ") || site == "B" { b += c }
        }
        [tr, a, b]
    };
    let habitos = json!({"yo": hab(true), "rival": hab(false)});
    // duelos de apertura
    let mut ap: Vec<_> = aperturas.into_iter().filter(|(_, v)| v[0] + v[1] >= 3).collect();
    ap.sort_by(|a, b| (b.1[0] + b.1[1]).cmp(&(a.1[0] + a.1[1])));
    let aperturas: Vec<String> = ap.iter().take(4).map(|(l, v)| format!("{l}: ganasteis {} de {} primeros duelos", v[0], v[0] + v[1])).collect();
    let mut causas: Vec<_> = perdidas_por.into_iter().collect();
    causas.sort_by(|a, b| b.1.cmp(&a.1));
    json!({"habitos": habitos, "rondas": rondas, "rivales": riv, "equipo": eq, "aperturas": aperturas, "causas": causas})
}
