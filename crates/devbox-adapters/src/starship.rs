//! Adaptador Starship (§13). Se activa solo por sesión vía STARSHIP_CONFIG,
//! sin tocar la config global del usuario.

use devbox_core::util::which;
use std::path::Path;

pub fn available() -> bool {
    which("starship").is_some()
}

/// Config de Starship portable por defecto. Muestra proyecto, rama y una
/// señal visual de que el directorio es un working tree efímero.
pub const DEFAULT_CONFIG: &str = r#"# Config Starship de Devbox — portable, activada solo por sesión.
add_newline = false
format = "$directory$git_branch$character"

[directory]
style = "bold yellow"
format = "[devbox:$path]($style) "

[git_branch]
symbol = " "
style = "bold purple"

[character]
success_symbol = "[≋](bold yellow)"
error_symbol = "[≋](bold red)"
"#;

/// Escribe la config por defecto si no existe.
pub fn ensure_config(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, DEFAULT_CONFIG)?;
    }
    Ok(())
}
