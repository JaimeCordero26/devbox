//! Adaptador Claude Code (§11). Integración opcional: detecta instalación,
//! nunca usa modos peligrosos por defecto, nunca guarda tokens sin consentir.

use devbox_core::util::{run, which};

pub fn available() -> bool {
    which("claude").is_some()
}

/// Versión reportada por el binario `claude`, si está disponible.
pub fn version() -> Option<String> {
    let out = run("claude", &["--version"], None).ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}
