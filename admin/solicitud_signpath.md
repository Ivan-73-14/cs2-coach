# Solicitud a SignPath Foundation (firma de código gratis)

Formulario: https://signpath.org/apply (campos comprobados el 2026-12-30; mismo orden que aquí).

## Antes de enviarla
- [ ] Verificación en dos pasos activa en GitHub (Settings → Password and authentication). Es obligatoria.
- [ ] La página de descarga menciona SignPath Foundation, con un apartado "Code signing policy" (hoy solo está en el README, en español).
- [ ] El .exe lleva nombre de producto y versión en sus propiedades (hoy solo lleva el icono).
- [ ] Algo que enseñar en "Reputation": piden pruebas de que el proyecto se usa o es conocido.

## Campos

**Project Name:** CS2 Coach

**Repository URL:** https://github.com/Ivan-73-14/cs2-coach

**Homepage URL:** https://ivan-73-14.github.io/cs2-coach/

**Download URL:** https://ivan-73-14.github.io/cs2-coach/

**Privacy Policy URL:** https://github.com/Ivan-73-14/cs2-coach/blob/main/PRIVACIDAD.md

**Wikipedia URL:** (vacío)

**Tagline:** Free, open-source coach for Counter-Strike 2 that analyses your matches on your own PC and tells you what to improve.

**Category:** Gaming

**Description:**
CS2 Coach helps Counter-Strike 2 players improve. After the player closes the game, it downloads their recent match recordings from Valve's replay servers, analyses them locally (aim, movement, utility and positioning) and shows personalised advice and a 2D replay in a local web panel. It does not read game memory or modify the game. Sharing pseudonymous match statistics with a community database is optional: the user is asked on first run, before anything is sent, and can change it later in the settings.

**Reputation:** (sincero; añadir enlaces a hilos, vídeos o reseñas si los hay)
CS2 Coach is a new project, first published in December 2026, and its user base is still very small. We have no media coverage yet. What can be verified today: the full source code is public under the MIT license; every release is built from a version tag by GitHub Actions, with SHA-256 checksums and GitHub build provenance attestations; and a sample analysis can be viewed online without installing anything: https://ivan-73-14.github.io/cs2-coach/probar/?ejemplo
Releases: https://github.com/Ivan-73-14/cs2-coach/releases

**Maintainer Type:** la opción de persona individual (Individual o similar)

**Build System:** GitHub Actions

**First Name / Last Name / Email:** los tuyos. Con ellos se crea la cuenta de SignPath.

**Company Name:** (vacío)

**Primary Discovery Channel:** la opción que corresponda a cómo lo conociste (te lo propuso Claude, un asistente de IA)

**Please specify the exact source:** Claude

**Casillas:** obligatorias, la del código de conducta (léelo antes: https://signpath.org/terms) y la de tratamiento de datos. La de "other communications" es publicidad: opcional.

## Por si preguntan después
- **Artifact to sign:** `CS2Coach.exe`, single Windows x64 executable written in Rust (x86_64-pc-windows-gnu).
- **Workflow:** `.github/workflows/release.yml`, run on version tags; the SignPath step is already written and disabled until approval.
- **Third-party code:** open-source crates (Cargo.lock) and MIT code (LaihoE/demoparser, with small local changes, and parts of pnxenopoulos/awpy). Not bundled: akiver/boiler-writter (MIT) and Valve's steam_api library, downloaded at runtime from boiler-writter's GitHub release and checked against a pinned SHA-256.
- **Team:** Ivan-73-14 (author, reviewer and approver).
