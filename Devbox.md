# Devbox — Especificación de Diseño (v1 USB + v2 OS, ambas CLI)

> Alcance de este documento: **v1 (modo USB) y v2 (modo OS/local)**, ambas
> CLI sobre el mismo core. **v3 (GUI, solo OS) no está incluida aquí a
> propósito** — se retoma en un documento aparte cuando llegue el momento.
> Todo lo que sigue está listo para implementarse.

---

## 1. Resumen

Devbox son tres versiones sobre el mismo core:

- **v1 — USB**: modo portátil, Btrfs, con límite de tmpfs conservador
  pensado para una USB de 32GB.
- **v2 — OS**: mismo binario y mismos comandos que v1, pero instalado
  directo en el sistema operativo normal — sin USB, sin requisito de Btrfs,
  y con **límite de tmpfs mucho más libre**, porque no hay presión de
  espacio de 32GB. Esta es la que van a usar vos y tu compañero en el día a
  día de SacorTech.
- **v3 — OS, GUI**: app visual, exclusivamente para instalarse en el
  sistema operativo, sin modo USB en absoluto. **Fuera de alcance de este
  documento** (§23).

En v1 y v2, los repositorios Git viven como **bare repositories**
persistentes en el storage elegido; los working trees, dependencias y
builds viven en **tmpfs** y desaparecen al cerrar el proyecto — solo cambia
qué tan generoso es el límite. Claude Code, VS Code, tmux, Starship y todo
lo demás son integraciones opcionales sobre un núcleo que no depende de
ninguna de ellas.

**Prioridades, en orden:** seguridad → no perder trabajo → compatibilidad
Linux → funcionar bien en 32GB → Claude Code opcional → libertad de editor →
buen soporte de Git → simplicidad → facilidad de distribución →
mantenibilidad.

---

## 2. Decisiones técnicas confirmadas

| Decisión | Elección | Motivo |
|---|---|---|
| Lenguaje del núcleo | **Rust** | Binario estático, sin runtime, portable a musl (Alpine), reutilizable como motor de una futura app |
| Modo de almacenamiento | **v1 = USB, v2 = OS local, mismo core** | Un solo binario y un solo set de comandos; la versión define el modo por defecto en `init`, no el código |
| Filesystem en v1 (USB) | **Btrfs** | Permisos Unix completos, symlinks, snapshots y checksums nativos. No aplica en v2 |
| Límite de tmpfs | **Calculado dinámicamente según RAM disponible, tope distinto por versión** | Ver fórmula en §5 — evita sobrecargar el sistema sin importar cuánta RAM tenga la máquina |
| Repos | **Bare repo + `git worktree`** | Mecanismo nativo de Git para múltiples ramas simultáneas sin duplicar `.git` |
| Almacenamiento temporal | **tmpfs con fallback a disco** | `$XDG_RUNTIME_DIR/devbox` primero; fallback documentado si no hay RAM suficiente |
| Configuración | **TOML** | Legible, buen soporte en Rust (`serde` + `toml`) |
| Sesiones | **tmux como adaptador opcional** | El núcleo abre procesos directamente; tmux es una capa encima, reemplazable por zellij después |
| Prompt | **Starship como adaptador opcional** | Detecta si está instalado; config propia y portable, activada solo por sesión |
| Distribución | **Repo Git + `cargo build` / `install.sh`, sin Nix flake** | `git clone` en cualquier máquina con toolchain de Rust, compilar, copiar binario. Sin empaquetado especial en v1 |
| Sandboxing de scripts | **Diferido a fase 2** | No entra en el MVP; se documenta como pendiente, no se implementa aún |

---

## 3. Riesgos identificados y mitigación

| Riesgo | Impacto | Mitigación |
|---|---|---|
| Corte de energía / desconexión a mitad de escritura | Corrupción de metadata o repo bare | Escrituras atómicas (temp file + rename), journal de operación en curso |
| Mismo USB montado en dos máquinas a la vez | Dos procesos operando el mismo bare repo | Lock file con PID + hostname, detección y limpieza de lock huérfano |
| tmpfs lleno en máquina con poca RAM | Build falla a mitad, riesgo de pérdida de trabajo | Límite configurable + advertencias en 70%/90%, fallback a disco autorizado por el usuario |
| Monorepo grande o repo con Git LFS | Revienta el presupuesto de tmpfs sin avisar | Partial clone / sparse-checkout por defecto, advertencia antes de fetch si detecta LFS |
| Desgaste de escritura de la USB (flash) | Vida útil reducida | Minimizar escrituras a la USB, todo lo pesado va a tmpfs, sin `git gc` agresivo automático |
| Script de instalación de repo no confiable | Ejecución de código arbitrario | Confirmación explícita en primera ejecución (sandboxing real queda para fase 2) |
| Editor/Claude Code/tmux/Starship no instalados | Bloqueo funcional | El núcleo funciona sin ninguno de ellos — degradar, nunca fallar |

