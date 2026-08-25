# Devbox — Estado y Pendientes

Documento de retomada. Última actualización: 2026-08-25.
Diseño completo en [`Devbox.md`](./Devbox.md). Uso rápido en [`README.md`](./README.md).

---

## Cómo retomar (build + prueba)

Esta máquina es **NixOS** — no hay `cargo`/`rustc` en PATH. Compilar siempre
vía nix:

```fish
cd ~/Documents/git-projects/DevBox
nix-shell -p cargo rustc gcc --run 'cargo build --release'
install -m755 target/release/devbox ~/.local/bin/devbox   # ~/.local/bin ya está en PATH
```

Prueba rápida (modo OS / v2):

```fish
devbox init --local     # crea ~/.local/share/devbox
devbox doctor
devbox clone <url> && devbox open <proyecto>
```

Correr tests: `nix-shell -p cargo rustc gcc --run 'cargo test'`.

Storage de prueba actual ya inicializado en `~/.local/share/devbox`
(uuid 4750bfc5-…). Para empezar limpio: borrar esa carpeta.

---

## Estado actual (qué YA funciona)

MVP CLI de v1 (`--usb`) + v2 (`--local`) probado end-to-end en la máquina real.

**Comandos implementados (18):**
`init`, `doctor`, `clone`, `open`, `list`, `status`, `fetch`, `branch`,
`editor`, `finish`, `close`, `discard`, `time`, `disk`, `clean`, `repair`,
`config`, `eject`. Todos con `--json`; destructivos con `--yes`.

**Core sólido:**
- Bare repo + `git worktree`; working trees efímeros en `$XDG_RUNTIME_DIR/devbox`.
- Límite dinámico de tmpfs (fórmula §5, tope v1, recálculo por sesión, avisos 70/90%).
- Identidad USB (Btrfs + fs_uuid vía `findmnt`) vs local.
- Escrituras atómicas (temp+rename+fsync), lock PID+hostname con limpieza de huérfanos.
- Regla dura: nunca borra worktree con cambios sin commit salvo `discard`/`--yes`.
- Git por shell-out (cero deps nativas, musl-friendly).

**Decisiones tomadas:** ver `Devbox.md` §2. Lo no obvio en la memoria de
proyecto (`devbox-cli-mvp`).

---

## Pendientes — Comandos de §8 no implementados

Prioridad para completar la CLI que el diseño ya especifica:

- [ ] `devbox use <proyecto>` — proyecto activo de la sesión. **Requiere
      diseñar el concepto de "sesión activa"** (hoy cada comando es stateless).
      Guardar proyecto activo en un pointer de sesión (env o archivo por TTY).
- [ ] `devbox claude <proyecto>` — abrir Claude Code en el working tree.
      Adapter `claude.rs` ya detecta binario/versión; falta lanzar en el wt
      respetando `CLAUDE.md`/`.claude`, sin `--dangerously-skip-permissions` (§11).
- [ ] `devbox terminal <proyecto>` — abrir shell en el wt con Starship por
      sesión (`STARSHIP_CONFIG`, config en `config/starship/devbox.toml`) (§13).
- [ ] `devbox close-all` — cerrar todas las sesiones activas.
- [ ] `devbox cache` — gestión de cachés por gestor (npm/pnpm/pip/cargo/…):
      tamaño máx, limpieza por antigüedad, uso, exclusión, por proyecto (§14).
      Persisten en `cache/`, deps del proyecto siguen efímeras.
- [ ] `devbox gc` — garbage collection controlado, nunca automático/agresivo
      (§7, §3 desgaste de flash).
- [ ] `devbox auth` — credenciales Git/tokens; secretos cifrados age/gpg en
      `secrets/`, nunca texto plano, consentimiento explícito (§15).

---

## Pendientes — Robustez del core

- [ ] **`status` con upstream:** hoy `ahead/behind` solo cuenta si hay
      upstream configurado. Un commit local sin push y sin upstream reporta
      "limpio". No hay pérdida de datos (commit queda en bare), pero el aviso
      de `discard`/`eject` no lo detecta. Mejorar: comparar con `origin/<rama>`
      aunque no haya tracking.
- [ ] **Fallback a disco** cuando tmpfs no alcanza (§3, §5): hoy solo se avisa;
      falta implementar el fallback autorizado por el usuario.
- [ ] **Partial clone / sparse-checkout** por defecto + aviso ante Git LFS,
      para no reventar el presupuesto de tmpfs en monorepos (§3).
- [ ] **Journal de operación en curso** para recuperar tras corte a mitad de
      clone/creación de worktree (§3). Escrituras ya atómicas; falta el journal.
- [ ] **Config por proyecto**: `ProjectConfig` existe (§9) pero `open` todavía
      no ejecuta `install/dev/...` ni pide confirmación de comandos de repos no
      confiables (§9 regla de confianza). Falta cablearlo.
- [ ] **Rotación de logs** en `logs/` (§6, §21) — aún no se escriben logs.

---

## Pendientes — Fase 2 (§18, fuera del MVP)

- [ ] Plantillas de proyecto (`devbox new`).
- [ ] Workspaces multi-repo (varios repos = un proyecto lógico).
- [ ] Snapshots rápidos del working tree (checkpoint fuera de Git).
- [ ] Detección automática de stack (package.json/Cargo.toml/go.mod → sugiere comandos).
- [ ] Detección de conflicto de puertos entre proyectos abiertos.
- [ ] Store de deps tipo pnpm (content-addressable) para reducir escritura en USB.
- [ ] Limpieza automática por TTL de worktrees inactivos (con confirmación).
- [x] ~~Time tracking por proyecto/sesión~~ → hecho: comando `time`.
- [ ] Notificaciones de escritorio al terminar procesos largos en tmux.
- [ ] **Sandboxing real de scripts** (bubblewrap/firejail) — diferido a fase 2 (§2, §23).
- [ ] tmux multi-ventana real (shell/servidor/logs/editor/Claude) + recuperación (§12).
      Adapter `tmux.rs` solo tiene detección y nombres de sesión.

---

## Pendientes — Calidad / distribución

- [ ] **Tests de integración** (§19): matriz Arch/Fedora/Debian, systemd y no,
      USB real vs dir simulado, tmpfs ausente, tmux/editor/claude ausentes,
      desconexión durante clone/worktree, rutas con espacios, nombres Unicode,
      múltiples ramas/repos. Hoy solo hay 3 unit tests de la fórmula de tmpfs.
- [ ] CI GitHub Actions (`cargo build` + `cargo test` + `clippy` + `fmt`).
- [ ] `CHANGELOG.md` + versionado semántico + primer release (`v0.1.0`).
- [ ] `SECURITY.md` (política de seguridad, §21).
- [ ] Documentación de usuario completa (§20): por editor, USB vs OS,
      recuperación, troubleshooting, compatibilidad por distro, contribución.
- [ ] Verificar v1 (`--usb`) en una USB Btrfs real (hasta ahora solo v2
      probado en la máquina; v1 compila y valida, falta prueba física).

---

## Orden sugerido para la próxima sesión

1. Cablear `ProjectConfig` en `open` (comandos install/dev + confirmación de
   confianza) — desbloquea el flujo "clonar → instalar → correr".
2. `devbox terminal` + Starship por sesión (feedback visual del wt efímero).
3. `devbox cache` (persistencia de cachés = menos descargas repetidas).
4. Arreglar `status` sin upstream + fallback a disco.
5. Tests de integración + CI.
6. Prueba física de v1 en USB Btrfs.
