//! CS2 Coach — entrenador local de CS2. Un solo programa ligero:
//!   · en segundo plano espera a que cierres CS2, baja tus partidas nuevas (boiler-writter, por tu Steam),
//!     las analiza, sube en silencio un resumen anónimo a la base común y descarga la calibración común;
//!   · sirve el panel en http://127.0.0.1:47613 (abrir el programa otra vez = abrir el panel).
#![cfg_attr(windows, windows_subsystem = "windows")]
mod analysis;
mod buy;
#[cfg(windows)]
mod overlay_win;
mod coach;
mod demo;
mod geometry;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PORT: u16 = 47613;
const SUPA: &str = "https://akbiyzfywnhzpsbsyqpd.supabase.co";
const KEY: &str = "sb_publishable_H8PJyk5InHU4Y1pGxTlSuw_Pzt7e5vP";
const TEMPLATE: &str = include_str!("../assets/panel.html");
const ICON: &[u8] = include_bytes!("../assets/icon.png");
const COMPRA: &str = include_str!("../assets/compra.html");
#[cfg(not(windows))]
const BRILLO_PY: &str = include_str!("../assets/brillo.py");

// estado en directo de CS2 (Game State Integration) y ventanita de compra
static GSI: Mutex<Option<Value>> = Mutex::new(None);
static GSI_T: Mutex<u64> = Mutex::new(0);

/// último estado de CS2 si es reciente (CS2 manda latido cada 15 s)
fn gsi_now() -> Option<Value> {
    if now().saturating_sub(*GSI_T.lock().unwrap()) > 20 { return None; }
    GSI.lock().unwrap().clone()
}

#[cfg(windows)]
fn overlay_src() -> Option<Value> {
    let b = brillo();
    if b.get("rects").is_none() { None } else { Some(b) }
}
static OVERLAY: Mutex<Option<u64>> = Mutex::new(None); // momento en que se abrió / último sondeo
static BUYCTX: Mutex<Option<(Value, f64, Value)>> = Mutex::new(None); // calibración, tu Premier y tus partidas (duelos)
/// estado del jugador al empezar el tiempo de compra de la ronda actual: (mapa-ronda, jugador)
static RINI: Mutex<Option<(String, Value)>> = Mutex::new(None);