---

## 4. Arquitectura del workspace (Rust)

```
devbox/
├── crates/
│   ├── devbox-core/        # storage, git, worktrees, tmpfs, cachés,
│   │                        # seguridad, config, identidad de unidad. Sin UI.
│   ├── devbox-cli/          # binario delgado — parsea comandos, llama al core
│   └── devbox-adapters/     # editores, tmux, Claude Code, Starship, plugins
├── docs/
├── tests/
│   ├── integration/         # USB simulada, tmpfs real/ausente, distro matrix
│   └── fixtures/
└── install.sh
```

Regla clave: **`devbox-core` no importa nada de `devbox-cli` ni de
`devbox-adapters`.** Todo lo opcional es una capa encima, nunca al revés —
esto es lo que permite añadir una GUI el día de mañana sin tocar el motor.

---

## 5. Identidad y modos de almacenamiento (v1 vs v2)

Un mismo core, dos versiones seleccionadas en `devbox init`:

**v1 — modo USB** (`devbox init --usb`):
- Genera `.devbox-identity` en la raíz de la USB: UUID propio + UUID del
  filesystem Btrfs + timestamp de creación.
- Cada comando valida, antes de tocar nada: (a) que el punto de montaje
  actual corresponde al UUID registrado, (b) que `.devbox-identity` existe y
  es legible, (c) que el filesystem es Btrfs. Si algo no coincide, Devbox se
  detiene con un error claro.
- **Límite de tmpfs calculado según RAM disponible** (fórmula abajo), con un
  **tope adicional conservador** propio de v1 pensado para el presupuesto de
  una USB de 32GB — se usa el menor de los dos valores.

**v2 — modo OS** (`devbox init --local [ruta]`):
- Crea la misma estructura de carpetas (§6) en una ruta local — por defecto
  algo como `~/.local/share/devbox` (XDG).
- No requiere Btrfs ni valida UUID de dispositivo removible; solo valida que
  la ruta exista, sea escribible y contenga una estructura Devbox válida.
- **Límite de tmpfs calculado según RAM disponible** (fórmula abajo), sin el
  tope adicional de v1 — el único límite real es el que la RAM del sistema
  permite con seguridad.

El resto del comportamiento (bare repos, worktrees efímeros, comandos,
seguridad) es **idéntico entre v1 y v2** — no es una versión reducida, es el
mismo core con otro perfil de storage y otro tope adicional.

Si no se pasa `--usb` ni `--local`, `devbox init` detecta si la ruta actual
está en un dispositivo removible y sugiere la versión correspondiente, pero
siempre pide confirmación explícita antes de decidir.

**Fórmula del límite dinámico de tmpfs (aplica a v1 y v2):**

```
ram_total       = RAM total del sistema
ram_disponible  = RAM libre en el momento de abrir el proyecto
reserva_minima  = max(2 GB, 20% de ram_total)   # nunca tocable, para que el OS no sufra

limite_calculado = min(
    50% de ram_total,
    ram_disponible - reserva_minima
)

limite_v1 = min(limite_calculado, tope_fijo_v1)   # tope_fijo_v1 ~ presupuesto de USB
limite_v2 = limite_calculado                        # sin tope adicional
```

- Se recalcula en cada `devbox open` (la RAM disponible cambia entre
  sesiones), no una sola vez al instalar.
- Advertencias en 70% y 90% del límite vigente, en ambas versiones.
- Configurable por el usuario en `config/global.toml` o por proyecto — la
  fórmula es el valor por defecto, no un techo absoluto que no se pueda
  ajustar.
- Si `limite_calculado` da negativo o menor a un mínimo utilizable (p. ej.
  512MB), Devbox avisa que no hay RAM suficiente para modo tmpfs y ofrece el
  fallback a disco documentado en §3.

---

## 6. Estructura del storage

Esta estructura es **idéntica en v1 (USB) y v2 (OS)** — lo único que cambia
entre una y otra es la validación de identidad y el límite de tmpfs por
defecto (§5), no la organización de carpetas:

