//! Detección y resolución de editor (§10). Devbox nunca instala un editor.

use devbox_core::util::which;

/// Editores conocidos, en orden de preferencia por defecto cuando el usuario
/// no configuró ninguno.
pub const KNOWN: &[&str] = &[
    "micro", "hx", "helix", "nvim", "vim", "code", "codium", "antigravity", "emacs",
];

/// Editores detectados en el sistema.
pub fn detected() -> Vec<String> {
    KNOWN
        .iter()
        .filter(|e| which(e).is_some())
        .map(|e| e.to_string())
        .collect()
}

/// Resuelve el editor a usar según la prioridad de §10 (de más a menos
/// específico). `session`/`project`/`global` son overrides configurados; se
/// devuelve el primero que además esté instalado, y si ninguno lo está, el
/// primer conocido detectado. `None` = no hay editor -> seguir en terminal.
pub fn resolve(
    session: Option<&str>,
    project: Option<&str>,
    global: Option<&str>,
) -> Option<String> {
    for cand in [session, project, global].into_iter().flatten() {
        if which(cand).is_some() {
            return Some(cand.to_string());
        }
    }
    detected().into_iter().next()
}
