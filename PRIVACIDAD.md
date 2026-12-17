# Privacidad de CS2 Coach

CS2 Coach funciona en tu PC. Esto es **todo** lo que hace con datos, sin letra pequeña.

## Lo que se queda en tu PC

- Las demos de tus partidas: se descargan de los servidores de Valve, se analizan y **se borran**.
- El resumen de cada partida (unos KB) y el mapa 2D de las últimas 10 partidas, para tu historial.
- Tus ajustes (DPI, sensibilidad, SteamID si lo pones a mano).

## Lo que se envía a la base común (se puede desactivar)

Por cada partida analizada, a una base de datos en Supabase (UE, Irlanda):

| Dato | Para qué |
|---|---|
| Métricas de los 10 jugadores (puntería, movimiento, utilidad…) y su Premier | Calibrar "a qué nivel juega cada cosa" con jugadores reales |
| Mapa, fecha, número de rondas | Separar por mapa y época |
| Por ronda: compra media de cada lado, quién gana, Premier medio de cada lado | Recomendaciones de compra (cuándo forzar o ahorrar a cada nivel) |
| Por ronda: dónde aparece cada CT y dónde está a los 20 s, si sobrevive, kills | Defensa por spawn y posiciones que funcionan |
| Recorridos de los 10 jugadores (posición ±15 cm y dirección de la mira ±1°, con su instante) | Análisis de movimiento y tendencias; en el futuro, detectar comportamientos anómalos |
| Un identificador de la partida y otro de quien la sube, ambos como huella SHA-256 | No guardar la misma partida dos veces y contar cuántas personas aportan |

**Nunca se envían:** nombres, SteamID, chat, voz, vídeo, la demo ni nada de tu PC que no sea la partida.
Los identificadores son huellas (seudónimos): no muestran el SteamID, pero quien tuviera acceso a la base podría intentar compararlos con SteamID conocidos. Por eso la base **no es pública**: la app solo puede *añadir* datos, no leerlos; solo el administrador del proyecto puede leerla, y no se vende ni se comparte.

Lo que la app descarga: la calibración común (unos KB), las mallas y radares de los mapas, y las actualizaciones del propio programa.

## Cómo desactivarlo

Ajustes → **Aportar a la base común** (apagado: no se envía nada; tus fichas siguen funcionando con la calibración común).

## Desinstalar

Ajustes → **Desinstalar**. Borra el programa, sus datos, el acceso del menú Inicio y el arranque con Windows.