```
<raíz del storage>/            # raíz de la USB, o ~/.local/share/devbox en modo local
├── .devbox-identity           # solo en modo USB
├── repos/                    # bare repositories
├── config/
│   ├── global.toml
│   ├── projects/<nombre>.toml
│   └── starship/devbox.toml  # config de Starship, portable, opcional
├── claude/                   # config opcional y portable de Claude Code
├── cache/
│   ├── npm/ pnpm/ pip/ cargo/ ...
├── metadata/                 # estado de worktrees, sesiones, locks
├── logs/                     # rotados, limitados en tamaño
├── secrets/                  # cifrado (age/gpg), nunca texto plano
└── backups/                  # snapshots opcionales de metadata/config
```

Temporal (fuera de la USB, nunca persiste):
```
$XDG_RUNTIME_DIR/devbox/
├── worktrees/<proyecto>/<rama>/
├── deps/                      # node_modules, .venv, target, dist, .next...
└── locks/
```

---

## 7. Gestión de Git

Distinciones que el core debe respetar siempre (nunca fusionarlas):

| Acción | Qué hace | Qué NO hace |
|---|---|---|
| **Cerrar** (`close`) | Termina la sesión de trabajo, deja el working tree como está | No borra nada |
| **Finalizar** (`finish`) | Commit y push asistidos (opcionales), luego cierra | No borra el working tree salvo que se confirme |
| **Descartar** (`discard`) | Elimina el working tree y sus cambios sin commitear | Requiere confirmación explícita o `--yes` |
| **Eliminar** | Borra worktree + referencia de rama | Nunca si hay commits locales sin push, salvo confirmación explícita |
| **Limpiar** (`clean`/`gc`) | Purga metadata huérfana, cachés, worktrees ya eliminados en disco | No toca commits ni ramas |
| **Reparar** (`repair`) | Corrige metadata de worktrees, relinkea referencias rotas | Nunca borra datos, solo corrige punteros |

Regla dura: **nunca se borra un worktree con cambios sin commit, archivos no
rastreados o commits sin push**, salvo `discard`/`--yes` explícito.

Operaciones soportadas: clone bare, detección de rama principal, creación y
eliminación de worktree por rama, múltiples ramas simultáneas, fetch, pull,
commit/push asistido, tags, status, detección de untracked/uncommitted/unpushed,
reparación de worktrees, limpieza de metadata, GC controlado (nunca automático
y agresivo).

---

## 8. Referencia de comandos

| Comando | Función | Confirmación |
|---|---|---|
| `devbox init` | Inicializa el storage: `--usb` (v1) o `--local [ruta]` (v2) | — |
| `devbox doctor` | Diagnóstico completo, ver §12 | — |
| `devbox clone <url> [nombre]` | Clona como bare repo | — |
| `devbox open <proyecto> [rama]` | Crea/reutiliza worktree y entra a sesión | — |
| `devbox use <proyecto>` | Cambia el proyecto activo en la sesión actual | — |
| `devbox list` | Lista proyectos, ramas y worktrees activos | — |
| `devbox status <proyecto>` | Estado de Git: cambios, untracked, unpushed | — |
| `devbox fetch <proyecto>` | Fetch del remoto | — |
| `devbox branch <proyecto> <rama>` | Crea worktree para una rama nueva | — |
| `devbox editor <proyecto> [editor]` | Abre el proyecto con el editor configurado o indicado | — |
| `devbox claude <proyecto>` | Abre Claude Code en el working tree, si está instalado | — |
| `devbox terminal <proyecto>` | Abre terminal (con Starship si aplica) en el working tree | — |
| `devbox finish <proyecto>` | Commit/push asistidos + cierre | Sí, para push |
| `devbox close <proyecto>` | Cierra sesión sin tocar el working tree | — |
| `devbox discard <proyecto>` | Elimina working tree y cambios | **Sí, siempre** |
| `devbox close-all` | Cierra todas las sesiones activas | — |
| `devbox disk` | Uso de espacio en USB y tmpfs | — |
| `devbox cache` | Ver/gestionar cachés por gestor de paquetes | Para limpieza |
| `devbox clean` | Limpia metadata huérfana y worktrees ya eliminados | — |
| `devbox gc` | Garbage collection controlado de repos | Sí |
| `devbox repair` | Repara metadata/referencias rotas | — |
| `devbox auth` | Gestión de credenciales (Git, tokens) | Para guardar secretos |
| `devbox eject` | Desmontaje seguro, ver §13 | — |
| `devbox config` | Ver/editar configuración global o por proyecto | — |

