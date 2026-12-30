# CS2 Coach

Entrenador personal de Counter-Strike 2 que corre **en tu PC**. Cuando cierras CS2 descarga tus partidas, las analiza en segundos y te dice qué mejorar, comparándote con jugadores reales de tu nivel.

**Página y descarga: <https://ivan-73-14.github.io/cs2-coach/>**. Antes de instalar nada puedes ver [una partida de ejemplo](https://ivan-73-14.github.io/cs2-coach/probar/?ejemplo) o [abrir una demo tuya en el navegador](https://ivan-73-14.github.io/cs2-coach/probar/), que no se sube a ningún sitio.

- **Sin hacer nada:** ni descargar demos, ni pegar códigos, ni crear cuentas. Se instala solo y arranca con el sistema.
- **Ligero:** un único ejecutable de 6,6 MB (Windows). En segundo plano ocupa unos 12 MB de RAM y no hace nada mientras juegas.
- **Rápido:** una demo de 250 MB se analiza en unos 3 segundos.
- **Privado y transparente:** las demos se borran después del análisis. A la base común solo va información de la partida **sin nombres ni SteamID** (ver [PRIVACIDAD.md](PRIVACIDAD.md)), y la aplicación te pregunta antes de enviar nada.
- **Código abierto y verificable:** las versiones las compila GitHub a partir de este código (ver *Descargas y firma*).

## Qué mide

| Apartado | Métricas (nomenclatura Leetify cuando existe) |
|---|---|
| Puntería | Preaim, tiempo de reacción, time to damage, precisión, primer disparo, spray accuracy, counter-strafing, headshot % |
| Movimiento | Ruido innecesario (pasos que te delatan cuando vas solo y nadie te ha visto), mirar al suelo con enemigos cerca, shift sin enemigos cerca |
| Conciencia | Reacción al minimapa (cuando cae un compañero cerca), muertes por la espalda |
| Utilidad | Valor por su efecto real (ceguera a enemigos, daño, asistencias, humos, menos los compañeros cegados), utilidad perdida al morir |
| Equipo e impacto | Traded deaths, ADR, K/D |
| Sensibilidad | Solo recomienda cambiarla si mueres por no llegar a girarte más que la media |

Para la puntería solo cuentan los disparos con un enemigo **realmente visible**: se usa la línea de visión con la geometría del mapa y se descartan los humos. Así no cuentan los tiros a un humo, el ruido de final de ronda ni las kills de chiripa.

De cada métrica dice "lo juegas como ~X de Premier" y si está bien o mal para tu rango. También estima con qué nivel jugó cada uno de los 10 jugadores de la partida.

## Cómo funciona

```
CS2 se cierra ─► boiler-writter (vía tu Steam) ─► enlaces de tus últimas 8 partidas
             ─► descarga de replay*.valve.net ─► análisis (demoparser + línea de visión)
             ─► resumen JSON local ─► subida anónima a la base común
             ─► panel en http://127.0.0.1:47613
```

La calibración ("los de 7500 juegan así") se ajusta con todas las partidas de la base común. Desde el PC del administrador se publica una vez al día y todas las apps la descargan (unos 5 KB).

## Estructura

| Carpeta | Contenido |
|---|---|
| `app/` | La aplicación (Rust): `analysis.rs` (métricas), `coach.rs` (veredictos y consejos), `recorridos.rs` (formato compacto de los recorridos), `comun.rs` (lo que se comparte con la web), `main.rs` (servicio, descargas, panel), `assets/panel.html` |
| `web/` | La versión web: `motor/` (el mismo análisis compilado a WebAssembly), `web.js` y `construir.py`, que la monta con el panel de la aplicación. Se publica sola con `.github/workflows/web.yml` |
| `admin/` | Herramientas del administrador (Python): esquema de Supabase, descarga de la base común, ajuste y publicación de la calibración |
| `legado/` | Prototipo en Python, incluido el análisis de voz y calls, pendiente de portar |
| `third_party/` | Dependencias con licencia MIT (ver su README) |

## Descargas y firma

- Descarga **solo** desde [Releases](../../releases) de este repositorio. Cada versión la compila GitHub Actions desde el código de la etiqueta (`.github/workflows/release.yml`), con sus huellas en `SHA256SUMS.txt` y un certificado de origen ([attestation](../../attestations)) que se puede comprobar con `gh attestation verify CS2Coach.exe -R <este repositorio>`.
- El ejecutable contiene solo código de este repositorio y dependencias de código abierto. Lo que no es nuestro (boiler-writter, con el `steam_api` de Valve) se descarga de su release oficial y se comprueba su huella antes de usarlo.

### Política de firma de código (Code signing policy)

*Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org)* (application submitted; releases are unsigned until it is approved).

Firma de código gratuita para proyectos de código abierto proporcionada por [SignPath.io](https://about.signpath.io), certificado de [SignPath Foundation](https://signpath.org) *(solicitud en trámite; hasta que se apruebe, el .exe va sin firmar y Windows muestra un aviso)*.

- Autores (committers) y revisores: [@Ivan-73-14](https://github.com/Ivan-73-14)
- Aprobadores de cada firma: [@Ivan-73-14](https://github.com/Ivan-73-14)
- Todos los miembros usan verificación en dos pasos en GitHub y en SignPath.
- Privacidad: el programa envía datos a una base común solo como se explica en [PRIVACIDAD.md](PRIVACIDAD.md) y se puede desactivar en Ajustes.

## Compilar

```sh
cd app
cargo build --release                                   # Linux
cargo build --release --target x86_64-pc-windows-gnu    # Windows (necesita mingw-w64)

# versión web, en web/dist
cd web/motor && cargo build --release --target wasm32-unknown-unknown && python3 ../construir.py
```

## Hoja de ruta

1. Análisis de voz y calls integrado: transcripción local con whisper.cpp y cruce con la demo.
2. Recomendación de compra en directo (opcional): eco, force o compra completa y qué utilidad comprar según mapa, lado y dinero.
3. Importar el historial de Leetify o FACEIT al instalar, para tener datos desde el primer día.
4. Duelos de apertura, clutches y estadísticas por mapa y por lado.
5. Minimapa de los 2–3 errores clave de cada partida.
