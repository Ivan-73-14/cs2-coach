//! Entrenador: compara cada métrica con lo típico de tu rango (calibración común) y elige consejos.
//! Port de coach.py (la parte de aplicar el modelo; el ajuste lo publica el administrador).
use serde_json::{json, Value};

// clave, nombre (nomenclatura Leetify cuando existe), mayor_es_mejor, unidad, decimales, categoría, muestra mínima
pub const METRICS: &[(&str, &str, bool, &str, i32, &str, Option<(&str, f64)>)] = &[
    ("cp_mediana", "Preaim", false, "°", 1, "Puntería", Some(("cp_n", 5.0))),
    ("reaccion_ms", "Tiempo de reacción", false, " ms", 0, "Puntería", Some(("reaccion_n", 4.0))),
    ("ttd_ms", "Time to damage", false, " ms", 0, "Puntería", Some(("ttd_n", 4.0))),
    ("aim_pct", "Aim a matar", true, "%", 0, "Puntería", Some(("aim_n", 20.0))),
    ("precision_pct", "Precisión", true, "%", 0, "Puntería", Some(("precision_n", 20.0))),
    ("primer_disparo_pct", "Primer disparo", true, "%", 0, "Puntería", Some(("primer_disparo_n", 8.0))),
    ("recoil_pct", "Spray accuracy", true, "%", 0, "Puntería", Some(("recoil_n", 15.0))),
    ("strafe_ok_pct", "Counter-strafing", true, "%", 0, "Puntería", Some(("disparos", 8.0))),
    ("hs_pct", "Headshot %", true, "%", 0, "Puntería", Some(("kills", 4.0))),
    ("disparos_innecesarios_ronda", "Disparos innecesarios", false, "/ronda", 1, "Conciencia", Some(("balas", 60.0))),
    ("pasos_cerca_por_ronda", "Ruido innecesario", false, "/ronda", 2, "Movimiento", None),
    ("suelo_contacto_pct", "Mirar al suelo", false, "%", 1, "Movimiento", None),
    ("shift_innecesario_ronda", "Shift innecesario", false, " s/ronda", 1, "Movimiento", None),
    ("info_ignorada_pct", "Reacción al minimapa", false, "%", 0, "Conciencia", Some(("info_ocasiones", 3.0))),
    ("angulos_pct", "Ángulos sin limpiar", false, "%", 0, "Conciencia", Some(("angulos_n", 6.0))),
    ("espalda_pct", "Muertes por la espalda", false, "%", 0, "Conciencia", Some(("deaths", 5.0))),
    ("utilidad_valor_ronda", "Valor de la utilidad", true, "/ronda", 2, "Utilidad", None),
    ("trade_pct", "Traded deaths", true, "%", 0, "Equipo", Some(("deaths", 5.0))),
    ("duelos_pct", "Duelos ganados", true, "%", 0, "Impacto", Some(("duelos_n", 8.0))),
    ("adr", "ADR", true, "", 0, "Impacto", None),
    ("kd", "K/D", true, "", 2, "Impacto", None),
];
const CATS: &[&str] = &["Impacto", "Puntería", "Movimiento", "Conciencia", "Utilidad", "Equipo"];
const RMIN: f64 = 1000.0;
const RMAX: f64 = 40000.0;   // el mejor profesional (el panel muestra "35.000+" desde 35.000)