fn buy_rec(g: &Value) -> Option<Value> {
    let mut c = BUYCTX.lock().unwrap();
    if c.is_none() {
        let cal: Value = std::fs::read(data_dir().join("calibracion.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({}));
        let ms = load_matches();
        let pr = ms.iter().rev().find_map(|m| {
            let me = m["me"].as_str()?;
            if coach::modo(m, me) != "premier" { return None; }
            let p = &m["players"][me];
            Some(p["premier"].as_f64()? + p.get("premier_delta").and_then(|x| x.as_f64()).unwrap_or(0.0))
        }).unwrap_or(0.0);
        // tus distancias de duelo de las últimas 15 partidas: [(mapa, T, CT)]
        let du: Vec<Value> = ms.iter().rev().take(15).filter_map(|m| {
            let me = m["me"].as_str()?;
            let p = &m["players"][me];
            Some(json!([m["map"], p["duelo_t"], p["duelo_ct"]]))
        }).collect();
        *c = Some((cal, pr, json!(du)));
    }
    let (cal, pr, du) = c.as_ref().unwrap();
    let mapa = g["map"]["name"].as_str().unwrap_or("");
    let med = |lado: usize| -> Option<f64> {
        let todas: Vec<&Value> = du.as_array()?.iter().collect();
        let del_mapa: Vec<f64> = todas.iter().filter(|x| x[0] == mapa).filter_map(|x| x[lado + 1].as_f64()).collect();
        let mut v: Vec<f64> = if del_mapa.len() >= 3 { del_mapa } else { todas.iter().filter_map(|x| x[lado + 1].as_f64()).collect() };
        if v.len() < 3 { return None; }
        v.sort_by(|a, b| a.total_cmp(b));
        Some(v[v.len() / 2])
    };
    let key = format!("{}-{}", mapa, g["map"]["round"]);
    let ini = RINI.lock().unwrap().as_ref().filter(|(k, _)| *k == key).map(|(_, v)| v.clone()).unwrap_or(json!({}));
    let ctx = buy::Ctx { cal, premier: *pr, duelos: [med(0), med(1)] };
    // (la defensa por spawn, buy::defensa, queda aparcada hasta tener datos de nivel alto)
    buy::recommend(g, &ini, &ctx)
}

const GSI_CFG: &str = "\"CS2 Coach\"
{
 \"uri\" \"http://127.0.0.1:47613/gsi\"
 \"timeout\" \"1.0\"
 \"buffer\" \"0.1\"
 \"throttle\" \"0.25\"
 \"heartbeat\" \"15.0\"
 \"data\"
 {
  \"provider\" \"1\"
  \"map\" \"1\"
  \"round\" \"1\"
  \"player_id\" \"1\"
  \"player_state\" \"1\"
  \"player_weapons\" \"1\"
  \"player_position\" \"1\"
 }
}
";

/// carpetas cfg de CS2 en todas las bibliotecas de Steam
fn cs2_cfg_dirs() -> Vec<PathBuf> {
    let Some(sd) = steam_dir() else { return vec![] };
    let mut libs = vec![sd.clone()];
    if let Ok(v) = std::fs::read_to_string(sd.join("steamapps/libraryfolders.vdf")) {
        for l in v.lines() {
            let t = l.trim();
            if t.starts_with("\"path\"") {
                if let Some(p) = t.split('"').nth(3) { libs.push(PathBuf::from(p.replace("\\\\", "\\"))); }
            }
        }
    }
    libs.into_iter().map(|l| l.join("steamapps/common/Counter-Strike Global Offensive/game/csgo/cfg")).filter(|p| p.exists()).collect()
}

fn gsi_install(on: bool) {
    for d in cs2_cfg_dirs() {
        let f = d.join("gamestate_integration_cs2coach.cfg");
        if on { let _ = std::fs::write(&f, GSI_CFG); } else { let _ = std::fs::remove_file(&f); }
    }
}


// menú de compra abierto (tecla B en CS2) y fin del tiempo de espera de la ronda
static MENU: Mutex<bool> = Mutex::new(false);
static LIVE_T: Mutex<u64> = Mutex::new(0);
const BUYTIME: u64 = 20; // segundos de compra tras el tiempo de espera (mp_buytime de competitivo)

fn phase(g: &Value) -> &str { g.get("round").and_then(|r| r["phase"].as_str()).unwrap_or("") }

fn on_gsi(g: Value) {
    let prev = GSI.lock().unwrap().as_ref().map(|p| phase(p).to_string()).unwrap_or_default();
    let ph = phase(&g).to_string();
    if ph == "freezetime" {
        // primer mensaje del tiempo de compra de esta ronda: se guarda tu estado para decidir con él
        let key = format!("{}-{}", g["map"]["name"].as_str().unwrap_or(""), g["map"]["round"]);
        let mut ri = RINI.lock().unwrap();
        let mio = g["player"].get("steamid") == g.get("provider").and_then(|p| p.get("steamid"));
        if mio && ri.as_ref().map_or(true, |(k, _)| *k != key) { *ri = Some((key, g["player"].clone())); }
        drop(ri);
        let _ = std::fs::write(data_dir().join("gsi_ultimo.json"), serde_json::to_vec_pretty(&g).unwrap_or_default());
    }
    if prev == "freezetime" && ph == "live" { *LIVE_T.lock().unwrap() = now(); }
    if ph != prev && (ph == "over" || ph == "freezetime") { *MENU.lock().unwrap() = false; }
    *GSI.lock().unwrap() = Some(g);
    *GSI_T.lock().unwrap() = now();
}

/// recomendación si se puede comprar ahora mismo (tiempo de espera o primeros 20 s de la ronda)
fn buy_now() -> Option<Value> {
    if !cfg()["compra"].as_bool().unwrap_or(false) { return None; }
    let mut g = gsi_now()?;
    let ph = phase(&g).to_string();
    let ok = ph == "freezetime" || (ph == "live" && now().saturating_sub(*LIVE_T.lock().unwrap()) <= BUYTIME);
    if !ok { return None; }
    g["round"]["phase"] = json!("freezetime");
    buy_rec(&g)
}

/// Casillas del menú de compra de CS2 a 1920×1080 (medidas sobre una captura real):
/// columnas Equipo, Pistolas, Gama media, Rifles, Granadas; 5 filas.
const COLS: [(i32, i32); 5] = [(266, 408), (438, 578), (609, 788), (818, 1015), (1046, 1187)];
fn slot(c: usize, r: i32) -> [i32; 4] { [COLS[c].0, 270 + 100 * r, COLS[c].1, 358 + 100 * r] }

fn slots_for(nombre: &str, ct: bool) -> Vec<(usize, i32)> {
    match nombre {
        "Chaleco" => vec![(0, 0)],
        "Chaleco + casco" | "Casco" => vec![(0, 1)],
        "Kit de desactivación" => vec![(0, 3)],
        "Flash" => vec![(4, 0)],
        "Humo" => vec![(4, 1)],
        "HE" => vec![(4, 2)],
        "Incendiaria" | "Molotov" => vec![(4, 3)],
        "M4A1-S / M4A4" => vec![(3, 2), (3, 3)],
        "AK-47" => vec![(3, 2)],
        "FAMAS" | "Galil AR" => vec![(3, 1)],
        "MP9" | "MAC-10" => vec![(2, 0)],
        "Desert Eagle" => vec![(1, 4)],
        _ => { let _ = ct; vec![] }
    }
}

/// lo que hay que iluminar en el menú de compra (coordenadas de 1920×1080)
fn brillo() -> Value {
    if !*MENU.lock().unwrap() { return json!({}); }
    let Some(r) = buy_now() else { return json!({}) };
    let ct = r["lado"] == "CT";
    let mut rects = vec![];
    for (i, it) in r["items"].as_array().cloned().unwrap_or_default().iter().enumerate() {
        for (c, row) in slots_for(it["nombre"].as_str().unwrap_or(""), ct) {
            let q = slot(c, row);
            if !rects.iter().any(|x: &Value| x[0] == q[0] && x[1] == q[1]) { rects.push(json!([q[0], q[1], q[2], q[3], i + 1])); }
        }
    }
    json!({"tipo": r["tipo"], "color": r["color"], "porque": r["porque"], "rects": rects})
}

/// tecla en CS2: B abre/cierra el menú de compra, Esc lo cierra
fn on_key(k: &str) {
    let puede = k == "b" && buy_now().is_some();
    {
        let mut m = MENU.lock().unwrap();
        *m = if k == "b" { !*m && puede } else { false };
    }
    #[cfg(not(windows))]
    start_brillo();
}

/// Linux: capa de Wayland transparente (layer-shell) que dibuja los recuadros; sin foco ni clics
#[cfg(not(windows))]
fn start_brillo() {
    static H: Mutex<Option<std::process::Child>> = Mutex::new(None);
    let mut h = H.lock().unwrap();
    if let Some(c) = h.as_mut() { if c.try_wait().map(|x| x.is_none()).unwrap_or(false) { return; } }
    let p = data_dir().join("brillo.py");
    let _ = std::fs::write(&p, BRILLO_PY);
    *h = cmd("python3").arg(&p).arg(PORT.to_string()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
}

/// boiler-writter (MIT, github.com/akiver/boiler-writter) no va dentro del ejecutable: se descarga la primera vez de su
/// release oficial y solo se usa si la huella SHA-256 coincide con la fijada aquí. Así el ejecutable (el que se firma)
/// contiene solo código propio compilado desde el código fuente, y steam_api (de Valve) llega por su vía oficial.
const BOILER_VER: &str = "1.7.0";
#[cfg(windows)]
const BOILER_ZIP: (&str, &str) = ("boiler-writter-win-1.7.0.zip", "eda6ce361215c4c0427332e55811ffd621755b264ae7df0f5385ef5916331141");
#[cfg(not(windows))]
const BOILER_ZIP: (&str, &str) = ("boiler-writter-linux-1.7.0.zip", "f3c85acebb55a8c8eefb1334db4fce2cda397dc50eb8ecdb5664cedbc900f7ff");
#[cfg(windows)]
const BOILER_EXE: &str = "boiler-writter.exe";
#[cfg(not(windows))]
const BOILER_EXE: &str = "boiler-writter";

/// deja boiler-writter listo en data_dir()/boiler (descarga + comprobación + descompresión); true si está listo
fn boiler_listo(dir: &std::path::Path) -> bool {
    let marca = dir.join("version.txt");
    if dir.join(BOILER_EXE).exists() && std::fs::read_to_string(&marca).map(|v| v.trim() == BOILER_VER).unwrap_or(false) { return true; }
    let url = format!("https://github.com/akiver/boiler-writter/releases/download/v{BOILER_VER}/{}", BOILER_ZIP.0);
    let Some(zip) = curl(&["-L", &url], None) else { log("no se pudo descargar boiler-writter"); return false };
    let huella: String = Sha256::digest(&zip).iter().map(|b| format!("{b:02x}")).collect();
    if huella != BOILER_ZIP.1 { log(&format!("boiler-writter descargado con huella distinta ({huella}): no se usa")); return false; }
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(zip)) else { return false };
    for i in 0..z.len() {
        let Ok(mut f) = z.by_index(i) else { return false };
        let Some(nombre) = f.enclosed_name().and_then(|p| p.file_name().map(|n| n.to_owned())) else { continue };
        if f.is_dir() { continue; }
        let mut b = vec![];
        if f.read_to_end(&mut b).is_err() { return false; }
        let p = dir.join(nombre);
        if std::fs::write(&p, b).is_err() { return false; }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755));
        }
    }
    let _ = std::fs::write(&marca, BOILER_VER);
    dir.join(BOILER_EXE).exists()
}

