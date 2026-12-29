// CS2 Coach en la web: analiza las demos en el navegador y guarda los resúmenes en él (IndexedDB).
// Lo único que sale de aquí es la fila anónima de cada partida para la base común, y solo si está activado.
(() => {
const SUPA = "https://akbiyzfywnhzpsbsyqpd.supabase.co", KEY = "sb_publishable_H8PJyk5InHU4Y1pGxTlSuw_Pzt7e5vP";
const REPO = "https://github.com/Ivan-73-14/cs2-coach";
const $ = s => document.querySelector(s);
const esc = s => String(s ?? "").replace(/[&<>"]/g, c => ({"&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;"}[c]));
const EJEMPLO = new URLSearchParams(location.search).has("ejemplo");

// ---------- lo guardado ----------
const conf = JSON.parse(localStorage.getItem("cs2c") || "{}");
const guarda = o => { Object.assign(conf, o); localStorage.setItem("cs2c", JSON.stringify(conf)); };
const pide = r => new Promise((ok, no) => { r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error); });
let bd;
const abreBd = () => { const r = indexedDB.open("cs2coach", 1); r.onupgradeneeded = () => { r.result.createObjectStore("partidas", {keyPath: "id"}); r.result.createObjectStore("mapas"); }; return pide(r).then(d => bd = d); };
const tabla = (t, modo = "readonly") => bd.transaction(t, modo).objectStore(t);

// ---------- motor ----------
function motor(avance) {
  const w = new Worker("worker.js"), esperan = {};
  let n = 0;
  w.onmessage = e => { const m = e.data; if ("avance" in m) return avance && avance(m.avance); const [ok, no] = esperan[m.id]; delete esperan[m.id]; "error" in m ? no(Error(m.error)) : ok(m.ok); };
  w.onerror = e => Object.values(esperan).forEach(([, no]) => no(Error(e.message || "el motor se ha parado")));
  const f = (orden, datos) => new Promise((ok, no) => { esperan[++n] = [ok, no]; w.postMessage({id: n, orden, datos}); });
  f.fin = () => w.terminate();
  return f;
}

// ---------- base común (anónima) ----------
const api = (ruta, cuerpo, tipo = "application/json") => fetch(SUPA + ruta, {method: "POST", body: cuerpo, headers: {apikey: KEY, "Content-Type": tipo, Prefer: "return=minimal", ...(ruta.startsWith("/storage") ? {Authorization: "Bearer " + KEY} : {})}});
// Solo si ha dicho que sí. Manda todas las partidas guardadas que falten: las de antes de aceptar y las que fallaron sin conexión.
let enviando = null;
const aporta = () => enviando = enviando || envia().catch(e => console.warn("se reintentará:", e.message)).finally(() => enviando = null);
async function envia() {
  if (conf.aportar !== true) return;
  const faltan = (await pide(tabla("partidas").getAll())).filter(r => !r.subida);
  if (!faltan.length) return;
  const m = motor();
  try {
    for (const reg of faltan) {
      if (conf.aportar !== true) return;
      if (Object.keys(reg.datos.players).length >= 10) {
        const f = await m("fila", reg.datos);
        const r = await api("/rest/v1/partidas", JSON.stringify(f));
        if (r.status !== 201 && r.status !== 409) throw Error("la base respondió " + r.status);
        if (r.status === 409) await api("/rest/v1/aportes", JSON.stringify({partida: f.partida, subido_por: f.subido_por}));
        if (reg.recorridos && reg.recorridos.length) {
          const t = await api(`/storage/v1/object/trayectorias/${f.partida}.tray`, reg.recorridos, "application/octet-stream");
          if (![200, 400, 409].includes(t.status)) throw Error("el almacén respondió " + t.status);   // 400/409: ya estaba
        }
      }
      delete reg.recorridos;
      reg.subida = true;
      await pide(tabla("partidas", "readwrite").put(reg));
    }
  } finally { m.fin(); }
}
/// pregunta una sola vez; se responda lo que se responda, solo se cambia desde Ajustes
function pregunta() {
  return new Promise(ok => {
    const c = capa(`<h2>¿Quieres compartir los datos de tus partidas?</h2>
      <p>CS2 Coach es gratis y sabe a qué nivel juega cada uno gracias a las partidas que aporta la gente. Cuantas más haya, mejores serán los niveles y los consejos.</p>
      <div class="dos"><div><b>Se envía</b><ul><li>Estadísticas de los 10 jugadores y su Premier</li><li>Compras y resultado de cada ronda</li><li>Recorridos por el mapa</li><li>Un código por jugador que no dice quién es</li></ul></div>
      <div><b>No se envía</b><ul><li>Nombres ni SteamID</li><li>El archivo de la demo</li><li>Chat ni voz</li><li>Nada más de tu PC</li></ul></div></div>
      <p>Si aceptas, se comparten todas las partidas que analices aquí. Si no, la web funciona igual. Puedes cambiarlo en Ajustes. <a href="${REPO}/blob/main/PRIVACIDAD.md" target="_blank" rel="noopener">Más detalles</a></p>
      <div class="resp"><button data-r="1">Sí, compartir</button><button data-r="0">No, gracias</button></div>`);
    c.firstChild.classList.add("grande");
    c.querySelectorAll("[data-r]").forEach(b => b.onclick = () => { guarda({aportar: b.dataset.r === "1"}); cierra(); aporta(); ok(); });
  });
}
async function calibracion() {
  let c = null;
  try { c = JSON.parse(localStorage.getItem("cs2c_cal")); } catch (e) {}
  if (c && Date.now() - c.t < 3 * 3600e3) return c.v;
  try {
    const r = await (await fetch(`${SUPA}/rest/v1/recursos?select=datos&nombre=eq.calibracion`, {headers: {apikey: KEY}})).json();
    const v = JSON.parse(new TextDecoder().decode(deHex(r[0].datos.slice(2))));
    try { localStorage.setItem("cs2c_cal", JSON.stringify({t: Date.now(), v})); } catch (e) {}
    return v;
  } catch (e) { return c && c.v; }
}
const deHex = h => Uint8Array.from({length: h.length / 2}, (_, i) => parseInt(h.substr(i * 2, 2), 16));

// ---------- añadir partidas ----------
function capa(html) {
  let c = $("#capa");
  if (!c) { c = document.createElement("div"); c.id = "capa"; c.className = "modal"; document.body.append(c); }
  c.innerHTML = `<div class="caja" role="dialog" aria-modal="true">${html}</div>`;
  return c;
}
const cierra = () => { const c = $("#capa"); if (c) c.remove(); };

function quien(d) {
  return new Promise(ok => {
    const eq = t => Object.entries(d.players).filter(([, p]) => p.team === t).sort((a, b) => b[1].kills - a[1].kills)
      .map(([id, p]) => `<button data-id="${esc(id)}"><b>${esc(p.name)}</b><span>${p.kills}/${p.deaths}/${p.assists}</span></button>`).join("");
    const c = capa(`<h2>¿Quién eres?</h2><p>Elige tu nombre para ver la partida desde tu lado. Se recuerda para las siguientes.</p><div class="quien"><div>${eq(3)}</div><div>${eq(2)}</div></div>`);
    c.querySelectorAll("[data-id]").forEach(b => b.onclick = () => ok(b.dataset.id));
  });
}

let ocupado = false;
const nombre = f => f.name.replace(/\.dem(\.bz2)?$/i, "").replace(/[^\w-]/g, "") || "demo";
async function analiza(archivos) {
  if (ocupado) return;
  if (conf.aportar === undefined) { archivos = [...archivos]; await pregunta(); }
  let demos = [...archivos].filter(f => /\.dem(\.bz2)?$/i.test(f.name));
  // una carpeta entera: solo las que falten, de la más nueva a la más vieja
  if (demos.length > 1) {
    const ya = new Set((await pide(tabla("partidas").getAllKeys())));
    const nuevas = demos.filter(f => !ya.has(conf.me + "/" + nombre(f) + ".dem")).sort((a, b) => b.lastModified - a.lastModified);
    if (!nuevas.length) { capa(`<h2>Ya las tienes todas</h2><p>Las ${demos.length} demos ya están analizadas.</p><button class="pri" id="vale">Entendido</button>`).querySelector("#vale").onclick = cierra; return; }
    demos = nuevas;
  }
  if (!demos.length) { capa(`<h2>Eso no es una demo</h2><p>Hace falta un archivo <b>.dem</b> o <b>.dem.bz2</b> de CS2.</p><button class="pri" id="vale">Entendido</button>`).querySelector("#vale").onclick = cierra; return; }
  ocupado = true;
  const fallos = [];
  let ultima = null;
  for (const [i, f] of demos.entries()) {
    const estado = (t, v) => { if (!$("#paso")) capa(`<h2 id="paso"></h2><p id="cual"></p><progress max="1"></progress>`);
      $("#paso").textContent = t; $("#cual").textContent = f.name + (demos.length > 1 ? ` · ${i + 1} de ${demos.length}` : ""); const b = $("#capa progress"); v == null ? b.removeAttribute("value") : b.value = v; };
    const m = motor(v => v < 1 && estado("Leyendo la partida…", v));
    try {
      estado("Leyendo la partida…", 0);
      await m("abrir", {archivo: f});
      const op = {fecha: Math.floor(f.lastModified / 1000), me: conf.me || "", demo: nombre(f) + ".dem"};
      estado("Analizando a los 10 jugadores…");
      let d = await m("analizar", op);
      if (!d.players[op.me]) {
        op.me = await quien(d);
        guarda({me: op.me});
        estado("Preparando tu ficha…");
        d = await m("analizar", op);
      }
      const recorridos = deHex((d.rc && d.rc.tr) || "");
      if (d.rc) delete d.rc.tr;
      const mapa = d.mapa2d; delete d.mapa2d;
      const reg = {id: op.me + "/" + d.demo, me: op.me, datos: d, recorridos};
      const t = bd.transaction(["partidas", "mapas"], "readwrite");
      t.objectStore("partidas").put(reg); t.objectStore("mapas").put(mapa, reg.id);
      await new Promise((ok, no) => { t.oncomplete = ok; t.onerror = t.onabort = () => no(Error("el navegador no deja guardar la partida (¿sin espacio o en modo privado?)")); });
      ultima = d.demo;
    } catch (e) { fallos.push(`${f.name}: ${e.message}`); }
    m.fin();
  }
  if (conf.aportar === true && ultima) { capa(`<h2>Guardando…</h2><progress></progress>`); await aporta(); }
  ocupado = false;
  const sigue = () => { if (!ultima) return cierra(); sessionStorage.setItem("cs2c_vista", JSON.stringify(demos.length === 1 ? {demo: ultima} : {v: "general"})); window.saltar = true; location.href = location.pathname; };
  if (navigator.storage && navigator.storage.persist) navigator.storage.persist().catch(() => {});
  if (!fallos.length) return sigue();
  capa(`<h2>${ultima ? "Algunas no se pudieron analizar" : "No se pudo analizar"}</h2><ul>${fallos.map(x => `<li>${esc(x)}</li>`).join("")}</ul><button class="pri" id="vale">Continuar</button>`).querySelector("#vale").onclick = sigue;
}

const RUTA = "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Counter-Strike Global Offensive\\game\\csgo\\replays";
const zona = () => `<div class="zona"><b>Arrastra aquí tu demo</b><span>.dem o .dem.bz2, una o varias</span><div class="botones"><button class="pri" data-elegir>Elegir archivo</button><button class="otro" data-carpeta>Elegir toda la carpeta</button></div></div>`;
const donde = () => `<ol class="pasos"><li><b>En CS2</b>, abre «Ver» → «Tus partidas» y pulsa descargar en la que quieras.</li>
  <li><b>Pulsa «Elegir archivo»</b> y pega esta ruta en la barra de la ventana: <code>${RUTA}</code> <button data-copiar>Copiar</button></li>
  <li><b>Elige el archivo .dem</b> y espera unos segundos.</li></ol>`;
function engancha(el) {
  el.querySelectorAll("[data-elegir]").forEach(b => b.onclick = () => $("#archivo").click());
  el.querySelectorAll("[data-carpeta]").forEach(b => b.onclick = () => $("#carpeta").click());
  el.querySelectorAll("[data-aportar]").forEach(b => b.onchange = () => { guarda({aportar: b.checked}); aporta(); });
  el.querySelectorAll("[data-copiar]").forEach(b => b.onclick = () => navigator.clipboard.writeText(RUTA).then(() => b.textContent = "✓ Copiada"));
}
function anadir() {
  const c = capa(`<div class="cab"><h2>Añadir partidas</h2><button id="cierra">Cerrar</button></div>${zona()}${donde()}`);
  engancha(c); c.querySelector("#cierra").onclick = cierra; c.onclick = e => { if (e.target === c && !ocupado) cierra(); };
}

// ---------- ajustes ----------
async function ajustes(app) {
  const todas = await pide(tabla("partidas").getAll()), perfiles = {};
  todas.forEach(r => { const p = perfiles[r.me] = perfiles[r.me] || {n: 0}; p.n++; p.nombre = (r.datos.players[r.me] || {}).name; });
  app.innerHTML = `<div class="ajustes" style="max-width:640px"><h1 style="margin-top:0">Ajustes</h1>
    <label><div>Jugador<small>De quién son las partidas que ves.</small></div><select id="perfil">${Object.entries(perfiles).map(([id, p]) => `<option value="${esc(id)}" ${id === conf.me ? "selected" : ""}>${esc(p.nombre || id)} (${p.n})</option>`).join("")}</select></label>
    <label><div>Añadir otro jugador<small>La próxima partida te volverá a preguntar quién eres.</small></div><button id="otro">Añadir</button></label>
    <label><div>Aportar a la base común<small>Datos de cada partida sin nombres ni SteamID, para calibrar los niveles. Encendido se envían todas las que tengas aquí; apagado no se envía nada y todo sigue funcionando. <a href="${REPO}/blob/main/PRIVACIDAD.md" target="_blank" rel="noopener">Qué se envía exactamente</a></small></div><input type="checkbox" data-aportar ${conf.aportar === true ? "checked" : ""}></label>
    <label><div>Que las partidas lleguen solas<small>La aplicación para Windows y Linux es opcional: las descarga al cerrar CS2 y añade la recomendación de compra.</small></div><a href="../">Ver la aplicación</a></label>
    <label><div>Borrar mis partidas<small>Están guardadas solo en este navegador. No se pueden recuperar.</small></div><button id="borra" class="mal">Borrar todo</button></label></div>`;
  engancha(app);
  $("#perfil").onchange = e => { guarda({me: e.target.value}); location.reload(); };
  $("#otro").onclick = e => { e.preventDefault(); guarda({me: ""}); anadir(); };
  $("#borra").onclick = e => { e.preventDefault(); if (!confirm("¿Borrar todas las partidas guardadas en este navegador?")) return;
    const t = bd.transaction(["partidas", "mapas"], "readwrite"); t.objectStore("partidas").clear(); t.objectStore("mapas").clear();
    t.oncomplete = () => { localStorage.removeItem("cs2c"); sessionStorage.clear(); location.reload(); }; };
}

// ---------- arranque ----------
let ej = null;
window.CS2C_WEB = {anadir, ajustes, mapa: demo => ej ? Promise.resolve(ej.mapa) : pide(tabla("mapas").get(conf.me + "/" + demo)).then(m => m || null)};
addEventListener("dragover", e => { e.preventDefault(); document.body.classList.add("soltar"); });
addEventListener("dragleave", e => { if (!e.relatedTarget) document.body.classList.remove("soltar"); });
addEventListener("drop", e => { e.preventDefault(); document.body.classList.remove("soltar"); if (e.dataTransfer.files.length) analiza(e.dataTransfer.files); });
for (const i of ["#archivo", "#carpeta"]) $(i).onchange = async e => { await analiza(e.target.files); e.target.value = ""; };

(async () => {
  await abreBd();
  let ps, me = conf.me;
  if (EJEMPLO) { ej = await (await fetch("ejemplo.json")).json(); ps = [ej.datos]; me = ej.datos.me; }
  else {
    const todas = await pide(tabla("partidas").getAll());
    if (!me && todas.length) { me = todas[0].me; guarda({me}); }
    ps = todas.filter(r => r.me === me).map(r => r.datos);
  }
  if (!ps.length) {
    $("#zona").innerHTML = zona(); $("#donde").innerHTML = donde(); engancha($("#portada"));
    $("#portada").hidden = false;
    if (conf.aportar === undefined) pregunta();
    return;
  }
  const m = motor();
  const v = await m("panel", {partidas: ps, me, cal: await calibracion()});
  m.fin();
  window.DATOS = Object.assign(v, {version: "web", descarga: new URL("..", location.href).href.split("?")[0], config: {bienvenida: true},
    ultimo: EJEMPLO ? "Estás viendo un ejemplo con nombres inventados. Añade una partida tuya para ver la tuya." : ""});
  if (EJEMPLO) sessionStorage.setItem("cs2c_vista", JSON.stringify({demo: ej.datos.demo}));
  document.body.classList.add("panel");
  const s = document.createElement("script"); s.src = "panel.js"; document.body.append(s);
  if (!EJEMPLO) conf.aportar === undefined ? pregunta() : aporta();
})().catch(e => { console.error(e); capa(`<h2>No se pudo abrir</h2><p>${esc(e.message)}</p><p>Si estás en modo privado, prueba en una ventana normal.</p>`); });
})();
