//! Lo que comparten la aplicación y la versión web: la fila de cada partida para la base común y las partidas repetidas.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

// mismo formato que admin/community.py
const FIELDS: &[(&str, f64, f64)] = &[
    ("premier", 1.0, 0.0), ("team", 1.0, 0.0), ("kills", 1.0, 0.0), ("deaths", 1.0, 0.0), ("assists", 1.0, 0.0),
    ("adr", 10.0, 0.0), ("hs_pct", 10.0, 0.0), ("trade_pct", 10.0, 0.0), ("muertes_tradeadas", 1.0, 0.0), ("trades_hechos", 1.0, 0.0),
    ("primera_kill", 1.0, 0.0), ("primera_muerte", 1.0, 0.0),
    ("cp_mediana", 100.0, 0.0), ("cp_n", 1.0, 0.0), ("cp_buena_pct", 10.0, 0.0), ("aparece_fuera_pct", 10.0, 0.0),
    ("ttd_ms", 1.0, 0.0), ("ttd_n", 1.0, 0.0), ("reaccion_ms", 1.0, 0.0), ("reaccion_n", 1.0, 0.0),
    ("precision_pct", 10.0, 0.0), ("precision_n", 1.0, 0.0), ("primer_disparo_pct", 10.0, 0.0), ("primer_disparo_n", 1.0, 0.0),
    ("recoil_pct", 10.0, 0.0), ("recoil_n", 1.0, 0.0), ("strafe_mal_pct", 10.0, 0.0), ("disparos", 1.0, 0.0),
    ("suelo_pct", 10.0, 0.0), ("suelo_contacto_pct", 10.0, 0.0), ("pasos_cerca_por_ronda", 1000.0, 0.0), ("pasos_malos", 1.0, 0.0),
    ("shift_innecesario_ronda", 100.0, 0.0), ("info_ignorada_pct", 10.0, 0.0), ("info_ocasiones", 1.0, 0.0),
    ("espalda_pct", 10.0, 0.0), ("giro_tarde", 1.0, 0.0), ("giro_ok", 1.0, 0.0), ("muertes_corriendo", 1.0, 0.0),
    ("utilidad_valor_ronda", 100.0, 10.0), ("utilidad_tiradas_ronda", 100.0, 0.0), ("utilidad_perdida_ronda", 1.0, 0.0),
    ("flash_enemigos_s", 10.0, 0.0), ("flash_equipo_s", 10.0, 0.0), ("dmg_he", 1.0, 0.0), ("dmg_molotov", 1.0, 0.0),
    // esquema 2
    ("angulos_pct", 10.0, 0.0), ("angulos_n", 1.0, 0.0),
    // esquema 3: duelos cara a cara
    ("duelos_n", 1.0, 0.0), ("duelos_pct", 10.0, 0.0), ("duelos_rival_premier", 1.0, 0.0),
];

/// hábitos de ataque de cada equipo: [premier medio, rondas de T, plantas A, plantas B]
pub fn habitos(m: &Value) -> Vec<(u16, u8, u8, u8)> {
    let h = &m["tacticas"]["habitos"];
    let me = m["me"].as_str().unwrap_or("");
    let my_team = m["players"].get(me).and_then(|p| p["team"].as_i64());
    let mut out = vec![];
    for (k, own) in [("yo", true), ("rival", false)] {
        let Some(v) = h[k].as_array() else { continue };
        let pr: Vec<f64> = m["players"].as_object().map(|o| o.values().filter(|p| (p["team"].as_i64() == my_team) == own)
            .filter_map(|p| p["premier"].as_f64()).filter(|x| *x > 0.0).collect()).unwrap_or_default();
        let avg = if pr.is_empty() { 0.0 } else { pr.iter().sum::<f64>() / pr.len() as f64 };
        let g = |i: usize| v.get(i).and_then(|x| x.as_u64()).unwrap_or(0).min(255) as u8;
        out.push((avg.round().min(65534.0) as u16, g(0), g(1), g(2)));
    }
    out
}