// ---------------- utilidades del sistema ----------------
fn data_dir() -> PathBuf {
    #[cfg(windows)]
    let d = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into())).join("CS2Coach");
    #[cfg(not(windows))]
    let d = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".local/share/cs2-coach");
    let _ = std::fs::create_dir_all(d.join("matches"));
    let _ = std::fs::create_dir_all(d.join("mapas"));
    d
}

fn cmd(prog: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(prog);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // sin ventana de consola
    }
    c.stdin(Stdio::null());
    c
}

fn log(msg: &str) {
    let p = data_dir().join("registro.txt");
    if std::fs::metadata(&p).map(|m| m.len() > 200_000).unwrap_or(false) {
        let _ = std::fs::rename(&p, data_dir().join("registro.old.txt"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} {}", now(), msg);
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn cs2_running() -> bool {
    #[cfg(windows)]
    {
        cmd("tasklist").args(["/FI", "IMAGENAME eq cs2.exe", "/NH"]).output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("cs2.exe")).unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        std::fs::read_dir("/proc").map(|rd| rd.flatten().any(|e| {
            std::fs::read_to_string(e.path().join("comm")).map(|c| c.trim() == "cs2").unwrap_or(false)
        })).unwrap_or(false)
    }
}

fn steam_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let o = cmd("reg").args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"]).output().ok()?;
        let s = String::from_utf8_lossy(&o.stdout).to_string();
        let p = s.lines().find(|l| l.contains("SteamPath"))?.split("REG_SZ").nth(1)?.trim().to_string();
        Some(PathBuf::from(p))
    }
    #[cfg(not(windows))]
    {
        let h = PathBuf::from(std::env::var("HOME").ok()?);
        [h.join(".local/share/Steam"), h.join(".steam/steam")].into_iter().find(|p| p.exists())
    }
}

/// cuenta con la que se inició sesión por última vez en Steam (loginusers.vdf)
fn steam_last_user() -> Option<u64> {
    let v = std::fs::read_to_string(steam_dir()?.join("config/loginusers.vdf")).ok()?;
    let mut cur: Option<u64> = None;
    let mut first = None;
    for l in v.lines() {
        let t = l.trim();
        if let Some(id) = t.strip_prefix('"').and_then(|x| x.strip_suffix('"')).and_then(|x| x.parse::<u64>().ok()).filter(|x| *x > 76561197960265728) {
            cur = Some(id);
            if first.is_none() { first = Some(id); }
        }
        if t.to_lowercase().starts_with("\"mostrecent\"") && t.ends_with("\"1\"") { return cur; }
    }
    first
}

/// sensibilidad de CS2 leída de tu configuración
fn cs2_sens(me: u64) -> Option<f64> {
    let acc = me.checked_sub(76561197960265728)?;
    let f = steam_dir()?.join("userdata").join(acc.to_string()).join("730/local/cfg/cs2_user_convars_0_slot0.vcfg");
    let s = std::fs::read_to_string(f).ok()?;
    let l = s.lines().find(|l| l.trim_start().starts_with("\"sensitivity\""))?;
    l.split('"').nth(3)?.parse().ok()
}

fn open_url(url: &str) {
    #[cfg(windows)]
    {
        if cmd("cmd").args(["/C", "start", "", "msedge", &format!("--app={url}")]).spawn().is_err() {
            let _ = cmd("cmd").args(["/C", "start", "", url]).spawn();
        }
    }
    #[cfg(not(windows))]
    {
        for b in ["brave", "chromium", "google-chrome-stable", "google-chrome", "microsoft-edge-stable"] {
            if cmd(b).arg(format!("--app={url}")).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok() {
                return;
            }
        }
        let _ = cmd("xdg-open").arg(url).spawn();
    }
}

fn notify(title: &str, body: &str) {
    #[cfg(not(windows))]
    {
        let ip = data_dir().join("icon.png");
        let _ = cmd("notify-send").args(["-a", "CS2 Coach", "-i", &ip.to_string_lossy(), title, body]).spawn();
    }
    #[cfg(windows)]
    {
        let _ = (title, body); // en Windows el aviso se ve en el panel
    }
}

// ---------------- red (curl del sistema: viene con Windows 10/11 y Linux) ----------------
fn curl(args: &[&str], body: Option<&[u8]>) -> Option<Vec<u8>> {
    let mut c = cmd("curl");
    c.current_dir(data_dir());
    c.args(["-sS", "--fail", "--max-time", "600"]).args(args).stdout(Stdio::piped()).stderr(Stdio::null());
    if body.is_some() {
        c.stdin(Stdio::piped());
    }
    let mut ch = c.spawn().ok()?;
    if let Some(b) = body {
        ch.stdin.take()?.write_all(b).ok()?;
    }
    let o = ch.wait_with_output().ok()?;
    if o.status.success() { Some(o.stdout) } else { None }
}

// ---------------- actualización automática ----------------
const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(windows)]
const APP_RECURSO: &str = "app-windows";
#[cfg(not(windows))]
const APP_RECURSO: &str = "app-linux";

fn ver_num(v: &str) -> Vec<u64> { v.split('.').map(|x| x.parse().unwrap_or(0)).collect() }

/// si en la nube hay una versión más nueva, la descarga, comprueba su huella y se sustituye a sí mismo
fn check_update() {
    let url = format!("{SUPA}/rest/v1/recursos?select=version&nombre=eq.{APP_RECURSO}");
    let Some(out) = curl(&[&url, "-H", &format!("apikey: {KEY}")], None) else { return };
    let Ok(v) = serde_json::from_slice::<Value>(&out) else { return };
    let Some(tag) = v.get(0).and_then(|x| x["version"].as_str()) else { return };
    let (ver, hash) = tag.split_once(':').unwrap_or((tag, ""));
    if ver_num(ver) <= ver_num(VERSION) || hash.len() != 64 { return; }
    log(&format!("actualizando de {VERSION} a {ver}"));
    let Some(z) = recurso(APP_RECURSO) else { return };
    let Ok(bin) = miniz_oxide::inflate::decompress_to_vec_zlib(&z) else { return };
    let got: String = Sha256::digest(&bin).iter().map(|b| format!("{b:02x}")).collect();
    if got != hash { log("actualización descartada: la huella no coincide"); return; }
    let Ok(exe) = std::env::current_exe() else { return };
    let nuevo = exe.with_extension("nuevo");
    if std::fs::write(&nuevo, &bin).is_err() { return; }
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&nuevo, std::fs::Permissions::from_mode(0o755)); }
    // un ejecutable en marcha se puede renombrar: el viejo se aparta y el nuevo ocupa su sitio
    let viejo = exe.with_extension("viejo");
    let _ = std::fs::remove_file(&viejo);
    if std::fs::rename(&exe, &viejo).is_err() { return; }
    if std::fs::rename(&nuevo, &exe).is_err() { let _ = std::fs::rename(&viejo, &exe); return; }
    log(&format!("actualizado a {ver}; reiniciando"));
    notify("CS2 Coach", &format!("Actualizado a la versión {ver}"));
    #[cfg(windows)]
    { let _ = cmd(&exe.to_string_lossy()).arg("--servicio").spawn(); std::process::exit(0); }
    // Linux: systemd lo vuelve a arrancar (Restart=on-failure)
    #[cfg(not(windows))]
    std::process::exit(75);
}