fn advice(k: &str) -> &'static str {
    match k {
        "cp_mediana" => "Cuando aparece un enemigo tu mira está lejos de su cabeza. Antes de asomar a cada esquina, deja la mira pegada al borde y a la altura de la cabeza: así solo tendrás que hacer un ajuste pequeño.",
        "ttd_ms" => "Tardas en hacer daño desde que ves al enemigo. Calienta 10 minutos antes de jugar (Aim Botz o un mapa de prefire del mapa que vayas a jugar) y asoma ya preparado para disparar.",
        "reaccion_ms" => "Tardas en disparar desde que aparece el enemigo. Asoma ya preparado para disparar (mira colocada, sin moverte) y calienta antes de jugar con un mapa de reflejos o de prefire.",
        "aim_pct" => "Cuando disparas a un enemigo que tienes a la vista, muchas balas fallan. Frena antes de disparar, coloca la mira en el cuerpo o la cabeza antes de apretar y usa ráfagas cortas a media y larga distancia.",
        "disparos_innecesarios_ronda" => "Gastas muchas balas en humos o esquinas sin ninguna pista de que haya alguien. Delatas tu posición y te pueden pillar recargando. Dispara a un humo solo si has visto, oído o te han cantado a alguien ahí, y con pocas balas.",
        "precision_pct" => "Muchas de tus balas no impactan aunque tengas al enemigo a la vista. Dispara parado (counter-strafe), en ráfagas cortas a media y larga distancia, y no dispares mientras saltas o corres.",
        "primer_disparo_pct" => "Tu primera bala falla a menudo. Coloca bien la mira antes de asomar y espera a estar completamente parado para el primer disparo: es la bala más precisa.",
        "recoil_pct" => "En las ráfagas largas las balas se te van. Practica el patrón de recoil de la AK y la M4 (tirando hacia abajo y compensando a los lados) o usa ráfagas de 3-5 balas y resetea.",
        "strafe_ok_pct" => "Disparas mientras te mueves y la bala no va donde apuntas. Antes de disparar suelta la tecla y pulsa un instante la contraria (A↔D) para frenar en seco.",
        "hs_pct" => "Pocas de tus kills son a la cabeza. Revisa la altura de tu mira: llévala a la altura de la cabeza, no del pecho.",
        "pasos_cerca_por_ronda" => "Te oyen correr cuando aún no saben dónde estás: vas solo, nadie te ha visto y hay un enemigo cerca. En esas situaciones camina con shift; corre solo para cruzar, si ya te han visto o si vais en grupo.",
        "suelo_contacto_pct" => "Al moverte cerca de enemigos llevas la mira hacia el suelo. Mantenla a la altura de la cabeza todo el rato, también mientras caminas o subes escaleras.",
        "shift_innecesario_ronda" => "Vas con shift cuando ya sabéis dónde están todos los rivales y están lejos: ahí no te oyen y pierdes tiempo. Si falta alguno por localizar, el shift sí tiene sentido.",
        "info_ignorada_pct" => "Cuando matan a un compañero cerca de ti sigues mirando a otro sitio. Tras cada muerte de tu equipo mira el minimapa y gírate hacia donde ha caído: el asesino suele seguir ahí.",
        "angulos_pct" => "Al avanzar te aparecen enemigos fuera de tu mira: vas mirando al frente con esquinas abiertas a los lados. Avanza esquina a esquina (\"cortando el pastel\"), mira primero el ángulo más peligroso y deja que un compañero cubra el resto.",
        "espalda_pct" => "Te matan por la espalda o por los lados. Antes de quedarte quieto, limpia los ángulos abiertos y no des la espalda a zonas que nadie de tu equipo vigila.",
        "utilidad_valor_ronda" => "Tu utilidad aporta poco: tiras pocas granadas o no ciegan ni dañan a nadie. Aprende 2-3 flashes y un humo para cada lado del mapa que más juegas y úsalos todas las rondas.",
        "trade_pct" => "Mueres solo y nadie puede devolver la kill. Juega a una distancia desde la que un compañero pueda tradearte si caes.",
        "duelos_pct" => "Pierdes muchos duelos de frente. Asoma con la mira ya colocada y parado para el primer disparo, no repitas el mismo pico y busca duelos con ventaja: una flash, un compañero que cruce o el rival distraído con otro.",
        "adr" => "Haces poco daño por ronda. Busca duelos en los que tengas ventaja (utilidad, compañero cerca, posición) y no te quedes rondas enteras sin disparar.",
        _ => "Mueres más de lo que matas. Antes de cada pico pregúntate si ganas algo: si no tienes información ni apoyo, espera o recoloca.",
    }
}

fn met(k: &str) -> &'static (&'static str, &'static str, bool, &'static str, i32, &'static str, Option<(&'static str, f64)>) {
    METRICS.iter().find(|m| m.0 == k).unwrap()
}

fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}

/// fila de jugador con las métricas derivadas
fn row(p: &Value) -> Value {
    let mut q = p.clone();
    let (k, d) = (num(p, "kills").unwrap_or(0.0), num(p, "deaths").unwrap_or(0.0));
    q["kd"] = json!(if d > 0.0 { k / d } else { k });
    q["strafe_ok_pct"] = json!(100.0 - num(p, "strafe_mal_pct").unwrap_or(0.0));
    q
}

fn enough(r: &Value, key: &str) -> bool {
    match met(key).6 {
        None => true,
        Some((f, n)) => num(r, f).unwrap_or(0.0) >= n,
    }
}

fn r50(x: f64) -> i64 {
    ((x.clamp(RMIN, RMAX) / 50.0).round() * 50.0) as i64
}

pub struct Model {
    cal: Value,
    n: i64,
    pop_local: Vec<(String, f64, f64, bool)>,
}

impl Model {
    pub fn new(cal: Option<Value>, rows: &[Value]) -> Model {
        let cal = cal.unwrap_or(json!({}));
        let n = cal.get("n").and_then(|x| x.as_i64()).unwrap_or(0);
        // sin calibración común: comparar con la población de tus propias partidas
        let mut pop_local = vec![];
        for m in METRICS {
            let mut v: Vec<f64> = rows.iter().filter(|r| enough(r, m.0)).filter_map(|r| num(r, m.0)).collect();
            if v.len() >= 10 {
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let med = v[v.len() / 2];
                let mean = v.iter().sum::<f64>() / v.len() as f64;
                let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
                pop_local.push((m.0.to_string(), med, if sd > 0.0 { sd } else { 1.0 }, m.2));
            }
        }
        Model { cal, n, pop_local }
    }
    fn fit(&self, k: &str) -> Option<&Value> {
        self.cal.get("fit").and_then(|f| f.get(k)).filter(|f| f.get("ok").and_then(|x| x.as_bool()).unwrap_or(false))
    }
    /// Premier equivalente: el que ocupa tu mismo percentil en esa métrica (base común)
    pub fn equiv(&self, k: &str, v: Option<f64>) -> Option<i64> {
        let v = v?;
        let arr = |x: &Value| -> Option<Vec<f64>> { x.as_array()?.iter().map(|y| y.as_f64()).collect() };
        // q2/qp2 (con profesionales, de 1 en 1 y con los Premier de las mismas filas); si no, q/q_premier (solo la base común)
        let tablas = match (self.cal.get("q2").and_then(|q| q.get(k)).and_then(arr), self.cal.get("qp2").and_then(|q| q.get(k)).and_then(arr)) {
            (Some(q), Some(qp)) if q.len() == qp.len() && q.len() > 1 => Some((q, qp)),
            _ => match (self.cal.get("q").and_then(|q| q.get(k)).and_then(arr), self.cal.get("q_premier").and_then(arr)) {
                (Some(q), Some(qp)) => Some((q, qp)),
                _ => None,
            },
        };
        if let Some((q, qp)) = tablas {
            let n = (q.len() - 1) as f64;
            // posición de v entre los percentiles (con empates: el centro del tramo plano)
            let pos = |v: f64| -> f64 {
                if v <= q[0] { return 0.0; }
                if v >= q[q.len() - 1] { return n; }
                let lo = q.iter().position(|&x| x >= v).unwrap();
                let hi = q.iter().rposition(|&x| x <= v);
                match hi {
                    Some(h) if h >= lo => (lo + h) as f64 / 2.0,
                    _ => { let (a, b) = (q[lo - 1], q[lo]); (lo - 1) as f64 + (v - a) / (b - a) }
                }
            };
            let mut p = pos(v) / n;
            if !met(k).2 { p = 1.0 - p; }
            let x = p * (qp.len() - 1) as f64;
            let (i, f) = (x.floor() as usize, x - x.floor());
            let j = (i + 1).min(qp.len() - 1);
            let lp = qp[i].max(1.0).ln() * (1.0 - f) + qp[j].max(1.0).ln() * f;
            return Some(r50(lp.exp()));
        }
        let f = self.fit(k)?;
        Some(r50((num(f, "c")? + num(f, "d")? * v).exp()))
    }
    pub fn z(&self, k: &str, v: Option<f64>, premier: f64) -> Option<f64> {
        let v = v?;
        if let (Some(f), true) = (self.fit(k), premier > 0.0) {
            let e = num(f, "a")? + num(f, "b")? * premier.ln();
            let sd = num(f, "sd").filter(|x| *x != 0.0).unwrap_or(1.0);
            let zz = (v - e) / sd;
            return Some(if met(k).2 { zz } else { -zz });
        }
        let (med, sd, up) = if let Some(p) = self.cal.get("pop").and_then(|p| p.get(k)).and_then(|p| p.as_array()) {
            (p[0].as_f64()?, p[1].as_f64()?, p[2].as_bool()?)
        } else {
            let p = self.pop_local.iter().find(|p| p.0 == k)?;
            (p.1, p.2, p.3)
        };
        let zz = (v - med) / sd;
        Some(if up { zz } else { -zz })
    }
    /// Nivel de una partida: mitad técnica (level) y mitad rendimiento frente a la sala.
    /// Rendimiento: Premier medio de la sala × e^(γ·I), con I = cuánto mejor que los otros 9 en ADR y K/D (en desviaciones).
    /// Sin Premier de la sala (Competitivo) o sin datos, solo la técnica.
    pub fn level_partida(&self, r: &Value, sala: Option<(f64, f64)>) -> Option<i64> {
        let tec = self.level_ln(r)?;
        let Some((ln_sala, i)) = sala else { return Some(r50(tec.exp())) };
        let rd = self.cal.get("rendimiento");
        let g = rd.and_then(|x| num(x, "gamma")).unwrap_or(0.4);
        let w = rd.and_then(|x| num(x, "peso_tecnica")).unwrap_or(0.5);
        Some(r50((w * tec + (1.0 - w) * (ln_sala + g * i)).exp()))
    }
    fn level_ln(&self, r: &Value) -> Option<f64> {
        let rd = self.cal.get("ridge")?;
        let feats = rd.get("feats")?.as_array()?;
        let (mu, sd, w) = (rd.get("mu")?.as_array()?, rd.get("sd")?.as_array()?, rd.get("w")?.as_array()?);
        let mut y = num(rd, "y0")?;
        for (i, f) in feats.iter().enumerate() {
            let x = num(r, f.as_str()?).unwrap_or(0.0);
            y += (x - mu[i].as_f64()?) / sd[i].as_f64()? * w[i].as_f64()?;
        }
        Some(y)
    }
    fn giro(&self) -> (f64, f64) {
        (num(&self.cal, "giro_med").unwrap_or(0.07), num(&self.cal, "giro_p75").unwrap_or(0.12))
    }
}