pub fn pack(players: &[&Value], hab: &[(u16, u8, u8, u8)]) -> Vec<u8> {
    let n = players.len();
    let mut raw = vec![3u8, n as u8];
    for (f, sc, off) in FIELDS {
        for p in players {
            let v = p.get(*f).and_then(|x| x.as_f64());
            let q: u16 = match v {
                Some(x) if !x.is_nan() => ((x + off) * sc).round().clamp(0.0, 65534.0) as u16,
                _ => 65535,
            };
            raw.extend_from_slice(&q.to_le_bytes());
        }
    }
    raw.push(hab.len() as u8);
    for (p, t, a, b) in hab { raw.extend_from_slice(&p.to_le_bytes()); raw.extend_from_slice(&[*t, *a, *b]); }
    miniz_oxide::deflate::compress_to_vec_zlib(&raw, 9)
}

pub fn sha(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn iso(ts: i64) -> String {
    let (days, secs) = (ts.div_euclid(86400), ts.rem_euclid(86400));
    // días desde 1970 -> fecha civil (algoritmo de H. Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00", secs / 3600, secs / 60 % 60, secs % 60)
}

/// Código de cada jugador (mismo orden que `pack`) para juntar sus partidas sin saber quién es. 16 bytes por jugador.
/// Como hay pocos SteamID, una huella sola se podría adivinar probándolos todos: por eso la base NO guarda esto, sino el
/// resultado de pasarlo por una clave secreta que solo existe en la base (ver `seudonimiza` en admin/supabase.sql).
fn seudonimos(m: &Value) -> String {
    m["players"].as_object().map(|o| o.keys().map(|sid| sha(&format!("cs2coach-jugador:{sid}"))[..32].to_string()).collect()).unwrap_or_default()
}

/// fila de la partida para la tabla `partidas`, sin nombres ni SteamID
pub fn fila(m: &Value) -> Option<Value> {
    let hex = |b: &[u8]| format!("\\x{}", b.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let key = m["demo"].as_str().unwrap_or("").replace(".dem", "");
    // demo suelta: el nombre del archivo no identifica la partida (dos personas pueden usar el mismo), se usa su contenido
    let mid = if key.starts_with("match730_") { key.split('_').nth(1)?.to_string() } else { huella(m) };
    let ps: Vec<&Value> = m["players"].as_object()?.values().collect();
    let mut row = json!({
        "partida": sha(&format!("cs2coach-partida:{mid}")),
        "subido_por": sha(&format!("cs2coach-usuario:{}", m["me"].as_str().unwrap_or(""))),
        "mapa": m["map"].as_str().unwrap_or("").chars().take(40).collect::<String>(),
        "fecha": iso(m["fecha"].as_i64().unwrap_or(0)),
        "rondas": m["rounds"], "version": "s3",
        "datos": hex(&pack(&ps, &habitos(m))),
        "jugadores": format!("\\x{}", seudonimos(m)),
    });
    // economía por ronda, defensa CT y resumen de movimiento (JSON comprimido). La base admite 12000 bytes: si una partida
    // larguísima no cabe, va sin el resumen de movimiento
    if m["rc"].is_object() {
        let mut rc = m["rc"].clone();
        let z = |rc: &Value| miniz_oxide::deflate::compress_to_vec_zlib(&serde_json::to_vec(rc).unwrap_or_default(), 9);
        let mut b = z(&rc);
        if b.len() > 12000 { rc.as_object_mut()?.remove("mv"); b = z(&rc); }
        if b.len() <= 12000 { row["detalle_rondas"] = json!(hex(&b)); }
    }
    Some(row)
}

/// identifica una partida por su contenido (mapa, rondas y marcador de los jugadores), venga de donde venga la demo
pub fn huella(m: &Value) -> String {
    let n = |p: &Value, k: &str| p[k].as_f64().unwrap_or(0.0).round() as i64;
    let mut js: Vec<String> = m["players"].as_object().map(|o| o.values()
        .map(|p| format!("{}/{}/{}/{}", n(p, "kills"), n(p, "deaths"), n(p, "assists"), n(p, "adr"))).collect()).unwrap_or_default();
    js.sort();
    format!("{}:{}:{}", m["map"].as_str().unwrap_or(""), m["rounds"], js.join(","))
}

/// la misma partida puede estar dos veces (demo suelta y descarga de Valve): se queda la de Valve, que trae la fecha buena
pub fn sin_repetidas(ms: Vec<Value>) -> Vec<Value> {
    let valve = |m: &Value| m["demo"].as_str().is_some_and(|d| d.starts_with("match730_"));
    let mut vistas: std::collections::HashSet<String> = ms.iter().filter(|m| valve(m)).map(huella).collect();
    ms.into_iter().filter(|m| valve(m) || vistas.insert(huella(m))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn partida(demo: &str, kills: f64) -> Value {
        json!({"demo": demo, "map": "de_cache", "rounds": 21, "players": {
            "1": {"kills": kills, "deaths": 16.0, "assists": 2.0, "adr": 48.05}, "2": {"kills": 22.0, "deaths": 13.0, "assists": 4.0, "adr": 122.2}}})
    }
    fn demos(ms: Vec<Value>) -> Vec<String> {
        sin_repetidas(ms).iter().map(|m| m["demo"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn la_fila_no_lleva_steamid_ni_nombres() {
        let mut m = partida("match730_1_2_3.dem", 6.0);
        m["me"] = json!("1");
        m["players"] = json!({"76561190000000001": {"name": "Pepe", "kills": 1.0}, "76561190000000002": {"name": "Ana", "kills": 2.0}});
        let f = fila(&m).unwrap();
        let t = f.to_string();
        assert!(!t.contains("7656119") && !t.contains("Pepe") && !t.contains("Ana"));
        let j = f["jugadores"].as_str().unwrap();
        assert_eq!(j.len(), 2 + 2 * 32);
        assert!(j.starts_with("\\x") && j[2..34] != j[34..66]);
    }

    #[test]
    fn si_el_resumen_no_cabe_se_manda_lo_demas() {
        let mut m = partida("match730_1_2_3.dem", 6.0);
        let lee = |f: &Value| -> Value {
            let h = &f["detalle_rondas"].as_str().unwrap()[2..];
            let b: Vec<u8> = (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect();
            serde_json::from_slice(&miniz_oxide::inflate::decompress_to_vec_zlib(&b).unwrap()).unwrap()
        };
        m["rc"] = json!({"r": [[2, 800, 800, 0, 0]], "mv": {"t": ["2##$"]}});
        assert_eq!(lee(&fila(&m).unwrap()), m["rc"]);
        m["rc"]["mv"] = json!((0..2000).map(|i| sha(&i.to_string())).collect::<Vec<_>>());
        assert_eq!(lee(&fila(&m).unwrap()), json!({"r": [[2, 800, 800, 0, 0]]}));
    }

    #[test]
    fn se_queda_la_de_valve_en_cualquier_orden() {
        let (v, l) = (partida("match730_1_2_3.dem", 6.0), partida("cache_18dic.dem", 6.0));
        assert_eq!(demos(vec![v.clone(), l.clone()]), ["match730_1_2_3.dem"]);
        assert_eq!(demos(vec![l, v]), ["match730_1_2_3.dem"]);
    }

    #[test]
    fn dos_sueltas_iguales_cuentan_una_y_las_distintas_se_conservan() {
        assert_eq!(demos(vec![partida("a_1.dem", 6.0), partida("b_1.dem", 6.0), partida("c_1.dem", 7.0)]), ["a_1.dem", "c_1.dem"]);
    }
}
