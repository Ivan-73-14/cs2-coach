# Código de terceros

| Componente | Licencia | Uso |
|---|---|---|
| `demoparser/` — [LaihoE/demoparser](https://github.com/LaihoE/demoparser) | MIT | Lectura de demos de CS2. `csgoproto/build.rs` anulado: el código protobuf ya viene generado. Los cronómetros de depuración solo se usan con `CS2_PROF` (en WebAssembly no hay reloj). |
| [akiver/boiler-writter](https://github.com/akiver/boiler-writter) v1.7.0 | MIT | Lista de tus partidas recientes (con enlace a la demo) a través del Steam abierto. **No va dentro del ejecutable:** la app lo descarga la primera vez de su release oficial en GitHub y solo lo usa si su huella SHA-256 coincide con la fijada en `app/src/main.rs` (incluye `steam_api`, redistribuible de Valve). En el paquete de Microsoft Store sí va incluido, con la misma huella comprobada al empaquetar. |
| `app/src/geometry.rs` — copiado de [pnxenopoulos/awpy](https://github.com/pnxenopoulos/awpy) | MIT | Línea de visión con la geometría de los mapas. |
| Mallas de los mapas (awpy-data, versión 2000952) | MIT | Servidas comprimidas desde la tabla `recursos` de Supabase. |
| Tipografía Saira Condensed (`app/assets/fuentes`) | OFL | Icono. |
