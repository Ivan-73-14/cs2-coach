# Publicar en Microsoft Store

## 1. Lo que tiene que hacer el titular (una vez)
1. Cuenta gratis: https://storedeveloper.microsoft.com → **Get started for free** → **Individual developer**. Pide DNI o pasaporte y un selfi con el móvil.
2. En Partner Center: **New product → MSIX or PWA app** y reservar el nombre **CS2 Coach** (si está cogido: «CS2 Coach: analiza tus partidas»).
3. En **Product identity**, copiar tres valores: `Package/Identity/Name`, `Package/Identity/Publisher` y `Package/Properties/PublisherDisplayName`. No son secretos.

Con ellos se fijan las variables `STORE_NOMBRE`, `STORE_EDITOR` y `STORE_EDITOR_VISIBLE` del repositorio (y `STORE_TITULO` si el nombre reservado no es «CS2 Coach») y se lanza `tienda.yml`: el artefacto **CS2Coach-msix** es el archivo que se sube. El llamado `CS2Coach-msix-PRUEBA` no sirve para la Store.

## 2. Datos de la ficha
- **Precio:** gratis. **Categoría:** Utilidades y herramientas. **Idioma:** español (España).
- **Política de privacidad:** https://github.com/Ivan-73-14/cs2-coach/blob/main/PRIVACIDAD.md
- **Web:** https://ivan-73-14.github.io/cs2-coach/ · **Soporte:** https://github.com/Ivan-73-14/cs2-coach/issues
- **¿Accede a información personal o la transmite?** Sí (estadísticas seudónimas, solo si el usuario acepta).
- **Capturas:** `tienda/capturas/`.

**Descripción breve:** Analiza tus partidas de Counter-Strike 2 en tu PC y te dice qué mejorar.

**Descripción:**
CS2 Coach te ayuda a mejorar en Counter-Strike 2. Cuando cierras el juego, descarga tus partidas recientes de los servidores de Valve, las analiza en tu PC y te dice a qué nivel juegas cada cosa y qué te conviene practicar.

- Puntería, movimiento, utilidad y posicionamiento, comparados con jugadores de cada nivel de Premier.
- Consejos a partir de tus propias partidas y evolución con el tiempo.
- Repetición de tus partidas en un mapa 2D.
- Recomendación de compra opcional, mediante la vía oficial de Valve (Game State Integration).

No lee la memoria del juego ni lo modifica. Es gratis, de código abierto y sin anuncios. Compartir estadísticas seudónimas es opcional: se pregunta antes de enviar nada y se puede cambiar en Ajustes.

Necesita Steam, Counter-Strike 2 y conexión a internet. Se inicia con Windows; puedes cambiarlo en Configuración → Aplicaciones → Inicio.

CS2 Coach es un proyecto independiente. No está afiliado a Valve ni respaldado por Valve. Counter-Strike y Steam son marcas de Valve Corporation.

**Palabras clave:** cs2, counter-strike 2, coach, demos, estadísticas, premier, entrenador

## 3. Por qué pide `runFullTrust` (se escribe en inglés)
CS2 Coach is a Win32 desktop application written in Rust. It needs full trust to: (1) read the local Steam and Counter-Strike 2 configuration files to find the user's account and mouse sensitivity; (2) run the bundled open-source helper boiler-writter, which uses Valve's Steam API through the user's running Steam client to list their recent matches; (3) serve its own user interface on 127.0.0.1; and (4) if the user enables it, write Valve's official Game State Integration file and show a click-through overlay. It does not require administrator rights, does not read game memory and does not inject code into any process.

## 4. Notas para quien la revise (en inglés)
The app opens its interface in a Microsoft Edge app window at http://127.0.0.1:47613. No account is needed. Without Steam and Counter-Strike 2 match history the interface opens but shows no matches; a sample analysis is available at https://ivan-73-14.github.io/cs2-coach/probar/?ejemplo. The app starts with Windows (startup task "CS2 Coach") to look for new matches after the game closes; the user can turn this off in Windows Settings. The package contains all executables it runs; at runtime it only downloads data (calibration, map geometry and the user's own match recordings). Match statistics are shared only after opt-in on the welcome screen.

## 5. Antes de enviar, el titular debe confirmar
- **Clasificación por edades:** el cuestionario lo contesta el titular. La app no contiene violencia, compras ni chat; se conecta a internet.
- **`steam_api64.dll`:** el paquete incluye esta biblioteca de Valve tal como la distribuye boiler-writter. Valve la publica como redistribuible bajo las condiciones del SDK de Steamworks; al enviar la app se declara tener derecho a incluirla.
