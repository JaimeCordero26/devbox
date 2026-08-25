//! Operaciones de alto nivel sobre proyectos: abrir, cerrar, descartar,
//! finalizar (§7, §8). Coordina git, worktrees efímeros, locks y metadata.

use crate::error::{DevboxError, Result};
use crate::storage::Storage;
use crate::util::{self, atomic_write};
use crate::{git, lock};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Metadata persistente de un proyecto (§6, `metadata/projects/<n>.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub name: String,
    pub url: Option<String>,
    pub default_branch: Option<String>,
    /// Worktrees efímeros conocidos (pueden haber desaparecido si tmpfs se
    /// limpió; `clean`/`repair` reconcilian).
    pub worktrees: Vec<WorktreeMeta>,
    /// Tiempo acumulado de sesiones ya cerradas, en segundos (§18: time
    /// tracking). Las sesiones abiertas se suman en vivo con `opened_at`.
    #[serde(default)]
    pub accumulated_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeMeta {
    pub branch: String,
    pub path: PathBuf,
    pub opened_at: u64,
}

impl ProjectMeta {
    fn find(&self, branch: &str) -> Option<&WorktreeMeta> {
        self.worktrees.iter().find(|w| w.branch == branch)
    }
    fn remove(&mut self, branch: &str) {
        self.worktrees.retain(|w| w.branch != branch);
    }
    fn upsert(&mut self, wt: WorktreeMeta) {
        self.remove(&wt.branch);
        self.worktrees.push(wt);
    }
}

pub fn load_meta(storage: &Storage, project: &str) -> Result<ProjectMeta> {
    let path = storage.project_meta_path(project);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| DevboxError::other(format!("metadata inválida de {project}: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ProjectMeta {
            name: project.to_string(),
            ..Default::default()
        }),
        Err(e) => Err(DevboxError::io(&path, e)),
    }
}

pub fn save_meta(storage: &Storage, meta: &ProjectMeta) -> Result<()> {
    let path = storage.project_meta_path(&meta.name);
    let text = serde_json::to_vec_pretty(meta)
        .map_err(|e| DevboxError::other(format!("serializar metadata: {e}")))?;
    atomic_write(&path, &text)
}

/// Resultado de abrir un proyecto.
pub struct Opened {
    pub project: String,
    pub branch: String,
    pub worktree: PathBuf,
    /// True si el worktree ya existía y se reutilizó.
    pub reused: bool,
}

/// Clona un repo como bare (§8 `clone`).
pub fn clone(storage: &Storage, url: &str, name: Option<&str>) -> Result<String> {
    if !git::available() {
        return Err(DevboxError::MissingTool("git".into()));
    }
    let project = match name {
        Some(n) => n.to_string(),
        None => derive_name(url),
    };
    util::validate_name(&project)?;

    let bare = storage.bare_path(&project);
    if bare.exists() {
        return Err(DevboxError::Validation(format!(
            "el proyecto '{project}' ya existe"
        )));
    }
    git::clone_bare(url, &bare)?;
    let default = git::default_branch(&bare).ok();

    let meta = ProjectMeta {
        name: project.clone(),
        url: Some(url.to_string()),
        default_branch: default,
        worktrees: Vec::new(),
        accumulated_secs: 0,
    };
    save_meta(storage, &meta)?;
    Ok(project)
}

/// Abre (crea o reutiliza) un worktree para `branch` y adquiere el lock del
/// proyecto (§8 `open`). El lock se libera cuando el `LockGuard` retornado se
/// dropea — la capa CLI lo mantiene vivo mientras dura la operación.
pub fn open(
    storage: &Storage,
    project: &str,
    branch: Option<&str>,
) -> Result<(Opened, lock::LockGuard)> {
    util::validate_name(project)?;
    let bare = storage.bare_path(project);
    if !bare.exists() {
        return Err(DevboxError::Validation(format!(
            "no existe el proyecto '{project}'; usá `devbox clone` primero"
        )));
    }

    storage.ensure_runtime_dirs()?;
    let guard = lock::acquire(&storage.locks_dir(), project)?;

    let mut meta = load_meta(storage, project)?;
    let default = match &meta.default_branch {
        Some(b) => b.clone(),
        None => {
            let d = git::default_branch(&bare)?;
            meta.default_branch = Some(d.clone());
            d
        }
    };
    let branch = branch.unwrap_or(&default).to_string();
    util::validate_name_branch(&branch)?;

    let wt = storage.worktree_path(project, &branch);
    let reused = wt.exists() && meta.find(&branch).is_some();

    if !reused {
        git::add_worktree(&bare, &wt, &branch, &default)?;
        meta.upsert(WorktreeMeta {
            branch: branch.clone(),
            path: wt.clone(),
            opened_at: util::now_unix(),
        });
        save_meta(storage, &meta)?;
    }

    Ok((
        Opened {
            project: project.to_string(),
            branch,
            worktree: wt,
            reused,
        },
        guard,
    ))
}

/// Cierra la sesión sin tocar el working tree (§7 `close`). Como los worktrees
/// viven en tmpfs y no hay proceso de sesión persistente en el MVP, cerrar es
/// principalmente liberar el lock (que ocurre al dropear el guard) — el
/// worktree se deja tal cual.
pub fn close(_storage: &Storage, _project: &str) -> Result<()> {
    // No-op explícito: el lock se libera al soltar el guard en la CLI.
    Ok(())
}

/// Descarta el working tree y sus cambios (§7 `discard`). DESTRUCTIVO: la CLI
/// debe haber confirmado o recibido `--yes` antes de llamar aquí.
pub fn discard(storage: &Storage, project: &str, branch: Option<&str>) -> Result<PathBuf> {
    let bare = storage.bare_path(project);
    let mut meta = load_meta(storage, project)?;
    let branch = match branch {
        Some(b) => b.to_string(),
        None => meta
            .default_branch
            .clone()
            .ok_or_else(|| DevboxError::Validation("no se especificó rama a descartar".into()))?,
    };
    let wt = storage.worktree_path(project, &branch);

    // Antes de soltar el worktree, contabilizar el tiempo de esta sesión (§18).
    if let Some(w) = meta.find(&branch) {
        meta.accumulated_secs += util::now_unix().saturating_sub(w.opened_at);
    }

    if wt.exists() {
        // force: discard borra cambios a propósito.
        git::remove_worktree(&bare, &wt, true)?;
    } else {
        // El directorio ya no está (tmpfs limpiado); solo podar referencias.
        git::prune_worktrees(&bare)?;
    }
    meta.remove(&branch);
    save_meta(storage, &meta)?;
    Ok(wt)
}

/// Reporte de tiempo trabajado por proyecto (§18: time tracking).
#[derive(Debug, Clone, serde::Serialize)]
pub struct TimeReport {
    pub project: String,
    /// Segundos de sesiones abiertas ahora mismo (now - opened_at por worktree vivo).
    pub live_secs: u64,
    /// Segundos acumulados de sesiones ya cerradas/descartadas.
    pub accumulated_secs: u64,
    /// Total = vivo + acumulado.
    pub total_secs: u64,
    /// Worktrees abiertos ahora mismo.
    pub open_worktrees: usize,
}

/// Calcula el reporte de tiempo para un proyecto.
pub fn time_report(storage: &Storage, project: &str) -> Result<TimeReport> {
    let meta = load_meta(storage, project)?;
    let now = util::now_unix();
    let mut live = 0u64;
    let mut open = 0usize;
    for w in &meta.worktrees {
        if w.path.exists() {
            open += 1;
            live += now.saturating_sub(w.opened_at);
        }
    }
    Ok(TimeReport {
        project: project.to_string(),
        live_secs: live,
        accumulated_secs: meta.accumulated_secs,
        total_secs: live + meta.accumulated_secs,
        open_worktrees: open,
    })
}

/// Formatea segundos como `Xh Ym Zs` compacto.
pub fn fmt_duration(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m}m {s}s")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

/// Resultado de `status` de un proyecto/rama.
pub fn status(storage: &Storage, project: &str, branch: Option<&str>) -> Result<git::WorktreeStatus> {
    let meta = load_meta(storage, project)?;
    let branch = match branch {
        Some(b) => b.to_string(),
        None => meta
            .default_branch
            .clone()
            .unwrap_or_else(|| "HEAD".into()),
    };
    let wt = storage.worktree_path(project, &branch);
    if !wt.exists() {
        return Err(DevboxError::Validation(format!(
            "no hay un worktree abierto para {project}@{branch}"
        )));
    }
    git::status(&wt)
}

/// Uso de espacio: tamaño del worktree y total de tmpfs de Devbox (§8 `disk`).
pub fn worktree_size(path: &Path) -> u64 {
    dir_size(path)
}

/// Tamaño recursivo de un directorio en bytes. Ignora errores de entradas
/// individuales para no fallar por un symlink roto.
pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let entries = match std::fs::read_dir(path) {
        Ok(e) => e,
        Err(_) => return 0,
    };
    for entry in entries.flatten() {
        let meta = match std::fs::symlink_metadata(entry.path()) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.is_dir() {
            total += dir_size(&entry.path());
        } else {
            total += meta.len();
        }
    }
    total
}

/// Deriva un nombre de proyecto desde una URL de git.
fn derive_name(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    let last = trimmed.rsplit(['/', ':']).next().unwrap_or(trimmed);
    last.trim_end_matches(".git").to_string()
}