fn verdict(z: Option<f64>) -> Value {
    match z {
        None => Value::Null,
        Some(z) => json!(if z >= 1.0 { "muy bien" } else if z >= 0.35 { "bien" } else if z >= -0.35 { "normal" } else if z >= -1.0 { "a mejorar" } else { "muy mal" }),
    }
}

fn gmean50(v: &[f64]) -> Option<i64> {
    if v.is_empty() { None } else { Some(r50((v.iter().sum::<f64>() / v.len() as f64).exp())) }
}

/// Peso de una partida según su antigüedad (en partidas): la mitad cada VIDA_MEDIA partidas.
/// Así tu nivel sigue tu forma actual: con 20, las últimas ~30 deciden casi todo y las de hace 100 apenas cuentan.
const VIDA_MEDIA: f64 = 20.0;
fn peso(k: usize, n: usize) -> f64 { 0.5f64.powf((n.saturating_sub(1 + k)) as f64 / VIDA_MEDIA) }
/// media ponderada por recencia de pares (índice de partida, valor)
fn wmean(v: &[(usize, f64)], n: usize) -> Option<f64> {
    let (sw, sx) = v.iter().fold((0.0, 0.0), |(a, b), &(k, x)| { let w = peso(k, n); (a + w, b + w * x) });
    if sw > 0.0 { Some(sx / sw) } else { None }
}
fn wgmean50(v: &[(usize, f64)], n: usize) -> Option<i64> { wmean(v, n).map(|x| r50(x.exp())) }

