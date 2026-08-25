//! Lock por proyecto con PID + hostname y limpieza de locks huérfanos (§3).
//!
//! Mitiga el riesgo de "mismo USB montado en dos máquinas" y dos procesos
//! operando el mismo bare repo. El lock vive en tmpfs (`locks/`), así que un
//! reinicio limpio no deja locks colgados de sesiones muertas.

use crate::error::{DevboxError, Result};
use crate::util::{self, atomic_write, hostname};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockInfo {
    pub pid: u32,
    pub hostname: String,
    pub project: String,
    pub acquired: u64,
}

/// Guard RAII: mientras exista, el lock del proyecto es nuestro.
pub struct LockGuard {
    path: PathBuf,
    info: LockInfo,
}

impl LockGuard {
    pub fn info(&self) -> &LockInfo {
        &self.info
    }
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        // Solo borra si el lock sigue siendo nuestro (mismo PID+host).
        if let Ok(text) = std::fs::read_to_string(&self.path) {
            if let Ok(existing) = serde_json::from_str::<LockInfo>(&text) {
                if existing.pid == self.info.pid && existing.hostname == self.info.hostname {
                    let _ = std::fs::remove_file(&self.path);
                }
            }
        }
    }
}

/// Intenta adquirir el lock del proyecto. Si ya existe, decide si está vivo:
/// - mismo host y el PID sigue corriendo -> error `Locked`.
/// - mismo host y el PID ya no existe -> lock huérfano, se reclama.
/// - host distinto -> error `Locked` (no podemos verificar el PID remoto).
pub fn acquire(locks_dir: &PathBuf, project: &str) -> Result<LockGuard> {
    std::fs::create_dir_all(locks_dir).map_err(|e| DevboxError::io(locks_dir, e))?;
    let path = locks_dir.join(format!("{project}.lock"));
    let this_host = hostname();

    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(existing) = serde_json::from_str::<LockInfo>(&text) {
            let same_host = existing.hostname == this_host;
            if same_host && pid_alive(existing.pid) {
                return Err(DevboxError::Locked(format!(
                    "proyecto '{project}' en uso por PID {} en {}",
                    existing.pid, existing.hostname
                )));
            }
            if !same_host {
                return Err(DevboxError::Locked(format!(
                    "proyecto '{project}' bloqueado por otra máquina ({}); \
                     si estás seguro de que no está en uso, borrá {}",
                    existing.hostname,
                    path.display()
                )));
            }
            // same_host && !alive -> huérfano, se reclama silenciosamente.
        }
    }

    let info = LockInfo {
        pid: std::process::id(),
        hostname: this_host,
        project: project.to_string(),
        acquired: util::now_unix(),
    };
    let text = serde_json::to_vec_pretty(&info)
        .map_err(|e| DevboxError::other(format!("serializar lock: {e}")))?;
    atomic_write(&path, &text)?;
    Ok(LockGuard { path, info })
}

/// ¿Sigue vivo el proceso `pid`? Señal 0 con `kill` no envía nada, solo
/// chequea existencia/permisos.
fn pid_alive(pid: u32) -> bool {
    // /proc/<pid> es la vía más simple y sin unsafe en Linux.
    PathBuf::from(format!("/proc/{pid}")).exists()
}
