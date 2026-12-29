// Motor de análisis (Rust compilado a WebAssembly) en segundo plano, para que la página no se congele.
let x;
const mem = () => new Uint8Array(x.memory.buffer);
const texto = (p, n) => new TextDecoder().decode(mem().subarray(p >>> 0, (p >>> 0) + n));
let fallo = "";
const env = {
  azar(p, n) { p >>>= 0; for (let i = 0; i < n; i += 65536) crypto.getRandomValues(mem().subarray(p + i, Math.min(p + n, p + i + 65536))); },
  aviso(p, n) { fallo = texto(p, n); console.error(fallo); },
};
const listo = fetch("motor.wasm").then(r => { if (!r.ok) throw Error("no se pudo cargar el motor"); return r.arrayBuffer(); })
  .then(b => WebAssembly.instantiate(b, {env})).then(m => { x = m.instance.exports; x.iniciar(); });
const pon = b => { const p = x.reservar(b.length) >>> 0; mem().set(b, p); return [p, b.length]; };
const json = o => pon(new TextEncoder().encode(JSON.stringify(o)));
function res() { const r = JSON.parse(texto(x.res_ptr(), x.res_len())); if (r && r.error) throw Error(r.error); return r; }

let malla = new Uint8Array();
const ordenes = {
  // la demo se lee a trozos directamente en la memoria del motor: nunca hay dos copias ni sale de este PC
  async abrir({archivo}) {
    const p = x.reservar(archivo.size) >>> 0, l = archivo.stream().getReader();
    let i = 0;
    for (;;) { const {done, value} = await l.read(); if (done) break; mem().set(value, p + i); i += value.length; postMessage({avance: i / archivo.size}); }
    x.abrir(p, archivo.size);
    const r = res();
    const m = await fetch(`malla/${r.mapa.replace(/\W/g, "")}.mesh.xz`).catch(() => null);
    if (!m || (!m.ok && m.status !== 404)) throw Error("no se pudo descargar el mapa; comprueba la conexión");
    malla = m.ok ? new Uint8Array(await m.arrayBuffer()) : new Uint8Array();
    return r;
  },
  analizar(o) { x.analizar(...pon(malla), ...json(o)); return res(); },
  panel(o) { x.panel(...json(o)); return res(); },
  fila(o) { x.fila(...json(o)); return res(); },
};
onmessage = async e => {
  const {id, orden, datos} = e.data;
  try { await listo; postMessage({id, ok: await ordenes[orden](datos)}); }
  catch (err) { postMessage({id, error: fallo || (err instanceof RangeError ? "no hay memoria suficiente para esta demo" : err.message)}); }
};
