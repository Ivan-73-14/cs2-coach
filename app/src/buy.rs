//! Recomendación de compra en directo a partir de Game State Integration (datos oficiales de Valve:
//! tu dinero, lado, ronda, marcador, derrotas seguidas de cada equipo, posición e inventario). Sin leer memoria del juego.
//!
//! Cómo decide:
//! · La decisión se toma con el dinero y el inventario del INICIO del tiempo de compra y no cambia mientras compras.
//! · "Compra completa" = rifle + chaleco con casco + utilidad básica (2 granadas). Si no llega, no se recomienda un rifle
//!   pelado: mejor subfusil/escopeta (según a qué distancia sueles pelear) + chaleco + utilidad.
//! · Force o eco: se estima qué compra el rival (por sus derrotas seguidas y la ronda) y la probabilidad de ganar con cada
//!   opción contra eso. Las probabilidades salen de la base común (partidas reales de tu nivel); mientras haya pocas,
//!   se usan valores de partida razonables y se mezclan con lo aprendido.
use serde_json::{json, Value};

const KEVLAR: i64 = 650;
const KEVLAR_CASCO: i64 = 1000;
const CASCO: i64 = 350;
const KIT: i64 = 400;
/// por debajo de esta distancia mediana de duelo (unidades; ~9 m) se juega "en corto" y compensa la escopeta
const CORTO: f64 = 470.0;

#[derive(Clone)]
struct Item { nombre: &'static str, precio: i64, motivo: &'static str }

/// Contexto que no sale del GSI: calibración de la base común, tu Premier y tus distancias de duelo.
pub struct Ctx<'a> {
    pub cal: &'a Value,
    pub premier: f64,
    /// mediana de distancia de tus duelos [como T, como CT] en tus últimas partidas (de este mapa si hay)
    pub duelos: [Option<f64>; 2],
}

fn nade_priority(map: &str, ct: bool) -> Vec<(&'static str, i64)> {
    // (granada, precio) por orden de prioridad según mapa y lado
    let (smoke, flash, he, molo) = (("Humo", 300), ("Flash", 200), ("HE", 300), if ct { ("Incendiaria", 500) } else { ("Molotov", 400) });
    match (map, ct) {
        ("de_inferno", false) => vec![molo, smoke, flash, flash],
        ("de_inferno", true) => vec![molo, he, flash, smoke],
        ("de_nuke", true) => vec![smoke, molo, flash, he],
        ("de_nuke", false) => vec![smoke, flash, flash, molo],
        ("de_mirage", false) | ("de_dust2", false) | ("de_ancient", false) | ("de_anubis", false) => vec![smoke, flash, molo, flash],
        ("de_overpass", true) | ("de_train", true) => vec![molo, smoke, flash, he],
        (_, true) => vec![smoke, flash, molo, he],
        (_, false) => vec![smoke, flash, molo, flash],
    }
}

