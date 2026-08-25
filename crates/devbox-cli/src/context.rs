//! Localización del storage y utilidades de I/O de la CLI.

use devbox_core::{DevboxError, Result, Storage};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;

/// Puntero persistente al storage activo, para no re-pasar la ruta en cada
/// comando. Vive en `$XDG_CONFIG_HOME/devbox/current` (o `~/.config/...`).
fn pointer_path() -> Result<PathBuf> {
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
        if !x.is_empty() {
            return Ok(PathBuf::from(x).join("devbox/current"));
        }
    }
    let home = std::env::var_os("HOME")
        .ok_or_else(|| DevboxError::other("HOME no está definido"))?;
    Ok(PathBuf::from(home).join(".config/devbox/current"))
}

/// Guarda la ruta del storage como el activo (llamado por `init`).
pub fn set_current(root: &std::path::Path) -> Result<()> {
    let ptr = pointer_path()?;
    if let Some(parent) = ptr.parent() {
        std::fs::create_dir_all(parent).map_err(|e| DevboxError::io(parent, e))?;
    }
    devbox_core::util::atomic_write(&ptr, root.to_string_lossy().as_bytes())
}

/// Resuelve la raíz del storage con precedencia: flag `--storage` → env
/// `DEVBOX_STORAGE` → puntero persistente.
pub fn resolve_root(flag: Option<&str>) -> Result<PathBuf> {
    if let Some(f) = flag {
        return Ok(PathBuf::from(f));
    }
    if let Some(env) = std::env::var_os("DEVBOX_STORAGE") {
        if !env.is_empty() {
            return Ok(PathBuf::from(env));
        }
    }
    let ptr = pointer_path()?;
    match std::fs::read_to_string(&ptr) {
        Ok(s) => Ok(PathBuf::from(s.trim())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(DevboxError::Validation(
            "no hay un storage Devbox activo; corré `devbox init --local` o `--usb`".into(),
        )),
        Err(e) => Err(DevboxError::io(&ptr, e)),
    }
}

/// Abre el storage activo, validando identidad.
pub fn open_storage(flag: Option<&str>) -> Result<Storage> {
    let root = resolve_root(flag)?;
    Storage::open(&root)
}

/// Confirmación interactiva para operaciones destructivas (§8, §15).
///
/// - `--yes` (assume_yes) salta la pregunta.
/// - Sin TTY y sin `--yes`, se rechaza por seguridad (no adivinar consentimiento).
pub fn confirm(prompt: &str, assume_yes: bool) -> Result<()> {
    if assume_yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(DevboxError::Cancelled);
    }
    print!("{prompt} [y/N] ");
    std::io::stdout().flush().ok();
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| DevboxError::io("<stdin>", e))?;
    let ans = line.trim().to_lowercase();
    if ans == "y" || ans == "yes" || ans == "s" || ans == "si" || ans == "sí" {
        Ok(())
    } else {
        Err(DevboxError::Cancelled)
    }
}