/// valora cada métrica de un jugador respecto a su Premier: categorías y lista ordenada (peor primero)
fn evaluate(mdl: &Model, r: &Value, refp: f64) -> (Vec<Vec<Value>>, Vec<(f64, Value)>) {
    let mut cats: Vec<Vec<Value>> = vec![vec![]; CATS.len()];
    let mut scored: Vec<(f64, Value)> = vec![];
    for mt in METRICS {
        let v = num(r, mt.0);
        let ok = enough(r, mt.0);
        let eq = if ok { mdl.equiv(mt.0, v) } else { None };
        // por encima/debajo de su Premier (si no hay Premier: respecto a lo típico)
        let zz = if !ok { None } else if let (Some(e), true) = (eq, refp > 0.0) { Some(((e as f64) / refp).ln() / 0.25) } else { mdl.z(mt.0, v, refp) };
        if let Some(z) = zz { scored.push((z, json!({"key": mt.0, "nombre": mt.1, "equiv": eq}))); }
        let ci = CATS.iter().position(|c| *c == mt.5).unwrap();
        cats[ci].push(json!({"key": mt.0, "nombre": mt.1, "valor": v, "unidad": mt.3, "dec": mt.4, "equiv": eq, "z": zz, "veredicto": verdict(zz)}));
    }
    scored.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    (cats, scored)
}

fn cat_equiv(xs: &[Value]) -> Option<i64> {
    let eqs: Vec<f64> = xs.iter().filter_map(|x| x["equiv"].as_f64()).map(|x| x.ln()).collect();
    gmean50(&eqs)
}

/// ficha compacta de otro jugador de la partida: {m: {clave: [valor, equiv]}, c: [equiv por categoría], f: fuertes, d: flojos}
fn ficha(mdl: &Model, r: &Value) -> Value {
    let refp = num(r, "premier").unwrap_or(0.0);
    let (cats, scored) = evaluate(mdl, r, refp);
    let mut m = serde_json::Map::new();
    for x in cats.iter().flatten() {
        if x["valor"].is_null() { continue; }
        let v = x["valor"].as_f64().unwrap_or(0.0);
        let k = 10f64.powi(x["dec"].as_i64().unwrap_or(0) as i32);
        m.insert(x["key"].as_str().unwrap().into(), json!([(v * k).round() / k, x["equiv"]]));
    }
    json!({"m": m, "c": cats.iter().map(|xs| cat_equiv(xs)).collect::<Vec<_>>(),
           "f": scored.iter().rev().filter(|x| x.0 > 0.38).take(3).map(|x| x.1["key"].clone()).collect::<Vec<_>>(),
           "d": scored.iter().filter(|x| x.0 < -0.42).take(3).map(|x| x.1["key"].clone()).collect::<Vec<_>>()})
}

/// Para cada jugador: Premier medio de los OTROS 9 (ln, media geométrica: la dificultad de la partida, sin su propio
/// elo) y su rendimiento I frente a ellos: media de su ADR y su ln(K/D) tipificados dentro de la partida.
/// Solo partidas de Premier 5v5 con 5+ Premier conocidos entre los demás.
fn sala(m: &Value) -> Option<std::collections::HashMap<String, (f64, f64)>> {
    let o = m["players"].as_object()?;
    if o.len() < 8 { return None; }
    let pr: Vec<Option<f64>> = o.values().map(|p| p["premier"].as_f64().filter(|x| *x >= 500.0).map(|x| x.ln())).collect();
    let adr: Vec<f64> = o.values().map(|p| num(p, "adr").unwrap_or(0.0)).collect();
    let kd: Vec<f64> = o.values().map(|p| { let (k, d) = (num(p, "kills").unwrap_or(0.0), num(p, "deaths").unwrap_or(0.0).max(1.0)); (k / d).max(0.05).ln() }).collect();
    let z = |v: &[f64]| -> Vec<f64> {
        let n = v.len() as f64; let mu = v.iter().sum::<f64>() / n;
        let sd = (v.iter().map(|x| (x - mu).powi(2)).sum::<f64>() / n).sqrt();
        v.iter().map(|x| if sd > 0.0 { (x - mu) / sd } else { 0.0 }).collect()
    };
    let (za, zk) = (z(&adr), z(&kd));
    Some(o.keys().enumerate().filter_map(|(i, k)| {
        let otros: Vec<f64> = pr.iter().enumerate().filter(|(j, _)| *j != i).filter_map(|(_, x)| *x).collect();
        if otros.len() < 5 { return None; }
        Some((k.clone(), (otros.iter().sum::<f64>() / otros.len() as f64, (za[i] + zk[i]) / 2.0)))
    }).collect())
}