Todos los comandos destructivos aceptan `--yes` únicamente para
automatización explícita; sin esa flag, siempre preguntan.

Salida: texto legible por humanos por defecto, `--json` opcional para
automatización, y códigos de salida consistentes (0 éxito, distintos códigos
para: error de validación, error de identidad de USB, error de Git, error de
espacio, cancelado por el usuario).

---

## 9. Configuración por proyecto (`config/projects/<nombre>.toml`)

Campos soportados: nombre, editor preferido, uso de tmux (bool), apertura
automática de Claude Code (bool), gestor de paquetes, comandos de
install/dev/test/lint/build, puertos, servicios, límite de tmpfs propio,
variables requeridas, comandos permitidos, comandos que requieren
confirmación.

Regla: **la primera vez que se abre un repo no confiable con comandos
definidos en su config, Devbox pide confirmación antes de ejecutarlos.**

---

## 10. Editores

Detección automática de: micro, vim, nvim, emacs, helix, code, codium,
antigravity, y editores configurados manualmente por el usuario.

Prioridad de resolución (de más a menos específico): editor temporal de la
sesión → editor por rama → editor por proyecto → editor global → si ninguno
está definido ni instalado, Devbox sigue funcionando desde la terminal.

Devbox nunca instala un editor automáticamente.

---

## 11. Claude Code (integración opcional)

- Detecta instalación y versión; detecta autenticación cuando es posible.
- Se abre dentro del working tree, respetando `CLAUDE.md` y `.claude/` del
  proyecto tal cual están.
- Funciona sin cuenta de Anthropic si el usuario no la tiene configurada; si
  no está instalado, Devbox solo indica que la integración está deshabilitada
  y continúa.
- No usa `--dangerously-skip-permissions` por defecto ni ningún modo
  peligroso automáticamente.
- Configuración separada: global vs. por proyecto; ubicación portable en
  `claude/` dentro de la USB, opcional.
- No guarda tokens sin consentimiento explícito, no modifica config de
  Claude Code sin avisar.
- Puede abrirse dentro de una sesión tmux o fuera de ella, según prefiera el
  usuario.

---

## 12. Tmux (opcional)

Si está disponible: sesión por proyecto, sesión por rama, ventanas para
shell/servidor/logs/editor/Claude Code, recuperación de sesión, cierre
seguro. Si no está disponible: Devbox abre una terminal normal y avisa que
la administración avanzada de sesiones no está activa. La interfaz de
"sesión" en el core debe quedar lo bastante genérica para permitir un
adaptador de zellij después sin tocar el núcleo.

---

## 13. Starship (opcional)

- Detecta si `starship` está instalado; si no, no cambia nada.
- Config propia en `config/starship/devbox.toml`, portable en la USB.
- Se activa solo para la sesión del proyecto vía `STARSHIP_CONFIG`, sin
  tocar la config global del usuario ni sus dotfiles.
- Muestra: proyecto activo, rama de Git, % de uso del tmpfs, y una señal
  visual distinta (color/ícono) que deje claro que el directorio actual es
  un working tree efímero.

---

## 14. Cachés

Cachés configurables por gestor de paquetes: npm, pnpm, yarn, pip, Composer,
Cargo, Go, NuGet, herramientas de compilación. Persistentes opcionalmente;
las dependencias instaladas dentro de un proyecto siguen siendo temporales
por defecto. Incluye: tamaño máximo, limpieza por antigüedad, limpieza
manual, visualización de uso, exclusión de cachés concretas, configuración
por proyecto.

---

## 15. Seguridad

- Soporte documentado para cifrado a nivel de disco además de Btrfs.
- Separación estricta entre datos y secretos; secretos cifrados (age/gpg),
  nunca texto plano.
- Protección de llaves SSH y credenciales de GitHub/Claude Code/MCP.
- No ejecuta scripts de terceros automáticamente.
- Confirmación obligatoria para: push forzado, `reset --hard`, borrado de
  repositorios, cualquier operación marcada como destructiva.
- Sin privilegios root para operación normal.
- Registro de acciones importantes sin registrar secretos.

---

## 16. Diagnóstico y recuperación (`devbox doctor`)