fn recurso(nombre: &str) -> Option<Vec<u8>> {
    let url = format!("{SUPA}/rest/v1/recursos?select=datos&nombre=eq.{nombre}");
    let out = curl(&[&url, "-H", &format!("apikey: {KEY}")], None)?;
    let v: Value = serde_json::from_slice(&out).ok()?;
    let hx = v.get(0)?.get("datos")?.as_str()?.trim_start_matches("\\x").to_string();
    (0..hx.len()).step_by(2).map(|i| u8::from_str_radix(&hx[i..i + 2], 16).ok()).collect()
}

fn bunzip(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![];
    bzip2::read::MultiBzDecoder::new(data).read_to_end(&mut out).ok()?;
    Some(out)
}

fn mesh_for(map: &str) -> Option<geometry::VisibilityMesh> {
    let safe: String = map.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    // formato compacto (xz, ~mitad de tamaño); si ya había uno viejo descargado (.mesh.bz2) se sigue usando
    let viejo = data_dir().join("mapas").join(format!("{safe}.mesh.bz2"));
    let raw = if viejo.exists() {
        bunzip(&std::fs::read(&viejo).ok()?)?
    } else {
        let p = data_dir().join("mapas").join(format!("{safe}.mesh.xz"));
        if !p.exists() {
            let b = recurso(&format!("malla/{safe}"))?;
            std::fs::write(&p, b).ok()?;
        }
        let mut out = vec![];
        lzma_rs::xz_decompress(&mut std::io::BufReader::new(std::fs::File::open(&p).ok()?), &mut out).ok()?;
        out
    };
    Some(geometry::VisibilityMesh::build(geometry::Mesh::from_bytes(&raw).ok()?))
}

fn calibracion(force: bool) -> Option<Value> {
    let p = data_dir().join("calibracion.json");
    let old = std::fs::metadata(&p).and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(3 * 3600)).unwrap_or(true);
    if force || old {
        if let Some(b) = recurso("calibracion") {
            let _ = std::fs::write(&p, b);
        }
    }
    serde_json::from_slice(&std::fs::read(&p).ok()?).ok()
}

// ---------------- configuración ----------------
fn cfg() -> Value {
    std::fs::read(data_dir().join("config.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({}))
}
fn save_cfg(v: &Value) {
    let _ = std::fs::write(data_dir().join("config.json"), serde_json::to_vec_pretty(v).unwrap());
}

// ---------------- partidas (boiler-writter) ----------------
fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let (mut x, mut s) = (0u64, 0);
    loop {
        let c = *b.get(*i)?;
        *i += 1;
        x |= ((c & 0x7f) as u64) << s;
        s += 7;
        if c < 0x80 { return Some(x); }
        if s > 63 { return None; }
    }
}

/// recorre un mensaje protobuf: (campo, varint o bytes)
fn fields(b: &[u8]) -> Vec<(u64, u64, &[u8])> {
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let Some(key) = varint(b, &mut i) else { break };
        match key & 7 {
            0 => { let Some(v) = varint(b, &mut i) else { break }; out.push((key >> 3, v, &b[0..0])); }
            1 => i += 8,
            2 => {
                let Some(n) = varint(b, &mut i) else { break };
                let e = i + n as usize;
                if e > b.len() { break; }
                out.push((key >> 3, 0, &b[i..e]));
                i = e;
            }
            5 => i += 4,
            _ => break,
        }
    }
    out
}

fn find_url(b: &[u8]) -> Option<String> {
    let s = String::from_utf8_lossy(b);
    let a = s.find("http://replay")?;
    let e = s[a..].find(".dem.bz2")? + a + 8;
    Some(s[a..e].to_string())
}

struct Partida { url: String, nombre: String, fecha: i64 }

fn boiler() -> Option<(u64, Vec<Partida>)> {
    let dir = data_dir().join("boiler");
    let _ = std::fs::create_dir_all(&dir);
    if !boiler_listo(&dir) { return None; }
    let out = dir.join("partidas.dat");
    let _ = std::fs::remove_file(&out);
    let exe = dir.join(BOILER_EXE);
    let o = cmd(&exe.to_string_lossy()).arg("partidas.dat").current_dir(&dir).env("LD_LIBRARY_PATH", &dir)
        .stdout(Stdio::piped()).stderr(Stdio::null()).output().ok()?;
    let txt = String::from_utf8_lossy(&o.stdout);
    let me: u64 = txt.lines().find_map(|l| l.strip_prefix("STEAMID:")).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    if !o.status.success() { log(&format!("boiler-writter terminó con {:?}", o.status.code())); }
    if std::env::var("CS2COACH_DEBUG").is_ok() {
        eprintln!("boiler: código {:?}, salida {:?}, fichero {:?} bytes", o.status.code(), String::from_utf8_lossy(&o.stdout), std::fs::metadata(&out).map(|m| m.len()));
    }
    let blob = std::fs::read(&out).ok()?;
    let _ = std::fs::remove_file(&out);
    let mut ps = vec![];
    for (f, _, sub) in fields(&blob) {
        if f != 4 { continue; } // CMsgGCCStrike15_v2_MatchList.matches
        let Some(url) = find_url(sub) else { continue };
        let fecha = fields(sub).iter().find(|x| x.0 == 2).map(|x| x.1 as i64).unwrap_or(0);
        // http://replay196.valve.net/730/0038..._0423466727.dem.bz2 -> match730_0038..._0423466727_196
        let srv = url.trim_start_matches("http://replay").split('.').next().unwrap_or("0").to_string();
        let file = url.rsplit('/').next().unwrap_or("").trim_end_matches(".dem.bz2").to_string();
        ps.push(Partida { nombre: format!("match730_{file}_{srv}"), url, fecha });
    }
    Some((me, ps))
}

