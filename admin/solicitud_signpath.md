# Solicitud a SignPath Foundation (firma de código gratis)

Antes de enviarla:
1. Activa la verificación en dos pasos en GitHub: github.com → foto → Settings → Password and authentication → Two-factor authentication.
2. Formulario: https://signpath.org/apply (si cambia, enlace "Apply" en https://signpath.org).
3. El correo de contacto es el tuyo (no sale publicado).

---

**Project name:** CS2 Coach

**Repository URL:** https://github.com/Ivan-73-14/cs2-coach

**Homepage / download page:** https://ivan-73-14.github.io/cs2-coach/

**License:** MIT (OSI approved)

**Short description:**
CS2 Coach is a free, open-source coaching tool for Counter-Strike 2 players. After the player closes the game, it downloads their recent match demos from Valve's official replay servers, analyses them locally (aim, movement, utility, positioning) and shows personalised advice in a local web panel. It does not read game memory or inject into the game; the optional live buy advice uses Valve's official Game State Integration.

**Artifacts to sign:** `CS2Coach.exe` (single Windows x64 executable, Rust, built with cargo for x86_64-pc-windows-gnu).

**Build system:** GitHub Actions, workflow `.github/workflows/release.yml`, triggered by version tags. The unsigned artifact is uploaded with `actions/upload-artifact` and submitted with `signpath/github-action-submit-signing-request` (already wired, disabled until approval).

**Third-party components:** only open-source crates (Cargo.lock) and MIT-licensed code (LaihoE/demoparser, parts of pnxenopoulos/awpy). The executable contains no proprietary components. The helper akiver/boiler-writter (MIT) and Valve's redistributable steam_api library are NOT bundled: the app downloads them at runtime from boiler-writter's official GitHub release and verifies a pinned SHA-256 before use.

**Privacy:** documented in PRIVACIDAD.md (Spanish). The app can send pseudonymous match statistics (no names, no SteamIDs) to a community database used to calibrate skill levels; the user is asked on first run before anything is sent, and it can be changed in the settings.

**Code signing policy:** in README.md, section "Política de firma de código" (team roles, approvers, MFA, attribution text).

**Team:** Ivan-73-14 (author, reviewer and approver). All members use MFA on GitHub and SignPath.