Detecta: USB incorrecta, unidad no montada, espacio insuficiente, tmpfs
lleno, worktrees huérfanos, sesiones tmux inexistentes, metadata
desactualizada, repos corruptos, commits sin push, configuración inválida,
herramientas faltantes (editor, Claude Code, tmux, Starship), cachés
excesivas, problemas de permisos, errores de autenticación, desconexiones
previas. Ofrece acciones de reparación pero **nunca las ejecuta
automáticamente si pueden borrar datos** — siempre presenta la opción y pide
confirmación.

---

## 17. Desmontaje seguro (`devbox eject`)

1. Detectar proyectos activos.
2. Mostrar cambios pendientes.
3. Mostrar commits sin push.
4. Mostrar procesos activos.
5. Cerrar sesiones.
6. Detener servicios.
7. Limpiar o conservar working trees según decisión del usuario.
8. Sincronización de escritura (`sync`).
9. Desmontar la USB si es posible.
10. Informar si ya se puede retirar; si no, explicar qué proceso la mantiene
    ocupada.

---

## 18. Funcionalidades adicionales acordadas (fuera del MVP, fase 2)

- Plantillas de proyecto (`devbox new`).
- Workspaces multi-repo (varios repos como un proyecto lógico).
- Snapshots rápidos del working tree (checkpoint fuera de Git).
- Detección automática de stack (package.json, Cargo.toml, go.mod → sugiere
  comandos).
- Detección de conflicto de puertos entre proyectos abiertos simultáneamente.
- Store de dependencias tipo pnpm (content-addressable) para reducir
  escritura en la USB.
- Limpieza automática por antigüedad (TTL) de worktrees inactivos, siempre
  con confirmación.
- Time tracking por proyecto/sesión.
- Notificaciones de escritorio al terminar procesos largos en tmux.
- Sandboxing de scripts de instalación (bubblewrap/firejail).

Ninguna de estas bloquea el MVP; se documentan para no perderlas de vista.

---

## 19. Estrategia de testing

Matriz mínima: Arch, Fedora, Debian, systemd y no-systemd, USB real y
directorio simulado como storage, tmpfs real y ausente, tmux ausente,
Claude Code ausente, editor ausente, repos con cambios/commits sin push,
desconexión simulada durante clone y durante creación de worktree, falta de
espacio, permisos insuficientes, rutas con espacios, nombres Unicode,
múltiples ramas y repos simultáneos, ciclo completo de cierre seguro y
recuperación tras interrupción.

---

## 20. Documentación requerida

Qué es Devbox y qué problemas resuelve, arquitectura, instalación,
configuración inicial, uso desde USB y sin USB, clonado, apertura de
proyectos, uso con cada editor soportado, uso opcional con Claude Code,
tmux y Starship, manejo de cachés, seguridad, recuperación, desmontaje,
solución de problemas, contribución, releases, compatibilidad por distro.

---

## 21. Requisitos de calidad

Código modular, manejo estricto de errores, validación de entrada, rutas
absolutas seguras, compatibilidad con espacios y caracteres especiales, logs
legibles, mensajes de error útiles, salida humana + JSON opcional, códigos
de salida consistentes, configuración validada, pruebas automatizadas,
documentación, versionado, changelog, licencia open source, política de
seguridad, sin telemetría por defecto, sin enviar datos a ningún servidor,
sin dependencias obligatorias de servicios externos.

---

## 22. MVP — comandos mínimos para el primer release

`init`, `doctor`, `clone`, `open`, `status`, `finish`, `close`, `discard`,
`list`, `editor`, `disk`, `eject`.

Recomendación de orden: primero **v1 (`--usb`)**, porque es el modo con más
restricciones (identidad de dispositivo, límite de tmpfs conservador,
validación de Btrfs) — si el core resiste ese caso más exigente, **v2
(`--local`)** sale casi gratis encima, ya que es el mismo código con menos
validaciones y un límite más generoso. El resto de comandos (§8), cachés
avanzadas, tmux multi-ventana, Claude Code, Starship y las funcionalidades
de §18 se agregan una vez que el flujo básico "clonar → trabajar → cerrar
sin perder nada" esté sólido en ambas versiones, probado en al menos Arch,
Debian y una distro sin systemd.

---

## 23. Fuera de alcance en este documento

- **v3** (app visual, GUI) — se retoma en documento aparte. A diferencia de
  v1 y v2, la v3 **no tendrá modo USB portátil en absoluto**: es
  exclusivamente para instalarse en el sistema operativo. La portabilidad
  vía USB (v1) y el modo OS con límites libres (v2) son características de
  la línea CLI, no de la GUI.
- Sandboxing real de scripts — decidido diferir a fase 2.
- Sync de configuración entre múltiples USBs.
