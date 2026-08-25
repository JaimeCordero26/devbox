//! Configuración global y por proyecto en TOML (§9).

use crate::error::{DevboxError, Result};
use crate::util;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Config global del storage (`config/global.toml`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalConfig {
    /// Editor por defecto si un proyecto no define el suyo.
    pub editor: Option<String>,
    /// Override del límite de tmpfs en bytes; `None` = usar la fórmula (§5).
    pub tmpfs_limit_bytes: Option<u64>,
    /// Usar tmux como adaptador de sesiones cuando esté disponible.
    pub use_tmux: bool,
    /// Abrir Claude Code automáticamente al abrir un proyecto.
    pub auto_claude: bool,
    /// Cachés de gestores de paquetes que se persisten (§14).
    pub persistent_caches: Vec<String>,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        GlobalConfig {
            editor: None,
            tmpfs_limit_bytes: None,
            use_tmux: false,
            auto_claude: false,
            persistent_caches: vec![
                "npm".into(),
                "pnpm".into(),
                "pip".into(),
                "cargo".into(),
            ],
        }
    }
}

impl GlobalConfig {
    pub fn load(path: &Path) -> Result<GlobalConfig> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .map_err(|e| DevboxError::Validation(format!("global.toml inválido: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(GlobalConfig::default()),
            Err(e) => Err(DevboxError::io(path, e)),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string_pretty(self)
            .map_err(|e| DevboxError::other(format!("serializar global.toml: {e}")))?;
        util::atomic_write(path, text.as_bytes())
    }
}

/// Config por proyecto (`config/projects/<nombre>.toml`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectConfig {
    pub name: String,
    pub editor: Option<String>,
    pub use_tmux: Option<bool>,
    pub auto_claude: Option<bool>,
    pub package_manager: Option<String>,
    /// Override del límite de tmpfs propio del proyecto en bytes.
    pub tmpfs_limit_bytes: Option<u64>,
    pub commands: ProjectCommands,
    pub ports: Vec<u16>,
    /// Variables de entorno requeridas para trabajar el proyecto.
    pub required_env: Vec<String>,
    /// Comandos permitidos sin confirmación.
    pub allowed_commands: Vec<String>,
    /// Comandos que siempre requieren confirmación.
    pub confirm_commands: Vec<String>,
    /// ¿El usuario ya confió en este repo y sus comandos? (§9).
    pub trusted: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectCommands {
    pub install: Option<String>,
    pub dev: Option<String>,
    pub test: Option<String>,
    pub lint: Option<String>,
    pub build: Option<String>,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        ProjectConfig {
            name: String::new(),
            editor: None,
            use_tmux: None,
            auto_claude: None,
            package_manager: None,
            tmpfs_limit_bytes: None,
            commands: ProjectCommands::default(),
            ports: Vec::new(),
            required_env: Vec::new(),
            allowed_commands: Vec::new(),
            confirm_commands: Vec::new(),
            trusted: false,
        }
    }
}

impl ProjectConfig {
    pub fn new(name: impl Into<String>) -> ProjectConfig {
        ProjectConfig {
            name: name.into(),
            ..Default::default()
        }
    }

    pub fn load(path: &Path) -> Result<ProjectConfig> {
        let text = std::fs::read_to_string(path).map_err(|e| DevboxError::io(path, e))?;
        toml::from_str(&text)
            .map_err(|e| DevboxError::Validation(format!("config de proyecto inválida: {e}")))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string_pretty(self)
            .map_err(|e| DevboxError::other(format!("serializar config de proyecto: {e}")))?;
        util::atomic_write(path, text.as_bytes())
    }
}