/// modo de juego de una partida: "premier", "competitivo" o "companeros" (Wingman, 2v2).
/// Las analizadas desde la 1.3.3 lo traen; en las anteriores se deduce: 4 jugadores = Compañeros, y un "Premier"
/// por debajo de 100 era en realidad el rango de Competitivo o de Compañeros (del 1 al 18).
pub fn modo(m: &Value, me: &str) -> &'static str {
    match m.get("modo").and_then(|x| x.as_str()) {
        Some("premier") => return "premier",
        Some("competitivo") => return "competitivo",
        Some("companeros") => return "companeros",
        _ => {}
    }
    if m["players"].as_object().map_or(false, |o| o.len() <= 4) { return "companeros"; }
    match m["players"].get(me).and_then(|p| p["premier"].as_f64()) {
        Some(x) if x > 0.0 && x < 100.0 => "competitivo",
        _ => "premier",
    }
}

/// modelo de vista del panel (mismo formato que coach.build)
pub fn build(matches: &[Value], me: &str, cal: Option<Value>, cm360: Option<f64>) -> Value {
    let all_rows: Vec<Value> = matches.iter().flat_map(|m| m["players"].as_object().into_iter().flat_map(|o| o.values().map(row))).collect();
    let mdl = Model::new(cal, &all_rows);
    let mut partidas = vec![];
    let mut my_eq: Vec<Vec<(usize, f64)>> = vec![vec![]; METRICS.len()];
    let mut my_z: Vec<Vec<(usize, f64)>> = vec![vec![]; METRICS.len()];
    let mut my_v: Vec<Vec<(usize, f64)>> = vec![vec![]; METRICS.len()];
    for m in matches {
        let meid = m.get("me").and_then(|x| x.as_str()).unwrap_or(me);
        let Some(mut mine) = m["players"].get(meid).map(row) else { continue };
        let md = modo(m, meid);
        let es_premier = md == "premier";
        // fuera de Premier el "premier" de la demo es el rango del modo (1-18): no es comparable
        if !es_premier { mine["premier"] = Value::Null; mine["premier_delta"] = Value::Null; }
        // Compañeros (2v2) no cuenta para tus medias ni tu nivel: la calibración es de 5v5
        let cuenta = md != "companeros";
        let sl = if es_premier { sala(m) } else { None };
        let sala_de = |sid: &str| sl.as_ref().and_then(|x| x.get(sid).copied());
        let refp = num(&mine, "premier").unwrap_or(0.0);
        let (cats, scored) = evaluate(&mdl, &mine, refp);
        for (mi, mt) in METRICS.iter().enumerate() {
            if !cuenta || !enough(&mine, mt.0) { continue; }
            let it = cats.iter().flatten().find(|x| x["key"] == mt.0).unwrap();
            if let Some(e) = it["equiv"].as_f64() { my_eq[mi].push((partidas.len(), e.ln())); }
            if let Some(x) = it["valor"].as_f64() { my_v[mi].push((partidas.len(), x)); }
            if let Some(z) = it["z"].as_f64() { my_z[mi].push((partidas.len(), z)); }
        }
        let cat_out: Vec<Value> = CATS.iter().zip(&cats).map(|(c, xs)| {
            let zs: Vec<f64> = xs.iter().filter_map(|x| x["z"].as_f64()).collect();
            let zm = if zs.is_empty() { None } else { Some(zs.iter().sum::<f64>() / zs.len() as f64) };
            json!({"nombre": c, "equiv": cat_equiv(xs), "veredicto": verdict(zm), "metricas": xs})
        }).collect();
        let mut tips: Vec<Value> = scored.iter().filter(|x| x.0 < -0.42).take(3)
            .map(|x| json!({"titulo": x.1["nombre"], "texto": advice(x.1["key"].as_str().unwrap()), "equiv": x.1["equiv"]})).collect();
        let strong: Vec<Value> = scored.iter().rev().filter(|x| x.0 > 0.38).take(3).map(|x| json!({"nombre": x.1["nombre"], "equiv": x.1["equiv"]})).collect();
        let u = mine.get("utilidad").cloned().unwrap_or(json!({}));
        if num(&u, "utilidad_perdida").unwrap_or(0.0) >= 2000.0 && tips.len() < 3 {
            tips.push(json!({"titulo": "Utilidad sin usar", "equiv": null,
                "texto": format!("Moriste {} veces con granadas encima ({} $ tirados). Si ves que vas a pelear, lanza antes lo que lleves.",
                    num(&u, "muertes_con_utilidad").unwrap_or(0.0) as i64, num(&u, "utilidad_perdida").unwrap_or(0.0) as i64)}));
        }
        let gt = num(&mine, "giro_tarde").unwrap_or(0.0);
        if gt >= 2.0 && tips.len() < 3 {
            tips.push(json!({"titulo": "Giros tardíos", "equiv": null,
                "texto": format!("{} veces te mató alguien que apareció lejos de tu mira y no llegaste a girarte. Si se repite, sube la sensibilidad un 10-15 %.", gt as i64)}));
        }
        let players: Vec<Value> = m["players"].as_object().map(|o| o.iter().map(|(sid, p)| {
            let mut r = row(p);
            // fuera de Premier su "premier" es el rango del modo (1-18): su ficha se compara con lo típico, no con eso
            if !es_premier { r["premier"] = Value::Null; }
            json!({"name": p["name"], "team": p["team"], "me": sid == meid, "k": p["kills"], "d": p["deaths"], "a": p.get("assists").cloned().unwrap_or(json!(0)),
                   "adr": p["adr"], "premier": if es_premier { p.get("premier").cloned().unwrap_or(Value::Null) } else { Value::Null },
                   "nivel": if cuenta { json!(mdl.level_partida(&r, sala_de(sid))) } else { Value::Null },
                   "ficha": if sid == meid { Value::Null } else { ficha(&mdl, &r) }})
        }).collect()).unwrap_or_default();
        partidas.push(json!({
            "demo": m["demo"], "mapa": m["map"], "fecha": m.get("fecha").cloned().unwrap_or(json!(0)), "score": m.get("score").cloned().unwrap_or(Value::Null),
            "premier": mine.get("premier").cloned().unwrap_or(Value::Null), "delta": mine.get("premier_delta").cloned().unwrap_or(Value::Null),
            "modo": md, "nivel": if cuenta { json!(mdl.level_partida(&mine, sala_de(meid))) } else { Value::Null }, "k": mine["kills"], "d": mine["deaths"], "a": mine.get("assists").cloned().unwrap_or(json!(0)),
            "adr": mine["adr"], "hs": mine.get("hs_pct").cloned().unwrap_or(Value::Null),
            "categorias": cat_out, "consejos": tips, "fuertes": strong, "utilidad": u,
            "calls": m.get("calls").cloned().unwrap_or(json!({})), "jugadores": players,
            "giro_tarde": if cuenta { gt } else { 0.0 }, "giro_ok": num(&mine, "giro_ok").unwrap_or(0.0),
            "detalle": m.get("detalle").cloned().unwrap_or(Value::Null),
            "tacticas": m.get("tacticas").cloned().unwrap_or(Value::Null),
            "sin_malla": m.get("sin_malla").cloned().unwrap_or(json!(false)),
        }));
    }
    // general
    // tu Premier actual: la última partida de Premier
    let last = partidas.iter().rev().find(|p| p["premier"].as_f64().is_some()).cloned().unwrap_or(json!({}));
    let cur = num(&last, "premier").unwrap_or(0.0) + num(&last, "delta").unwrap_or(0.0);
    let np = partidas.len();
    let avg: Vec<Option<i64>> = my_eq.iter().map(|v| wgmean50(v, np)).collect();
    let zavg: Vec<Option<f64>> = (0..METRICS.len()).map(|i| {
        if let (Some(e), true) = (avg[i], cur > 0.0) { if my_eq[i].len() >= 2 { return Some(((e as f64) / cur).ln() / 0.25); } }
        let v = &my_z[i];
        if v.len() >= 2 { wmean(v, np) } else { None }
    }).collect();
    let mut weak: Vec<usize> = (0..METRICS.len()).filter(|&i| zavg[i].map_or(false, |z| z < -0.42)).collect();
    weak.sort_by(|a, b| zavg[*a].partial_cmp(&zavg[*b]).unwrap());
    let mut strong: Vec<usize> = (0..METRICS.len()).filter(|&i| zavg[i].map_or(false, |z| z > 0.38)).collect();
    strong.sort_by(|a, b| zavg[*b].partial_cmp(&zavg[*a]).unwrap());
    let gtips: Vec<Value> = weak.iter().take(2).map(|&i| json!({"titulo": METRICS[i].1, "texto": advice(METRICS[i].0), "equiv": avg[i]})).collect();
    let gt: f64 = partidas.iter().map(|p| num(p, "giro_tarde").unwrap_or(0.0)).sum();
    let gd: f64 = partidas.iter().filter(|p| p["modo"] != "companeros").map(|p| num(p, "d").unwrap_or(0.0)).sum::<f64>().max(1.0);
    let rate = gt / gd;
    let (gmed, gp75) = mdl.giro();
    let sens = cm360.map(|cm| {
        let base = format!("Juegas a {cm:.0} cm/360. ");
        if rate > gp75 {
            base + &format!("Te cuesta girarte: el {:.0} % de tus muertes son enemigos que aparecen lejos de tu mira y no llegas (lo normal es {:.0} %). Prueba a subirla un 10-15 %.", rate * 100.0, gmed * 100.0)
        } else if rate > gmed * 1.3 {
            base + &format!("El {:.0} % de tus muertes son por no llegar a girarte, algo más que la media ({:.0} %) pero dentro de lo normal. No hace falta cambiarla; si notas que no llegas a los lados, súbela un 5-10 %.", rate * 100.0, gmed * 100.0)
        } else {
            base + &format!("Te giras a tiempo: solo el {:.0} % de tus muertes son por no llegar (media {:.0} %). Está bien así, no la cambies.", rate * 100.0, gmed * 100.0)
        }
    });
    let levels: Vec<(usize, f64)> = partidas.iter().enumerate().filter_map(|(k, p)| p["nivel"].as_f64().map(|x| (k, x.ln()))).collect();
    json!({
        "n_calibracion": mdl.n, "partidas": partidas, "cats": CATS,
        "meta": METRICS.iter().map(|m| json!({"key": m.0, "nombre": m.1, "unidad": m.3, "dec": m.4, "cat": m.5})).collect::<Vec<_>>(),
        "general": {
            "premier": cur, "nivel": wgmean50(&levels, np), "consejos": gtips,
            "fuertes": strong.iter().take(3).map(|&i| json!({"nombre": METRICS[i].1, "equiv": avg[i]})).collect::<Vec<_>>(),
            "sensibilidad": sens,
            "metricas": METRICS.iter().enumerate().map(|(i, m)| json!({"key": m.0, "nombre": m.1, "categoria": m.5, "equiv": avg[i], "veredicto": verdict(zavg[i]),
                "valor": json!(wmean(&my_v[i], np)), "unidad": m.3, "dec": m.4, "n": my_v[i].len()})).collect::<Vec<_>>(),
        }
    })
}
