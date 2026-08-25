//! Diagnóstico (§16). Detecta problemas y propone acciones, pero nunca
//! ejecuta reparaciones destructivas por su cuenta.

use crate::error::Result;
use crate::mem::{self, MemInfo, Mode};
use crate::storage::Storage;
use crate::util::{human_bytes, which};
use crate::{git, project};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: String,
    pub severity: Severity,
    pub detail: String,
    /// Acción sugerida (nunca ejecutada automáticamente si borra datos).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

impl Check {
    fn ok(name: &str, detail: impl Into<String>) -> Check {
        Check { name: name.into(), severity: Severity::Ok, detail: detail.into(), suggestion: None }
    }
    fn warn(name: &str, detail: impl Into<String>, sug: impl Into<String>) -> Check {
        Check {
            name: name.into(),
            severity: Severity::Warn,
            detail: detail.into(),
            suggestion: Some(sug.into()),
        }
    }
    fn error(name: &str, detail: impl Into<String>, sug: impl Into<String>) -> Check {
        Check {
            name: name.into(),
            severity: Severity::Error,
            detail: detail.into(),
            suggestion: Some(sug.into()),
        }
    }
}

/// Corre el diagnóstico completo sobre un storage abierto.
pub fn run(storage: &Storage) -> Result<Vec<Check>> {
    let mut checks = Vec::new();

    // Herramienta base.
    if git::available() {
        checks.push(Check::ok("git", "git disponible en PATH"));
    } else {
        checks.push(Check::error("git", "git no está instalado", "instalá git; es requerido"));
    }

    // Identidad / modo.
    let mode = storage.mode()?;
    checks.push(Check::ok(
        "identidad",
        format!("modo {:?}, uuid {}", mode, storage.identity.uuid),
    ));

    // tmpfs / RAM.
    match MemInfo::read() {
        Ok(m) => {
            let global = storage.global_config().unwrap_or_default();
            let limit = mem::compute_limit(m, mode, global.tmpfs_limit_bytes);
            if limit.too_small {
                checks.push(Check::warn(
                    "tmpfs",
                    format!(
                        "límite calculado {} < mínimo utilizable; poca RAM libre",
                        human_bytes(limit.bytes)
                    ),
                    "cerrá aplicaciones o autorizá fallback a disco",
                ));
            } else {
                checks.push(Check::ok(
                    "tmpfs",
                    format!(
                        "límite {} (total {}, disp {})",
                        human_bytes(limit.bytes),
                        human_bytes(m.total),
                        human_bytes(m.available)
                    ),
                ));
            }
        }
        Err(e) => checks.push(Check::warn("tmpfs", format!("no se pudo leer RAM: {e}"), "verificá /proc/meminfo")),
    }

    // Runtime dir escribible.
    let rt = storage.runtime_root();
    match std::fs::create_dir_all(rt.join("locks")) {
        Ok(_) => checks.push(Check::ok("runtime", format!("tmpfs en {}", rt.display()))),
        Err(e) => checks.push(Check::error(
            "runtime",
            format!("no se puede escribir el dir temporal {}: {e}", rt.display()),
            "revisá XDG_RUNTIME_DIR o permisos",
        )),
    }

    // Worktrees huérfanos (metadata apunta a rutas que ya no existen).
    let mut orphans = 0;
    if let Ok(projects) = storage.list_projects() {
        for p in &projects {
            if let Ok(meta) = project::load_meta(storage, p) {
                for wt in &meta.worktrees {
                    if !wt.path.exists() {
                        orphans += 1;
                    }
                }
            }
        }
        checks.push(Check::ok("proyectos", format!("{} proyecto(s)", projects.len())));
    }
    if orphans > 0 {
        checks.push(Check::warn(
            "worktrees",
            format!("{orphans} worktree(s) huérfano(s) en metadata"),
            "corré `devbox clean` para reconciliar",
        ));
    }

    // Herramientas opcionales — degradan, no fallan (§3).
    for (tool, label) in [
        ("tmux", "sesiones avanzadas"),
        ("starship", "prompt"),
        ("claude", "Claude Code"),
    ] {
        match which(tool) {
            Some(_) => checks.push(Check::ok(tool, format!("{label} disponible"))),
            None => checks.push(Check::ok(tool, format!("{label} no instalado (opcional)"))),
        }
    }

    // Editor: al menos uno detectable.
    let editors = ["micro", "hx", "nvim", "vim", "code", "codium", "emacs", "helix"];
    let found: Vec<&str> = editors.iter().copied().filter(|e| which(e).is_some()).collect();
    if found.is_empty() {
        checks.push(Check::warn(
            "editor",
            "ningún editor conocido detectado",
            "Devbox igual funciona desde la terminal",
        ));
    } else {
        checks.push(Check::ok("editor", format!("detectados: {}", found.join(", "))));
    }

    let _ = Mode::Local; // referencia para evitar warning si no se usa.
    Ok(checks)
}

pub fn worst(checks: &[Check]) -> Severity {
    if checks.iter().any(|c| c.severity == Severity::Error) {
        Severity::Error
    } else if checks.iter().any(|c| c.severity == Severity::Warn) {
        Severity::Warn
    } else {
        Severity::Ok
    }
}
