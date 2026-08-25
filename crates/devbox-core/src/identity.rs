//! Identidad y validación del storage (§5).
//!
//! v1 (USB): valida UUID de dispositivo, existencia de `.devbox-identity` y
//! que el filesystem sea Btrfs. v2 (local): valida solo que la ruta exista,
//! sea escribible y contenga una estructura Devbox válida.

use crate::error::{DevboxError, Result};
use crate::mem::Mode;
use crate::util::{self, run};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const IDENTITY_FILE: &str = ".devbox-identity";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    /// Versión del formato de identidad.
    pub version: u32,
    /// "usb" o "local".
    pub mode: String,
    /// UUID propio de este storage Devbox.
    pub uuid: String,
    /// Timestamp Unix de creación.
    pub created: u64,
    /// UUID del filesystem Btrfs subyacente (solo modo USB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs_uuid: Option<String>,
}

impl Identity {
    pub fn new(mode: Mode, fs_uuid: Option<String>) -> Identity {
        Identity {
            version: 1,
            mode: match mode {
                Mode::Usb => "usb".into(),
                Mode::Local => "local".into(),
            },
            uuid: uuid::Uuid::new_v4().to_string(),
            created: util::now_unix(),
            fs_uuid,
        }
    }

    pub fn mode(&self) -> Result<Mode> {
        match self.mode.as_str() {
            "usb" => Ok(Mode::Usb),
            "local" => Ok(Mode::Local),
            other => Err(DevboxError::Identity(format!("modo desconocido: {other}"))),
        }
    }

    pub fn load(root: &Path) -> Result<Identity> {
        let path = root.join(IDENTITY_FILE);
        let text = std::fs::read_to_string(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                DevboxError::Identity(format!(
                    "no es un storage Devbox: falta {} en {}",
                    IDENTITY_FILE,
                    root.display()
                ))
            } else {
                DevboxError::io(&path, e)
            }
        })?;
        toml::from_str(&text)
            .map_err(|e| DevboxError::Identity(format!("{IDENTITY_FILE} inválido: {e}")))
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        let path = root.join(IDENTITY_FILE);
        let text = toml::to_string_pretty(self)
            .map_err(|e| DevboxError::other(format!("serializar identidad: {e}")))?;
        util::atomic_write(&path, text.as_bytes())
    }

    /// Validación completa antes de tocar el storage (§5).
    ///
    /// En USB comprueba filesystem Btrfs y coincidencia de UUID. En local solo
    /// exige que la estructura exista y sea escribible.
    pub fn validate(&self, root: &Path) -> Result<()> {
        if !root.exists() {
            return Err(DevboxError::Identity(format!(
                "la ruta del storage no existe: {}",
                root.display()
            )));
        }
        if !is_writable(root) {
            return Err(DevboxError::Identity(format!(
                "el storage no es escribible: {}",
                root.display()
            )));
        }
        match self.mode()? {
            Mode::Local => Ok(()),
            Mode::Usb => self.validate_usb(root),
        }
    }

    fn validate_usb(&self, root: &Path) -> Result<()> {
        let fstype = fs_type(root)?;
        if fstype != "btrfs" {
            return Err(DevboxError::Identity(format!(
                "el storage USB debe ser Btrfs, es {fstype} en {}",
                root.display()
            )));
        }
        let actual = fs_uuid(root)?;
        match &self.fs_uuid {
            Some(expected) if expected == &actual => Ok(()),
            Some(expected) => Err(DevboxError::Identity(format!(
                "UUID de filesystem no coincide: esperado {expected}, montado {actual}. \
                 ¿USB equivocada?"
            ))),
            None => Err(DevboxError::Identity(
                "identidad USB sin fs_uuid registrado; re-inicializá con `devbox init --usb`"
                    .into(),
            )),
        }
    }
}

fn is_writable(path: &Path) -> bool {
    // best-effort: intenta crear y borrar un archivo oculto.
    let probe = path.join(".devbox-write-probe");
    match std::fs::write(&probe, b"") {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Tipo de filesystem del punto de montaje que contiene `path`, vía `findmnt`.
pub fn fs_type(path: &Path) -> Result<String> {
    let out = run(
        "findmnt",
        &["-n", "-o", "FSTYPE", "-T", &path.to_string_lossy()],
        None,
    )?;
    if !out.status.success() {
        return Err(DevboxError::Identity(format!(
            "no se pudo determinar el filesystem de {}",
            path.display()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// UUID del filesystem que contiene `path`, vía `findmnt`.
pub fn fs_uuid(path: &Path) -> Result<String> {
    let out = run(
        "findmnt",
        &["-n", "-o", "UUID", "-T", &path.to_string_lossy()],
        None,
    )?;
    if !out.status.success() {
        return Err(DevboxError::Identity(format!(
            "no se pudo determinar el UUID del filesystem de {}",
            path.display()
        )));
    }
    let uuid = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if uuid.is_empty() {
        return Err(DevboxError::Identity(
            "el filesystem no expone un UUID".into(),
        ));
    }
    Ok(uuid)
}

/// ¿La ruta parece estar en un dispositivo removible? Heurística para sugerir
/// modo en `init` sin flags (§5). No es autoritativa — solo una sugerencia.
pub fn looks_removable(path: &Path) -> bool {
    // Heurística barata: montado bajo /run/media, /media o /mnt.
    let s = path.to_string_lossy();
    s.starts_with("/run/media/") || s.starts_with("/media/") || s.starts_with("/mnt/")
}