fn weapons(p: &Value) -> Vec<(String, String)> {
    p.get("weapons").and_then(|w| w.as_object()).map(|o| o.values().map(|w| (
        w["name"].as_str().unwrap_or("").to_string(), w["type"].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
}

/// tramo de Premier (índice) según los cortes de la calibración
fn tramo(cal: &Value, premier: f64) -> usize {
    let t: Vec<f64> = cal["economia"]["tramos"].as_array().map(|v| v.iter().filter_map(|x| x.as_f64()).collect())
        .unwrap_or_else(|| vec![0.0, 10000.0, 15000.0, 20000.0, 99999.0]);
    (0..t.len().saturating_sub(1)).rev().find(|&j| premier >= t[j]).unwrap_or(0)
}

// clases de compra: 0 = eco, 1 = force/ligera, 2 = completa
const CLASES: [&str; 3] = ["eco", "force", "full"];

/// qué compra probablemente el rival: [eco, force, full]
fn rival_probs(cal: &Value, tr: usize, lado_rival: &str, clave: &str) -> ([f64; 3], f64) {
    // valores de partida (estimación general de CS2 MR12)
    let prior: [f64; 3] = match clave {
        "p1" => [0.70, 0.30, 0.00], // perdieron las pistolas
        "p0" => [0.05, 0.90, 0.05], // ganaron las pistolas: van con subfusiles/pistolas mejoradas
        "s0" => [0.10, 0.15, 0.75], // ganaron la última: suelen tener para comprar
        "s1" => [0.35, 0.30, 0.35],
        "s2" => [0.35, 0.30, 0.35],
        "s3" => [0.25, 0.25, 0.50],
        _ => [0.15, 0.15, 0.70],    // 4+ derrotas: bonus máximo
    };
    let obs = &cal["economia"]["rival"][tr.to_string()][lado_rival][clave];
    let c: Vec<f64> = obs.as_array().map(|v| v.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
    let n: f64 = c.iter().sum();
    if c.len() != 3 || n == 0.0 { return (prior, 0.0); }
    let k = 15.0; // peso del valor de partida (equivale a 15 rondas vistas)
    ([0, 1, 2].map(|i| (c[i] + prior[i] * k) / (n + k)), n)
}

/// probabilidad de ganar la ronda con mi clase de compra contra la suya
fn p_win(cal: &Value, tr: usize, mi_lado: &str, mia: usize, suya: usize) -> f64 {
    const PRIOR: [[f64; 3]; 3] = [[0.50, 0.25, 0.12], [0.75, 0.50, 0.30], [0.88, 0.70, 0.50]];
    let p0 = PRIOR[mia][suya];
    let o = &cal["economia"]["victoria"][tr.to_string()][mi_lado][format!("{}-{}", CLASES[mia], CLASES[suya])];
    let (w, n) = (o[0].as_f64().unwrap_or(0.0), o[1].as_f64().unwrap_or(0.0));
    let k = 20.0;
    (w + p0 * k) / (n + k)
}

/// recomendación para el estado GSI actual. `inicio` = estado del jugador al empezar el tiempo de compra de esta ronda.
pub fn recommend(g: &Value, inicio: &Value, ctx: &Ctx) -> Option<Value> {
    let map = g.get("map")?;
    let player = g.get("player")?;
    // solo cuando eres tú quien juega (no espectando) y en el tiempo de compra
    if player.get("steamid") != g.get("provider").and_then(|p| p.get("steamid")) { return None; }
    if g.get("round").and_then(|r| r["phase"].as_str()) != Some("freezetime") { return None; }
    if map["mode"].as_str().map_or(false, |m| m == "deathmatch" || m == "gungameprogressive") { return None; }
    let ct = player["team"].as_str()? == "CT";
    let lado = if ct { "CT" } else { "T" };
    let lado_rival = if ct { "T" } else { "CT" };
    // decisión con el estado del inicio de la ronda; el inventario actual solo sirve para tachar lo ya comprado
    let ini = if inicio.get("state").is_some() { inicio } else { player };
    let st0 = &ini["state"];
    let money = st0["money"].as_i64()?;
    let armor = st0["armor"].as_i64().unwrap_or(0);
    let helmet = st0["helmet"].as_bool().unwrap_or(false);
    let kit = st0["defusekit"].as_bool().unwrap_or(false);
    let mname = map["name"].as_str().unwrap_or("");
    let rnd = map["round"].as_i64().unwrap_or(0) + 1; // ronda que empieza
    let (us, them) = if ct { (&map["team_ct"], &map["team_t"]) } else { (&map["team_t"], &map["team_ct"]) };
    let (my_score, op_score) = (us["score"].as_i64().unwrap_or(0), them["score"].as_i64().unwrap_or(0));
    let losses = us["consecutive_round_losses"].as_i64().unwrap_or(0);
    let op_losses = them["consecutive_round_losses"].as_i64().unwrap_or(0);
    let half_len = 12;
    let ws = weapons(ini);
    let has_rifle = ws.iter().any(|(_, t)| t == "Rifle" || t == "SniperRifle" || t == "Machine Gun");
    let has_smg = ws.iter().any(|(_, t)| t == "Submachine Gun" || t == "Shotgun");
    let nades: Vec<String> = ws.iter().filter(|(_, t)| t == "Grenade").map(|(n, _)| n.clone()).collect();
    let tr = tramo(ctx.cal, ctx.premier);
    let duelo = ctx.duelos[ct as usize];
    let corto = duelo.is_some_and(|d| d < CORTO);

    // ---- economía de CS2 (MR12) ----
    // · bonus por derrota: 1400 $ +500 por derrota seguida, máx. 3400 $; ganar baja la racha un escalón.
    // · ganar: 3250 $ (3500 $ por bomba); plantar y perder: +800 $ a los T. Kills: subfusil 600 $, escopeta 900 $, rifle 300 $.
    let pistol = rnd == 1 || rnd == half_len + 1;
    let segunda = rnd == 2 || rnd == half_len + 2;
    let last_of_half = rnd == half_len || rnd == 2 * half_len;
    let match_point = my_score == half_len || op_score == half_len;
    let racha = if segunda { losses.max(1) } else { losses };
    let next_bonus = (1400 + 500 * racha.min(4)).min(3400);
    let rifle_p = if ct { 2900 } else { 2700 };
    let blindaje = if armor >= 70 && helmet { 0 } else if armor >= 70 { CASCO } else { KEVLAR_CASCO };
    let utilidad_basica = if nades.len() >= 2 { 0 } else { nade_priority(mname, ct).iter().take(2 - nades.len()).map(|x| x.1).sum::<i64>() };
    // completa de verdad: arma + blindaje + utilidad básica (el kit, si llega)
    let full_need = if has_rifle { 0 } else { rifle_p } + blindaje + utilidad_basica;
    // compra ligera: subfusil o escopeta (según tu distancia de duelo) + blindaje + utilidad
    let (smg, smg_p, smg_motivo): (&'static str, i64, &'static str) = match (ct, corto) {
        (true, true) => ("MAG-7", 1300, "juegas en corto: escopeta (900 $ por kill)"),
        (true, false) => ("MP9", 1250, "subfusil: barato y 600 $ por kill"),
        (false, true) => ("Sawed-Off", 1100, "juegas en corto: escopeta (900 $ por kill)"),
        (false, false) => ("MAC-10", 1050, "subfusil: barato y 600 $ por kill"),
    };
    let light_cost = if has_rifle || has_smg { 0 } else { smg_p } + blindaje.min(KEVLAR_CASCO) + utilidad_basica;
    let plant_t = if ct { "" } else { " Si plantáis y perdéis, +800 $ cada uno." };

    // qué trae probablemente el rival y nuestras opciones de ganar
    let clave = if segunda { if op_losses >= 1 { "p1".to_string() } else { "p0".to_string() } } else { format!("s{}", op_losses.min(4)) };
    let (pr, nobs) = rival_probs(ctx.cal, tr, lado_rival, &clave);
    let ev = |mia: usize| (0..3).map(|c| pr[c] * p_win(ctx.cal, tr, lado, mia, c)).sum::<f64>();
    let (ev_eco, ev_force, ev_full) = (ev(0), ev(1), ev(2));
    let rival_txt = if pr[2] >= 0.55 { "el rival seguramente compra completa" } else if pr[0] + pr[1] >= 0.6 { "el rival seguramente va corto de dinero" } else { "no está claro qué compra el rival" };
    let fuente = if nobs >= 30.0 { format!(" (visto en {} rondas de tu nivel)", nobs as i64) } else { String::new() };
    // si forzamos y perdemos, ¿llegamos a una completa la ronda siguiente?
    let tras_force = money - light_cost + next_bonus;
    let full_next_si_force = tras_force >= rifle_p + KEVLAR_CASCO + 500;
    let tras_eco = money + next_bonus;

    let (tipo, porque): (&str, String) = if pistol {
        ("PISTOLAS", if ct { "Ronda de pistolas: chaleco y, si sobra, kit.".into() } else { "Ronda de pistolas: chaleco, o pistola mejor y flash para entrar juntos.".into() })
    } else if money >= full_need {
        ("COMPRA COMPLETA", if has_rifle { "Ya tienes arma: completa blindaje y utilidad.".into() } else { "Te llega para rifle, chaleco y utilidad.".into() })
    } else if last_of_half || match_point {
        ("FORCE", format!("{} Subfusil o lo mejor que llegue, con chaleco y utilidad.", if match_point { "Punto de partido: no hay ronda siguiente para la que ahorrar." } else { "Última ronda de la mitad: el dinero no pasa a la siguiente." }))
    } else if segunda && losses == 0 {
        ("ANTI-ECO", format!("Ganasteis las pistolas: {}. {} con chaleco y utilidad, y jugad a distancia.", "ellos vienen con poco", smg))
    } else if money < light_cost.min(1500) {
        ("ECO", format!("No te llega para nada útil: ahorra. La próxima tendrás unos {tras_eco} $.{plant_t}"))
    } else {
        // force (ligera) o eco: probabilidad de ganar ahora y cómo deja la siguiente
        let ganar_force = ev_force;
        let anti = pr[0] + pr[1] >= 0.6;
        if anti || ganar_force >= 0.42 || (ganar_force >= 0.30 && full_next_si_force) {
            ("FORCE", format!("{}{}: con {} ganáis ~{:.0} % de estas rondas{}. {}",
                rival_txt[..1].to_uppercase() + &rival_txt[1..], fuente, smg, ganar_force * 100.0,
                if anti { "" } else { "" },
                if full_next_si_force { format!("Aunque perdáis, la próxima tendrás {tras_force} $: llegas a completa.") }
                else { "Si se pierde, tocará eco la siguiente.".to_string() }))
        } else {
            ("ECO", format!("{}{}: forzando ganaríais solo ~{:.0} %. Ahorra y la próxima tendrás {} $ para comprar completa todos juntos.{plant_t}",
                rival_txt[..1].to_uppercase() + &rival_txt[1..], fuente, ganar_force * 100.0, tras_eco))
        }
    };

    // ---- lista de la compra (desde el estado del inicio de la ronda) ----
    let mut left = money;
    let mut items: Vec<Item> = vec![];
    let add = |items: &mut Vec<Item>, it: Item, left: &mut i64| { if it.precio <= *left { *left -= it.precio; items.push(it); true } else { false } };
    let armor_item = |left: i64| -> Option<Item> {
        match (armor >= 70, helmet) {
            (true, true) => None,
            (true, false) => if left >= CASCO { Some(Item { nombre: "Casco", precio: CASCO, motivo: "te falta el casco" }) } else { None },
            (false, true) => Some(Item { nombre: "Chaleco", precio: KEVLAR, motivo: "rellenar el chaleco (ya tienes casco)" }),
            (false, false) => if left >= KEVLAR_CASCO { Some(Item { nombre: "Chaleco + casco", precio: KEVLAR_CASCO, motivo: "imprescindible" }) }
                              else { Some(Item { nombre: "Chaleco", precio: KEVLAR, motivo: "imprescindible" }) },
        }
    };
    let granadas = |items: &mut Vec<Item>, left: &mut i64, max: usize| {
        let en_lista = |items: &Vec<Item>, n: &str| items.iter().filter(|i| i.nombre == n).count();
        let mut have = nades.len() + items.iter().filter(|i| i.motivo == "utilidad").count();
        let mut flashes = nades.iter().filter(|n| n.contains("flash")).count() + en_lista(items, "Flash");
        for (n, p) in nade_priority(mname, ct) {
            if have >= max { break; }
            let owned = match n { "Humo" => nades.iter().any(|x| x.contains("smoke")) || en_lista(items, "Humo") > 0,
                "HE" => nades.iter().any(|x| x.contains("hegrenade")) || en_lista(items, "HE") > 0,
                "Molotov" | "Incendiaria" => nades.iter().any(|x| x.contains("molotov") || x.contains("incgrenade")) || en_lista(items, n) > 0,
                _ => flashes >= 2 || (flashes >= 1 && n == "Flash" && nade_priority(mname, ct).iter().filter(|x| x.0 == "Flash").count() < 2) };
            if owned { continue; }
            if p <= *left { *left -= p; items.push(Item { nombre: n, precio: p, motivo: "utilidad" }); have += 1; if n == "Flash" { flashes += 1; } }
        }
    };
    match tipo {
        "PISTOLAS" => {
            if ct {
                if armor < 70 { add(&mut items, Item { nombre: "Chaleco", precio: KEVLAR, motivo: "imprescindible" }, &mut left); }
                add(&mut items, Item { nombre: "Kit de desactivación", precio: KIT, motivo: "si te sobra" }, &mut left);
            } else {
                if armor < 70 { add(&mut items, Item { nombre: "Chaleco", precio: KEVLAR, motivo: "aguantas un disparo más" }, &mut left); }
                add(&mut items, Item { nombre: "Flash", precio: 200, motivo: "para entrar" }, &mut left);
            }
        }
        "COMPRA COMPLETA" => {
            if !has_rifle {
                let r = if ct { Item { nombre: "M4A1-S / M4A4", precio: 2900, motivo: "rifle" } } else { Item { nombre: "AK-47", precio: 2700, motivo: "rifle" } };
                add(&mut items, r, &mut left);
            }
            if let Some(a) = armor_item(left) { add(&mut items, a, &mut left); }
            granadas(&mut items, &mut left, 2);           // utilidad básica antes que el kit
            if ct && !kit { add(&mut items, Item { nombre: "Kit de desactivación", precio: KIT, motivo: "para defusar a tiempo" }, &mut left); }
            granadas(&mut items, &mut left, 4);
        }
        "ANTI-ECO" | "FORCE" => {
            // primero se asegura el arma: el blindaje se ajusta a lo que quede (sin casco si no llega)
            let reserva_arma = if has_rifle || has_smg { 0 } else { smg_p };
            if let Some(a) = armor_item(left - reserva_arma) { add(&mut items, a, &mut left); }
            if !has_rifle && !has_smg {
                // con dinero de sobra y el rival en completa, un rifle barato aguanta mejor a distancia
                let barato = if ct { ("FAMAS", 2050) } else { ("Galil AR", 1800) };
                if tipo == "FORCE" && pr[2] >= 0.55 && !corto && left >= barato.1 + utilidad_basica {
                    add(&mut items, Item { nombre: barato.0, precio: barato.1, motivo: "rifle barato: el rival va con rifles" }, &mut left);
                } else if !add(&mut items, Item { nombre: smg, precio: smg_p, motivo: smg_motivo }, &mut left) {
                    add(&mut items, Item { nombre: "Desert Eagle", precio: 700, motivo: "lo que llega" }, &mut left);
                }
            }
            granadas(&mut items, &mut left, 4);
        }
        _ => {}
    }

    // tachar lo que ya has comprado en esta ronda
    let now_ws = weapons(player);
    let now_st = &player["state"];
    let ya = |it: &Item| -> bool {
        let tiene = |pat: &str| now_ws.iter().filter(|(n, _)| n.contains(pat)).count();
        match it.nombre {
            "Chaleco" => now_st["armor"].as_i64().unwrap_or(0) >= 90,
            "Casco" => now_st["helmet"].as_bool().unwrap_or(false),
            "Chaleco + casco" => now_st["helmet"].as_bool().unwrap_or(false) && now_st["armor"].as_i64().unwrap_or(0) >= 90,
            "Kit de desactivación" => now_st["defusekit"].as_bool().unwrap_or(false),
            "M4A1-S / M4A4" => tiene("m4a1") > 0,
            "AK-47" => tiene("ak47") > 0,
            "FAMAS" => tiene("famas") > 0, "Galil AR" => tiene("galilar") > 0,
            "MP9" => tiene("mp9") > 0, "MAC-10" => tiene("mac10") > 0, "MAG-7" => tiene("mag7") > 0, "Sawed-Off" => tiene("sawedoff") > 0,
            "Desert Eagle" => tiene("deagle") > 0,
            "Humo" => tiene("smokegrenade") > nades.iter().filter(|n| n.contains("smoke")).count(),
            "HE" => tiene("hegrenade") > nades.iter().filter(|n| n.contains("hegrenade")).count(),
            "Molotov" | "Incendiaria" => tiene("molotov") + tiene("incgrenade") > nades.iter().filter(|n| n.contains("molotov") || n.contains("incgrenade")).count(),
            _ => false,
        }
    };
    let mut flash_ya = now_ws.iter().filter(|(n, _)| n.contains("flashbang")).count().saturating_sub(nades.iter().filter(|n| n.contains("flash")).count());
    let pendientes: Vec<&Item> = items.iter().filter(|it| {
        if it.nombre == "Flash" { if flash_ya > 0 { flash_ya -= 1; return false; } return true; }
        !ya(it)
    }).collect();
    let dinero_ahora = now_st["money"].as_i64().unwrap_or(money);
    let coste_pend: i64 = pendientes.iter().map(|i| i.precio).sum();

    let color = match tipo { "COMPRA COMPLETA" | "ANTI-ECO" => "full", "FORCE" => "force", "ECO" => "eco", _ => "pistol" };
    Some(json!({
        "tipo": tipo, "color": color, "porque": porque, "dinero": dinero_ahora, "sobra": (dinero_ahora - coste_pend).max(0),
        "llevas": {"chaleco": now_st["armor"], "casco": now_st["helmet"], "kit": now_st["defusekit"], "rifle": has_rifle, "smg": has_smg,
                   "granadas": now_ws.iter().filter(|(_, t)| t == "Grenade").map(|(n, _)| n.clone()).collect::<Vec<_>>()},
        "lado": lado, "ronda": rnd, "marcador": [my_score, op_score], "mapa": mname,
        "rival": {"eco": (pr[0] * 100.0).round(), "force": (pr[1] * 100.0).round(), "full": (pr[2] * 100.0).round(), "rondas_vistas": nobs},
        "ganar": {"eco": (ev_eco * 100.0).round(), "force": (ev_force * 100.0).round(), "full": (ev_full * 100.0).round()},
        "items": pendientes.iter().map(|i| json!({"nombre": i.nombre, "precio": i.precio, "motivo": i.motivo})).collect::<Vec<_>>(),
        "plan": items.iter().map(|i| json!({"nombre": i.nombre, "precio": i.precio})).collect::<Vec<_>>(),
    }))
}

/// Defensa por spawn (CT): dónde van desde tu punto de salida los jugadores de tu nivel y qué les funciona.
/// `pos` = posición GSI "x, y, z". Devuelve None si no hay datos suficientes.
#[allow(dead_code)]
pub fn defensa(cal: &Value, premier: f64, mapa: &str, pos: &str) -> Option<Value> {
    let p: Vec<f64> = pos.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    if p.len() < 2 { return None; }
    let tr = tramo(cal, premier);
    let m = &cal["defensa"][mapa];
    // tu tramo; si no hay datos, el conjunto de todos los tramos ("todos")
    let filas = m[tr.to_string()].as_array().filter(|v| !v.is_empty()).or_else(|| m["todos"].as_array())?;
    // spawn más cercano (coordenadas guardadas en /8)
    let d = |f: &Value| ((f[0].as_f64().unwrap_or(0.0) * 8.0 - p[0]).powi(2) + (f[1].as_f64().unwrap_or(0.0) * 8.0 - p[1]).powi(2)).sqrt();
    let best = filas.iter().min_by(|a, b| d(a).total_cmp(&d(b)))?;
    if d(best) > 64.0 { return None; }
    let (sx, sy) = (best[0].as_i64()?, best[1].as_i64()?);
    let mut zonas: Vec<(String, f64, f64, f64)> = filas.iter().filter(|f| f[0].as_i64() == Some(sx) && f[1].as_i64() == Some(sy))
        .filter_map(|f| Some((f[2].as_str()?.to_string(), f[3].as_f64()?, f[4].as_f64()?, f[5].as_f64()?))).collect();
    let total: f64 = zonas.iter().map(|z| z.1).sum();
    if total < 8.0 { return None; }
    zonas.sort_by(|a, b| b.1.total_cmp(&a.1));
    let comun = zonas[0].clone();
    // la que mejor funciona entre las que tienen al menos 5 rondas: ganadas (suavizado hacia el 50 %) y sobrevivir
    let score = |z: &(String, f64, f64, f64)| (z.3 + 2.5) / (z.1 + 5.0) * 0.7 + (z.2 + 2.5) / (z.1 + 5.0) * 0.3;
    let mejor = zonas.iter().filter(|z| z.1 >= 5.0 && z.0 != "muerto").max_by(|a, b| score(a).total_cmp(&score(b)))?.clone();
    let pct = |z: &(String, f64, f64, f64)| (z.3 / z.1 * 100.0).round();
    let texto = if mejor.0 == comun.0 {
        format!("Desde este spawn, a tu nivel lo normal es ir a {} y funciona: se ganan el {} % de esas rondas.", comun.0, pct(&comun))
    } else {
        format!("Desde este spawn, a tu nivel la mayoría va a {} (ganan {} %), pero a los que van a {} les va mejor: {} %.", comun.0, pct(&comun), mejor.0, pct(&mejor))
    };
    Some(json!({"texto": texto, "rondas": total, "zonas": zonas.iter().take(4).map(|z| json!({"zona": z.0, "n": z.1, "ganadas": pct(z)})).collect::<Vec<_>>()}))
}