// ---------------- base común (mismo formato que community.py, esquema s1) ----------------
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
fn habitos(m: &Value) -> Vec<(u16, u8, u8, u8)> {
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

fn pack(players: &[&Value], hab: &[(u16, u8, u8, u8)]) -> Vec<u8> {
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

fn sha(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn iso(ts: i64) -> String {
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

fn upload_all() {
    // el jugador puede apagar el envío en Ajustes («Aportar a la base común»)
    if !cfg()["aportar"].as_bool().unwrap_or(true) { return; }
    let sp = data_dir().join("subidas.json");
    let mut done: Vec<String> = std::fs::read(&sp).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    for m in load_matches() {
        let key = m["demo"].as_str().unwrap_or("").replace(".dem", "");
        if key.is_empty() || done.contains(&key) { continue; }
        let Some(mid) = key.split('_').nth(1) else { continue };
        // demo suelta: el nombre del archivo no identifica la partida (dos personas pueden usar el mismo), se usa su contenido
        let mid = if key.starts_with("match730_") { mid.to_string() } else { huella(&m) };
        let ps: Vec<&Value> = m["players"].as_object().map(|o| o.values().collect()).unwrap_or_default();
        if ps.len() < 10 { done.push(key); continue; }
        let row = json!({
            "partida": sha(&format!("cs2coach-partida:{mid}")),
            "subido_por": sha(&format!("cs2coach-usuario:{}", m["me"].as_str().unwrap_or(""))),
            "mapa": m["map"].as_str().unwrap_or("").chars().take(40).collect::<String>(),
            "fecha": iso(m["fecha"].as_i64().unwrap_or(0)),
            "rondas": m["rounds"], "version": "s3",
            "datos": format!("\\x{}", pack(&ps, &habitos(&m)).iter().map(|b| format!("{b:02x}")).collect::<String>()),
        });
        let mut row = row;
        // economía por ronda y defensa CT (JSON comprimido, ~0,7 KB)
        if m["rc"].is_object() {
            let z = miniz_oxide::deflate::compress_to_vec_zlib(&serde_json::to_vec(&m["rc"]).unwrap(), 9);
            if z.len() <= 12000 { row["detalle_rondas"] = json!(format!("\\x{}", z.iter().map(|b| format!("{b:02x}")).collect::<String>())); }
        }
        let url = format!("{SUPA}/rest/v1/partidas");
        let body = serde_json::to_vec(&row).unwrap();
        // 201 = subida; 409 = ya la subió otro (misma partida): las dos cuentan como hechas
        let code = curl(&["-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "-w", "%{http_code}", "-X", "POST", &url, "-H", &format!("apikey: {KEY}"),
            "-H", "Content-Type: application/json", "-H", "Prefer: return=minimal", "--data-binary", "@-"], Some(&body));
        let code = code.map(|c| String::from_utf8_lossy(&c).to_string()).unwrap_or_default();
        if code == "409" {
            // ya la subió otro: solo se apunta que tú también la aportaste (para el contador de personas)
            let ap = serde_json::to_vec(&json!({"partida": row["partida"], "subido_por": row["subido_por"]})).unwrap();
            let _ = curl(&["-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "-X", "POST", &format!("{SUPA}/rest/v1/aportes"), "-H", &format!("apikey: {KEY}"),
                "-H", "Content-Type: application/json", "-H", "Prefer: return=minimal", "--data-binary", "@-"], Some(&ap));
        }
        if code == "201" || code == "409" {
            // recorridos precisos: archivo aparte en el almacén privado (solo se puede subir; si ya está, da error y no pasa nada)
            let tray = data_dir().join("matches").join(format!("{key}.tray"));
            if let Ok(b) = std::fs::read(&tray) {
                let url = format!("{SUPA}/storage/v1/object/trayectorias/{}.tray", row["partida"].as_str().unwrap_or(""));
                let c = curl(&["-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "-w", "%{http_code}", "-X", "POST", &url, "-H", &format!("apikey: {KEY}"),
                    "-H", &format!("Authorization: Bearer {KEY}"), "-H", "Content-Type: application/octet-stream", "--data-binary", "@-"], Some(&b));
                let c = c.map(|c| String::from_utf8_lossy(&c).to_string()).unwrap_or_default();
                if c == "200" || c == "400" || c == "409" { let _ = std::fs::remove_file(&tray); }
            }
            done.push(key);
        }
    }
    let _ = std::fs::write(&sp, serde_json::to_vec(&done).unwrap());
}

// ---------------- ciclo: bajar y analizar ----------------
/// guarda el resumen; el mapa 2D va aparte, comprimido, y solo se conservan los de las últimas 10 partidas
fn save_match(j: &std::path::Path, mut v: Value) {
    // recorridos precisos: binario aparte (se suben a la base común y se borran en local tras subirlos)
    if let Some(hx) = v.get_mut("rc").and_then(|r| r.as_object_mut()).and_then(|o| o.remove("tr")).and_then(|x| x.as_str().map(String::from)) {
        let b: Vec<u8> = (0..hx.len()).step_by(2).filter_map(|i| u8::from_str_radix(&hx[i..i + 2], 16).ok()).collect();
        let _ = std::fs::write(j.with_extension("tray"), b);
    }
    if let Some(m) = v.as_object_mut().and_then(|o| o.remove("mapa2d")) {
        let z = miniz_oxide::deflate::compress_to_vec(&serde_json::to_vec(&m).unwrap(), 9);
        // se guardan todos (antes solo los 10 últimos): tus recorridos no se pierden
        let _ = std::fs::write(j.with_extension("mapa"), z);
    }
    let _ = std::fs::write(j, serde_json::to_vec(&v).unwrap());
}

/// identifica una partida por su contenido (mapa, rondas y marcador de los jugadores), venga de donde venga la demo
fn huella(m: &Value) -> String {
    let n = |p: &Value, k: &str| p[k].as_f64().unwrap_or(0.0).round() as i64;
    let mut js: Vec<String> = m["players"].as_object().map(|o| o.values()
        .map(|p| format!("{}/{}/{}/{}", n(p, "kills"), n(p, "deaths"), n(p, "assists"), n(p, "adr"))).collect()).unwrap_or_default();
    js.sort();
    format!("{}:{}:{}", m["map"].as_str().unwrap_or(""), m["rounds"], js.join(","))
}

/// la misma partida puede estar dos veces (demo suelta y descarga de Valve): se queda la de Valve, que trae la fecha buena
fn sin_repetidas(ms: Vec<Value>) -> Vec<Value> {
    let valve = |m: &Value| m["demo"].as_str().is_some_and(|d| d.starts_with("match730_"));
    let mut vistas: std::collections::HashSet<String> = ms.iter().filter(|m| valve(m)).map(huella).collect();
    ms.into_iter().filter(|m| valve(m) || vistas.insert(huella(m))).collect()
}

fn load_matches() -> Vec<Value> {
    let mut ms: Vec<Value> = std::fs::read_dir(data_dir().join("matches")).map(|rd| rd.flatten()
        .filter(|e| e.path().extension().map_or(false, |x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()).collect()).unwrap_or_default();
    ms.retain(|m: &Value| m["players"].as_object().and_then(|o| o.values().next()).map_or(false, |p| p.get("utilidad").is_some()));
    ms.sort_by_key(|m| m["fecha"].as_i64().unwrap_or(0));
    sin_repetidas(ms)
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

static ULTIMO: Mutex<String> = Mutex::new(String::new());
static BUSCAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// demos sueltas: las que descargas desde CS2 (carpeta replays) y las que pongas en la carpeta "demos" del programa
fn local_demos(me: u64, set: &dyn Fn(&str)) -> usize {
    let mut dirs: Vec<PathBuf> = cs2_cfg_dirs().into_iter().filter_map(|d| d.parent().map(|p| p.join("replays"))).collect();
    dirs.push(data_dir().join("demos"));
    let _ = std::fs::create_dir_all(data_dir().join("demos"));
    let mut files: Vec<(SystemTime, PathBuf)> = dirs.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "dem"))
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p))).collect();
    files.sort();
    files.reverse();
    files.truncate(15);
    let mut n = 0;
    for (t, f) in files {
        let stem: String = f.file_stem().unwrap_or_default().to_string_lossy().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
        if stem.is_empty() { continue; }
        let j = data_dir().join("matches").join(format!("{stem}.json"));
        let bad = data_dir().join("matches").join(format!("{stem}.no"));
        if j.exists() || bad.exists() { continue; }
        let Ok(bytes) = std::fs::read(&f) else { continue };
        let fecha = t.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        set(&format!("Analizando {}…", f.file_name().unwrap_or_default().to_string_lossy()));
        let ex = analysis::Extra { fecha, me, demo_name: format!("{stem}.dem") };
        match analysis::analyze(&bytes, &mesh_for, &ex) {
            Ok(v) => { save_match(&j, v); n += 1; log(&format!("analizada demo local {stem}")); }
            Err(e) => { log(&format!("error analizando {stem}: {e}")); let _ = std::fs::write(&bad, e.as_bytes()); }
        }
    }
    n
}

fn cycle(state: &Arc<Mutex<String>>) {
    let set = |s: &str| *state.lock().unwrap() = s.to_string();
    set("Buscando partidas nuevas…");
    // Valve a veces devuelve la lista vacía si se le pregunta nada más abrir Steam: se reintenta
    let mut got = None;
    for intento in 0..3 {
        if intento > 0 { std::thread::sleep(Duration::from_secs(20)); }
        match boiler() {
            Some((me, ps)) if !ps.is_empty() => { got = Some((me, ps)); break; }
            Some((me, _)) => { log(&format!("Valve devolvió 0 partidas (intento {})", intento + 1)); got = Some((me, vec![])); }
            None => log(&format!("boiler-writter no respondió (¿Steam cerrado?) (intento {})", intento + 1)),
        }
    }
    let (me, ps) = got.unwrap_or((0, vec![]));
    if ps.is_empty() { *ULTIMO.lock().unwrap() = "No se encontraron partidas en tu historial de Valve. ¿Steam está abierto con tu cuenta? Solo se guardan las de Premier, competitivo y compañeros.".into(); }
    else { *ULTIMO.lock().unwrap() = format!("{} partidas encontradas en tu historial de Valve.", ps.len()); }
    log(&format!("{} partidas en el historial de Valve", ps.len()));
    let mut c = cfg();
    let me = if me == 0 { steam_last_user().unwrap_or(0) } else { me };
    if me != 0 && c.get("me").is_none() {
        c["me"] = json!(me.to_string());
        save_cfg(&c);
    }
    let me = c["me"].as_str().and_then(|s| s.parse().ok()).unwrap_or(me);
    let dir = data_dir();
    let mut nuevas = 0;
    for p in ps {
        let j = dir.join("matches").join(format!("{}.json", p.nombre));
        let bad = dir.join("matches").join(format!("{}.no", p.nombre));
        if j.exists() || bad.exists() { continue; }
        set(&format!("Descargando la partida del {}…", fecha_corta(p.fecha)));
        let tmp = dir.join("demo.tmp.bz2");
        let ok = curl(&["-o", "demo.tmp.bz2", &p.url], None).is_some();
        let bytes = if ok { std::fs::read(&tmp).ok().and_then(|b| bunzip(&b)) } else { None };
        let _ = std::fs::remove_file(&tmp);
        let Some(bytes) = bytes else {
            log(&format!("no se pudo bajar {} (caducada o sin conexión)", p.nombre));
            if ok { let _ = std::fs::write(&bad, b""); }
            continue;
        };
        set(&format!("Analizando la partida del {}…", fecha_corta(p.fecha)));
        let ex = analysis::Extra { fecha: p.fecha, me, demo_name: format!("{}.dem", p.nombre) };
        match analysis::analyze(&bytes, &mesh_for, &ex) {
            Ok(v) => {
                save_match(&j, v);
                nuevas += 1;
                log(&format!("analizada {}", p.nombre));
            }
            Err(e) => {
                log(&format!("error analizando {}: {e}", p.nombre));
                let _ = std::fs::write(&bad, e.as_bytes());
            }
        }
    }
    nuevas += local_demos(me, &set);
    set("");
    upload_all();
    calibracion(nuevas > 0);
    *BUYCTX.lock().unwrap() = None;
    let _ = std::fs::remove_file(std::env::current_exe().map(|e| e.with_extension("viejo")).unwrap_or_default());
    check_update();
    if nuevas > 0 {
        notify("CS2 Coach", &format!("{nuevas} partida{} analizada{} — abre CS2 Coach para verla", if nuevas > 1 { "s" } else { "" }, if nuevas > 1 { "s" } else { "" }));
    }
}

fn fecha_corta(ts: i64) -> String {
    let s = iso(ts);
    format!("{}/{}", &s[8..10], &s[5..7])
}

// ---------------- panel ----------------
fn panel_html(state: &str) -> String {
    let c = cfg();
    let me = c["me"].as_str().unwrap_or("").to_string();
    let ms = load_matches();
    let mid = me.parse().unwrap_or(0);
    let dpi = c["dpi"].as_f64();
    let sens = c["sens"].as_f64().or_else(|| cs2_sens(mid));
    let cm = match (dpi, sens) { (Some(d), Some(s)) if d > 0.0 && s > 0.0 => Some(360.0 / (0.022 * s * d) * 2.54), _ => None };
    let mut view = coach::build(&ms, &me, calibracion(false), cm);
    view["nombre"] = ms.last().and_then(|m| m["players"].get(&me)).map(|p| p["name"].clone()).unwrap_or(json!(""));
    view["estado"] = json!(state);
    view["ultimo"] = json!(*ULTIMO.lock().unwrap());
    view["version"] = json!(VERSION);
    view["descarga"] = json!(format!("{SUPA}/storage/v1/object/public/descargas/CS2Coach.exe"));
    view["config"] = json!({"dpi": dpi, "sens": sens, "compra": c["compra"].as_bool().unwrap_or(false), "windows": cfg!(windows), "me": c["me"].as_str().unwrap_or(""),
        "aportar": c["aportar"].as_bool().unwrap_or(true), "bienvenida": c["bienvenida"].as_bool().unwrap_or(false)});
    let data = serde_json::to_string(&view).unwrap().replace("</", "<\\/");
    TEMPLATE.replace("/*__DATA__*/{}", &data)
}

fn serve(l: TcpListener, state: Arc<Mutex<String>>) {
    for s in l.incoming().flatten() {
        let st = state.clone();
        std::thread::spawn(move || handle(s, st));
    }
}

fn handle(mut s: TcpStream, state: Arc<Mutex<String>>) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = vec![0u8; 65536];
    let mut n = s.read(&mut buf).unwrap_or(0);
    // completar el cuerpo si llega en otro paquete
    loop {
        let h = String::from_utf8_lossy(&buf[..n]).to_string();
        let Some(he) = h.find("\r\n\r\n") else { break };
        let cl: usize = h.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|x| x.trim().parse().unwrap_or(0))).unwrap_or(0);
        if n >= he + 4 + cl || n >= buf.len() { break; }
        match s.read(&mut buf[n..]) { Ok(0) | Err(_) => break, Ok(k) => n += k }
    }
    let req = String::from_utf8_lossy(&buf[..n]).to_string();
    let first = req.lines().next().unwrap_or("").to_string();
    // solo peticiones locales del propio panel
    let host_ok = req.lines().any(|l| l.to_lowercase().starts_with("host:") && l.contains(&format!("127.0.0.1:{PORT}")));
    // una web abierta en el navegador podría enviar POST a este puerto: si trae Origin, tiene que ser el propio panel
    // (CS2 manda el GSI sin Origin)
    let origen_ok = req.lines().find(|l| l.to_lowercase().starts_with("origin:"))
        .map_or(true, |l| l[7..].trim() == format!("http://127.0.0.1:{PORT}"));
    let host_ok = host_ok && (!first.starts_with("POST ") || origen_ok);
    let (code, ctype, body): (&str, &str, Vec<u8>) = if !host_ok {
        ("403 Forbidden", "text/plain", vec![])
    } else if first.starts_with("GET / ") {
        let st = state.lock().unwrap().clone();
        ("200 OK", "text/html; charset=utf-8", panel_html(&st).into_bytes())
    } else if let Some(name) = first.strip_prefix("GET /radar/").and_then(|r| r.split(".png").next()) {
        let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let p = data_dir().join("mapas").join(format!("{safe}.png"));
        if !p.exists() {
            if let Some(b) = recurso(&format!("radar/{safe}")) { let _ = std::fs::write(&p, b); }
        }
        match std::fs::read(&p) {
            Ok(b) => ("200 OK", "image/png", b),
            Err(_) => ("404 Not Found", "text/plain", vec![]),
        }
    } else if first.starts_with("POST /gsi ") {
        if let Some(v) = req.split("\r\n\r\n").nth(1).and_then(|b| serde_json::from_str::<Value>(b).ok()) { on_gsi(v); }
        ("200 OK", "text/plain", vec![])
    } else if first.starts_with("GET /mapa/") {
        let name: String = first[10..].split(' ').next().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        match std::fs::read(data_dir().join("matches").join(format!("{name}.mapa"))).ok().and_then(|z| miniz_oxide::inflate::decompress_to_vec(&z).ok()) {
            Some(b) => ("200 OK", "application/json", b),
            None => ("404 Not Found", "application/json", b"null".to_vec()),
        }
    } else if first.starts_with("GET /compra.json") {
        let r = if *MENU.lock().unwrap() { buy_now() } else { None };
        let mut o = OVERLAY.lock().unwrap();
        let body = match r {
            Some(r) => { *o = Some(now()); r }
            None => { *o = None; json!({"cerrar": true}) }
        };
        ("200 OK", "application/json", serde_json::to_vec(&body).unwrap())
    } else if first.starts_with("GET /brillo.json") {
        ("200 OK", "application/json", serde_json::to_vec(&brillo()).unwrap())
    } else if first.starts_with("POST /tecla/") {
        on_key(if first.starts_with("POST /tecla/b ") { "b" } else { "esc" });
        ("200 OK", "text/plain", vec![])
    } else if first.starts_with("GET /compra ") {
        ("200 OK", "text/html; charset=utf-8", COMPRA.as_bytes().to_vec())
    } else if first.starts_with("GET /icon.png") {
        ("200 OK", "image/png", ICON.to_vec())
    } else if first.starts_with("POST /buscar ") {
        if cs2_running() {
            ("200 OK", "text/plain", "CS2 está abierto: Valve no deja consultar tus partidas con el juego abierto. Ciérralo y la última partida se descargará sola en unos segundos.".as_bytes().to_vec())
        } else {
            BUSCAR.store(true, std::sync::atomic::Ordering::SeqCst);
            *ULTIMO.lock().unwrap() = String::new();
            ("200 OK", "text/plain", b"ok".to_vec())
        }
    } else if first.starts_with("GET /abrir ") {
        // lo manda una segunda copia del programa al abrirlo: abrir el panel
        open_url(&format!("http://127.0.0.1:{PORT}/"));
        ("200 OK", "text/plain", b"ok".to_vec())
    } else if first.starts_with("POST /carpeta ") {
        let d = data_dir().join("demos");
        let _ = std::fs::create_dir_all(&d);
        #[cfg(windows)] { let _ = cmd("explorer").arg(&d).spawn(); }
        #[cfg(not(windows))] { let _ = cmd("xdg-open").arg(&d).spawn(); }
        ("200 OK", "text/plain", b"ok".to_vec())
    } else if first.starts_with("POST /desinstalar ") && host_ok {
        desinstalar();
        ("200 OK", "text/plain", b"ok".to_vec())
    } else if first.starts_with("POST /config ") {
        let body = req.split("\r\n\r\n").nth(1).unwrap_or("");
        if let Ok(v) = serde_json::from_str::<Value>(body) {
            let mut c = cfg();
            if let Some(id) = v.get("me").and_then(|x| x.as_str()) {
                let digits: String = id.chars().filter(|c| c.is_ascii_digit()).collect();
                if digits.len() == 17 { c["me"] = json!(digits); } else if id.is_empty() { c.as_object_mut().map(|o| o.remove("me")); }
            }
            for k in ["dpi", "sens", "compra", "aportar", "bienvenida"] {
                if let Some(x) = v.get(k) { c[k] = x.clone(); }
            }
            save_cfg(&c);
            if let Some(on) = v.get("compra").and_then(|x| x.as_bool()) { gsi_install(on); }
        }
        ("200 OK", "text/plain", b"ok".to_vec())
    } else {
        ("404 Not Found", "text/plain", vec![])
    };
    let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(&body);
}

