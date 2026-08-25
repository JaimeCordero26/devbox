# Devbox

Entornos de desarrollo **efímeros** sobre bare repos de Git. Los repos viven
persistentes en el storage; los working trees, dependencias y builds viven en
**tmpfs** y desaparecen al cerrar — solo persiste lo que commiteás.

Tres versiones sobre el mismo core (ver `Devbox.md` para el diseño completo):

- **v1 — USB**: portátil, Btrfs, límite de tmpfs conservador para USB de 32GB.
- **v2 — OS local**: mismo binario y comandos, instalado en tu sistema, sin
  USB, sin requisito de Btrfs, con límite de tmpfs libre. **Es la del día a día.**
- **v3 — GUI**: fuera de alcance de este repo por ahora.

Este repo implementa el **MVP CLI de v1 y v2**.

## Arquitectura

```
crates/
├── devbox-core/      # storage, git, worktrees, tmpfs, identidad, config, locks
├── devbox-cli/       # binario `devbox` — parsea comandos, llama al core
└── devbox-adapters/  # editores, tmux, Starship, Claude Code (opcionales)
```

Regla dura (§4): `devbox-core` no importa nada de `cli` ni `adapters`.

## Compilar

Con Rust instalado:

```sh
cargo build --release
./install.sh          # copia el binario a ~/.local/bin
```

En NixOS / con Nix:

```sh
nix-shell             # entra con la toolchain (ver shell.nix)
cargo build --release
```

Única dependencia dura en runtime: el binario `git`. tmux, Starship, Claude
Code y los editores son opcionales — Devbox degrada, nunca falla.

## Uso rápido (v2 / modo OS)

```sh
devbox init --local            # inicializa en ~/.local/share/devbox
devbox doctor                  # diagnóstico del entorno
devbox clone <url> [nombre]    # clona como bare repo
devbox open <proyecto> [rama]  # crea/reutiliza worktree efímero en tmpfs
cd <ruta-que-imprime>          # trabajás ahí
devbox status <proyecto>       # cambios, untracked, unpushed
devbox finish <proyecto> -m "msg" --push   # commit + push asistidos
devbox discard <proyecto>      # descarta el working tree (pregunta siempre)
devbox disk                    # uso de tmpfs vs. límite
devbox eject                   # cierre seguro
```

Modo USB (v1): `devbox init --usb` desde el punto de montaje Btrfs de la USB.

## Comandos

`init`, `doctor`, `clone`, `open`, `list`, `status`, `fetch`, `branch`,
`editor`, `finish`, `close`, `discard`, `disk`, `clean`, `repair`, `config`,
`eject`. Todos aceptan `--json` (automatización) y los destructivos `--yes`.

## Seguridad

- Escrituras atómicas (temp + rename + fsync) contra cortes de energía.
- Lock por proyecto con PID+hostname y limpieza de locks huérfanos.
- Nunca borra un worktree con cambios sin commit o commits sin push, salvo
  `discard`/`--yes` explícito.
- Sin telemetría, sin datos a servidores externos, sin root para operación
  normal.

## Estado

MVP funcional de la línea CLI (v1+v2). Diferido a fase 2 (ver `Devbox.md` §18):
sandboxing de scripts, workspaces multi-repo, plantillas, store tipo pnpm,
integración tmux multi-ventana avanzada, y la GUI (v3).
