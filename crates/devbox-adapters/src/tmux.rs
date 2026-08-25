//! Adaptador tmux (§12). Interfaz de "sesión" genérica para permitir un
//! adaptador de zellij después sin tocar el core.

use devbox_core::util::which;

pub fn available() -> bool {
    which("tmux").is_some()
}

/// Nombre de sesión estable por proyecto/rama.
pub fn session_name(project: &str, branch: &str) -> String {
    format!("devbox-{}-{}", sanitize(project), sanitize(branch))
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect()
}
