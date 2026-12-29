//! El mismo análisis que la aplicación, para el navegador. Las demos no salen del PC de quien las abre.
//! Interfaz sin generadores: JS reserva memoria con `reservar`, escribe, llama, y lee el resultado en `res_ptr`/`res_len`
//! (JSON; si algo falla, {"error": "…"}).
#![allow(dead_code)]
#[path = "../../../app/src/analysis.rs"] mod analysis;
#[path = "../../../app/src/coach.rs"] mod coach;
#[path = "../../../app/src/comun.rs"] mod comun;
#[path = "../../../app/src/demo.rs"] mod demo;
#[path = "../../../app/src/geometry.rs"] mod geometry;
#[path = "../../../app/src/recorridos.rs"] mod recorridos;

use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::Read;

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn azar(p: *mut u8, n: usize);
    fn aviso(p: *const u8, n: usize);
}
fn azar02(b: &mut [u8]) -> Result<(), getrandom02::Error> { unsafe { azar(b.as_mut_ptr(), b.len()) }; Ok(()) }
getrandom02::register_custom_getrandom!(azar02);
#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(p: *mut u8, n: usize) -> Result<(), getrandom03::Error> { unsafe { azar(p, n) }; Ok(()) }

thread_local! {
    static RES: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
    static DEMO: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
}

#[unsafe(no_mangle)]
pub extern "C" fn iniciar() {
    std::panic::set_hook(Box::new(|i| { let s = i.to_string(); unsafe { aviso(s.as_ptr(), s.len()) } }));
}
#[unsafe(no_mangle)]
pub extern "C" fn reservar(n: usize) -> *mut u8 { Box::into_raw(vec![0u8; n].into_boxed_slice()) as *mut u8 }
#[unsafe(no_mangle)]
pub extern "C" fn res_ptr() -> *const u8 { RES.with_borrow(|r| r.as_ptr()) }
#[unsafe(no_mangle)]
pub extern "C" fn res_len() -> usize { RES.with_borrow(|r| r.len()) }

/// recupera la memoria que reservó JS
unsafe fn toma(p: *mut u8, n: usize) -> Vec<u8> {
    if n == 0 { return vec![]; }
    unsafe { Vec::from_raw_parts(p, n, n) }
}
fn responde(r: Result<Value, String>) {
    let v = r.unwrap_or_else(|e| json!({"error": e}));
    RES.set(serde_json::to_vec(&v).unwrap_or_default());
}

/// guarda la demo (tal cual o en .bz2, como la da Valve) y devuelve el mapa
#[unsafe(no_mangle)]
pub unsafe extern "C" fn abrir(p: *mut u8, n: usize) {
    let mut b = unsafe { toma(p, n) };
    responde((|| {
        if b.starts_with(b"BZh") {
            let mut o = vec![];
            bzip2::read::MultiBzDecoder::new(&b[..]).read_to_end(&mut o).map_err(|_| "el archivo .bz2 está dañado")?;
            b = o;
        }
        if !b.starts_with(b"PBDEMS2\0") { return Err("no es una demo de CS2".into()); }
        let mapa = demo::Demo::new(&b).header().get("map_name").cloned().ok_or("no se puede leer la demo")?;
        DEMO.set(b);
        Ok(json!({"mapa": mapa}))
    })());
}

/// malla: .mesh.xz de la base común (vacía si no hay); opciones: {"fecha", "me", "demo"}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn analizar(mp: *mut u8, mn: usize, op: *mut u8, on: usize) {
    let (malla, op) = unsafe { (toma(mp, mn), toma(op, on)) };
    responde((|| {
        let o: Value = serde_json::from_slice(&op).map_err(|e| e.to_string())?;
        let ex = analysis::Extra {
            fecha: o["fecha"].as_i64().unwrap_or(0),
            me: o["me"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
            demo_name: o["demo"].as_str().unwrap_or("demo.dem").to_string(),
        };
        let mesh = |_: &str| {
            let mut raw = vec![];
            lzma_rs::xz_decompress(&mut &malla[..], &mut raw).ok()?;
            Some(geometry::VisibilityMesh::build(geometry::Mesh::from_bytes(&raw).ok()?))
        };
        DEMO.with_borrow(|d| analysis::analyze(d, &mesh, &ex))
    })());
}

#[unsafe(no_mangle)]
pub extern "C" fn cerrar() { DEMO.set(vec![]); }

/// {"partidas", "me", "cal"} -> los datos del panel, igual que en la aplicación
#[unsafe(no_mangle)]
pub unsafe extern "C" fn panel(p: *mut u8, n: usize) {
    let b = unsafe { toma(p, n) };
    responde((|| {
        let mut v: Value = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
        let me = v["me"].as_str().unwrap_or("").to_string();
        let cal = v["cal"].take();
        let mut ms = match v["partidas"].take() { Value::Array(a) => a, _ => vec![] };
        ms.sort_by_key(|m| m["fecha"].as_i64().unwrap_or(0));
        let ms = comun::sin_repetidas(ms);
        let mut o = coach::build(&ms, &me, if cal.is_object() { Some(cal) } else { None }, None);
        o["nombre"] = ms.last().and_then(|m| m["players"].get(&me)).map(|p| p["name"].clone()).unwrap_or(json!(""));
        Ok(o)
    })());
}

/// fila anónima de una partida para la base común
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fila(p: *mut u8, n: usize) {
    let b = unsafe { toma(p, n) };
    responde(serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()).and_then(|m| comun::fila(&m).ok_or("partida sin datos".into())));
}
