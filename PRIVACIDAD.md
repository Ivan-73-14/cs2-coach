# Privacidad de CS2 Coach

CS2 Coach funciona en tu PC: la aplicación, como programa; la versión web, dentro de tu navegador. Esto es **todo** lo que hace con datos, sin letra pequeña.

## Lo que se queda en tu PC

- Las demos de tus partidas: se descargan de los servidores de Valve, se analizan y **se borran**.
- El resumen de cada partida, su mapa 2D y los recorridos precisos de los 10 jugadores (unos 0,4 MB por partida), para tu historial y para poder calcular métricas nuevas con partidas antiguas. Hasta la versión 1.4.3 los recorridos se enviaban a la base común; ya no.
- Tus ajustes (DPI, sensibilidad, SteamID si lo pones a mano).

**En la versión web**, la demo que eliges se lee y analiza en tu navegador: no se sube a ningún sitio. Los resúmenes se guardan solo en ese navegador y se borran desde Ajustes → Borrar mis partidas. **La aplicación (desde la 1.4.1) y la web preguntan antes de enviar nada a la base común**, una sola vez: si dices que no, no se envía ningún dato de tus partidas; si dices que sí, se envía lo de la tabla de abajo de todas las partidas que ya tengas analizadas y de las que analices después. No hay cuentas, cookies de seguimiento ni analítica. La página está alojada en GitHub Pages y la base en Supabase; como cualquier servidor, reciben tu dirección IP al conectarte.

## Lo que se envía a la base común (se puede desactivar)

Por cada partida analizada, a una base de datos en Supabase (UE, Irlanda):

| Dato | Para qué |
|---|---|
| Métricas de los 10 jugadores (puntería, movimiento, utilidad…) y su Premier | Calibrar "a qué nivel juega cada cosa" con jugadores reales |
| Mapa, fecha, número de rondas | Separar por mapa y época |
| Por ronda: compra media de cada lado, quién gana, Premier medio de cada lado | Recomendaciones de compra (cuándo forzar o ahorrar a cada nivel) |
| Por ronda: dónde aparece cada CT y dónde está a los 20 s, si sobrevive, kills | Defensa por spawn y posiciones que funcionan |
| Un resumen aproximado de cómo se mueven los 10 jugadores: su zona del mapa cada 2 s, su posición cada 4 s en casillas de unos 5 m, cuándo se planta la bomba, y cuánto tiempo pasan quietos, andando o corriendo, cerca de un compañero y girando la mira | Rotaciones, tiempos y formas de moverse de cada rango; en el futuro, detectar comportamientos anómalos |
| Un identificador de la partida y otro de quien la sube, ambos como huella SHA-256 | No guardar la misma partida dos veces y contar cuántas personas aportan |
| Un código seudónimo por jugador (desde la versión 1.4.0 y en la web) | Saber que dos fichas son de la misma persona, sin saber quién es, y ver cómo evolucionan los jugadores |

**Nunca se envían:** nombres, SteamID, chat, voz, vídeo, la demo ni nada de tu PC que no sea la partida.
**El código de cada jugador** es el mismo en todas sus partidas. Se envía una huella de su SteamID, y la base la transforma con una clave secreta antes de guardarla: la huella enviada no se conserva. Sin esa clave no se puede volver al SteamID. La clave está en la propia base, así que el administrador del proyecto técnicamente podría comprobar si un SteamID concreto corresponde a un código; no se usa para eso.

Los identificadores de la partida y de quien la sube son huellas (seudónimos): no muestran el SteamID, pero quien tuviera acceso a la base podría intentar compararlos con SteamID conocidos. Por eso la base **no es pública**: la app solo puede *añadir* datos, no leerlos; solo el administrador del proyecto puede leerla, y no se vende ni se comparte.

Lo que la app descarga: la calibración común (unos KB), las mallas y radares de los mapas, y las actualizaciones del propio programa.

## Cómo desactivarlo

En la aplicación y en la web, Ajustes → **Aportar a la base común** (apagado: no se envía nada; tus fichas siguen funcionando con la calibración común).

## Desinstalar

Versión descargada de la web: Ajustes → **Desinstalar**. Borra el programa, sus datos, el acceso del menú Inicio y el arranque con Windows.

Versión de Microsoft Store: Configuración de Windows → Aplicaciones → Aplicaciones instaladas → CS2 Coach. Windows borra el programa y sus datos. Si usas la recomendación de compra, apágala antes en Ajustes para quitar también su archivo de la carpeta de CS2.