/// Desinstalar: quita la integración con CS2, el arranque automático y el acceso del menú Inicio, y borra la carpeta
/// del programa (en Windows, con un proceso aparte que espera a que este termine).
fn desinstalar() {
    gsi_install(false);
    #[cfg(windows)]
    {
        let _ = cmd("reg").args(["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "CS2Coach", "/f"]).status();
        if let Ok(appdata) = std::env::var("APPDATA") {
            let _ = std::fs::remove_file(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\CS2 Coach.lnk"));
        }
        let dir = data_dir();
        let _ = cmd("cmd").args(["/C", &format!("timeout /t 3 /nobreak >NUL & rmdir /s /q \"{}\"", dir.display())]).spawn();
        std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(500)); std::process::exit(0); });
    }
}

/// Windows: se copia a %LOCALAPPDATA%\CS2Coach, crea el acceso del menú Inicio y el arranque con Windows.
/// Devuelve true si se ha relanzado desde la copia instalada (y esta instancia debe terminar).
#[cfg(windows)]
fn install() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let dest = data_dir().join("CS2Coach.exe");
    let same = std::fs::canonicalize(&exe).ok() == std::fs::canonicalize(&dest).ok();
    if !same {
        let distinto = std::fs::metadata(&dest).map(|m| m.len() != std::fs::metadata(&exe).map(|x| x.len()).unwrap_or(0)).unwrap_or(true);
        // no pisar una versión instalada más nueva (p. ej. ya actualizada sola) con un .exe viejo descargado
        let instalada = cmd(&dest.to_string_lossy()).arg("--version").output().ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let newer = distinto && (instalada.is_empty() || ver_num(&instalada) <= ver_num(VERSION));
        if newer {
            // versión anterior en marcha: cerrarla (Windows bloquea el .exe mientras corre)
            let pid = std::process::id().to_string();
            let _ = cmd("taskkill").args(["/F", "/IM", "CS2Coach.exe", "/FI", &format!("PID ne {pid}")]).status();
            std::thread::sleep(Duration::from_millis(800));
            if std::fs::copy(&exe, &dest).is_err() {
                // plan B: un .exe en uso sí se puede renombrar
                let old = dest.with_extension("old.exe");
                let _ = std::fs::remove_file(&old);
                let _ = std::fs::rename(&dest, &old);
                if std::fs::copy(&exe, &dest).is_err() { return false; }
            }
        }
    }
    let v = format!("\"{}\" --servicio", dest.display());
    let _ = cmd("reg").args(["add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "CS2Coach", "/t", "REG_SZ", "/d", &v, "/f"]).status();
    if let Ok(appdata) = std::env::var("APPDATA") {
        let lnk = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\CS2 Coach.lnk");
        if !lnk.exists() {
            let ps = format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Description='CS2 Coach';$s.Save()",
                lnk.display(), dest.display());
            let _ = cmd("powershell").args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps]).status();
        }
    }
    if !same {
        let _ = cmd(&dest.to_string_lossy()).spawn();
        return true;
    }
    false
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--compra") {
        // prueba: cs2coach --compra '<json de GSI>'
        let g: Value = serde_json::from_str(&args[2]).unwrap_or(json!({}));
        println!("{}", serde_json::to_string(&buy::recommend(&g, &json!({}), &buy::Ctx { cal: &json!({}), premier: 0.0, duelos: [None, None] })).unwrap());
        return;
    }
    if args.get(1).map(|s| s.as_str()) == Some("--actualizar") {
        check_update();
        println!("sin versión nueva (tienes la {VERSION})");
        return;
    }
    if args.get(1).map(|s| s.as_str()) == Some("--version") {
        println!("{VERSION}");
        return;
    }
    if args.get(1).map(|s| s.as_str()) == Some("--preparar-boiler") {
        let dir = data_dir().join("boiler");
        let _ = std::fs::create_dir_all(&dir);
        println!("{}", if boiler_listo(&dir) { "boiler-writter listo" } else { "boiler-writter NO disponible (mira registro.txt)" });
        return;
    }
    if args.get(1).map(|s| s.as_str()) == Some("--boiler") {
        let r = boiler();
        eprintln!("{:?}", r.map(|(m, p)| (m, p.len())));
        return;
    }
    // modo prueba: cs2coach --vista (el modelo del panel en JSON, con tus partidas y la calibración local)
    if args.get(1).map(|s| s.as_str()) == Some("--vista") {
        let me = cfg()["me"].as_str().unwrap_or("").to_string();
        let v = coach::build(&load_matches(), &me, calibracion(false), None);
        println!("{}", serde_json::to_string(&v).unwrap());
        return;
    }
    // modo prueba: cs2coach --analizar DEMO.dem
    if args.get(1).map(|s| s.as_str()) == Some("--analizar") {
        let bytes = std::fs::read(&args[2]).expect("no se puede leer la demo");
        let me = cfg()["me"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
        let name = Path::new(&args[2]).file_name().unwrap().to_string_lossy().to_string();
        let ex = analysis::Extra { fecha: 0, me, demo_name: name };
        let v = analysis::analyze(&bytes, &mesh_for, &ex).expect("error");
        println!("{}", serde_json::to_string(&v).unwrap());
        return;
    }
    let servicio = args.iter().any(|a| a == "--servicio");
    #[cfg(windows)]
    if !servicio && install() {
        return;
    }
    // ¿ya está en marcha? -> solo abrir el panel
    // tras actualizarse, la versión vieja tarda un momento en soltar el puerto
    let mut bound = TcpListener::bind(("127.0.0.1", PORT));
    for _ in 0..20 {
        if bound.is_ok() || !servicio { break; }
        std::thread::sleep(Duration::from_millis(500));
        bound = TcpListener::bind(("127.0.0.1", PORT));
    }
    let l = match bound {
        Ok(l) => l,
        Err(_) => {
            if !servicio {
                if let Ok(mut s) = TcpStream::connect(("127.0.0.1", PORT)) {
                    let _ = write!(s, "GET /abrir HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\n\r\n");
                }
            }
            return;
        }
    };
    let _ = std::fs::write(data_dir().join("icon.png"), ICON);
    let state = Arc::new(Mutex::new(String::new()));
    let st = state.clone();
    std::thread::spawn(move || serve(l, st));
    if cfg()["compra"].as_bool().unwrap_or(false) { gsi_install(true); }
    #[cfg(windows)]
    overlay_win::start(overlay_src, on_key);
    if !servicio {
        open_url(&format!("http://127.0.0.1:{PORT}/"));
    }
    // vigilante: al cerrar CS2 (y al arrancar) busca partidas nuevas
    // y cada 6 h aunque no abras CS2: las demos de Valve caducan en unas semanas y así también llegan las actualizaciones
    const CADA: Duration = Duration::from_secs(6 * 3600);
    let mut was = true;
    let mut ultimo = Instant::now();
    loop {
        let run = cs2_running();
        let pedido = BUSCAR.swap(false, std::sync::atomic::Ordering::SeqCst);
        if (was && !run) || (pedido && !run) || (!run && ultimo.elapsed() >= CADA) {
            if !pedido && was { std::thread::sleep(Duration::from_secs(15)); }
            ultimo = Instant::now();
            cycle(&state);
        } else if pedido {
            *ULTIMO.lock().unwrap() = "Cierra CS2 para buscar partidas: Valve no deja consultarlas con el juego abierto.".into();
        }
        was = run;
        // calibración de la base común: se refresca sola cada 3 h aunque no juegues
        if !run { let _ = calibracion(false); }
        for _ in 0..10 {
            if BUSCAR.load(std::sync::atomic::Ordering::SeqCst) { break; }
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}
