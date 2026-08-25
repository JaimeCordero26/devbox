//! Errores del núcleo y códigos de salida consistentes (§8, §21).

use std::fmt;
use std::path::PathBuf;

/// Códigos de salida estables para automatización.
///
/// 0 éxito; el resto mapea categorías de fallo definidas en §8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ExitCode {
    Ok = 0,
    /// Error de validación de entrada o de estado general.
    Validation = 1,
    /// Identidad de storage inválida (UUID de USB, no montada, no Btrfs).
    Identity = 2,
    /// Error proveniente de una operación de Git.
    Git = 3,
    /// Espacio insuficiente en disco o tmpfs.
    Space = 4,
    /// Operación cancelada por el usuario (rechazó una confirmación).
    Cancelled = 5,
    /// Herramienta externa requerida no encontrada.
    MissingTool = 6,
    /// Error de I/O o de sistema no clasificado.
    Io = 7,
    /// Estado bloqueado por otro proceso (lock activo).
    Locked = 8,
}

#[derive(Debug, thiserror::Error)]
pub enum DevboxError {
    #[error("validación: {0}")]
    Validation(String),

    #[error("identidad de storage: {0}")]
    Identity(String),

    #[error("git: {0}")]
    Git(String),

    #[error("espacio insuficiente: {0}")]
    Space(String),

    #[error("cancelado por el usuario")]
    Cancelled,

    #[error("herramienta requerida no encontrada: {0}")]
    MissingTool(String),

    #[error("bloqueado: {0}")]
    Locked(String),

    #[error("I/O en {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("{0}")]
    Other(String),
}

impl DevboxError {
    pub fn exit_code(&self) -> ExitCode {
        match self {
            DevboxError::Validation(_) => ExitCode::Validation,
            DevboxError::Identity(_) => ExitCode::Identity,
            DevboxError::Git(_) => ExitCode::Git,
            DevboxError::Space(_) => ExitCode::Space,
            DevboxError::Cancelled => ExitCode::Cancelled,
            DevboxError::MissingTool(_) => ExitCode::MissingTool,
            DevboxError::Locked(_) => ExitCode::Locked,
            DevboxError::Io { .. } => ExitCode::Io,
            DevboxError::Other(_) => ExitCode::Validation,
        }
    }

    /// Helper: envuelve un error de I/O con la ruta que lo produjo.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        DevboxError::Io {
            path: path.into(),
            source,
        }
    }

    pub fn other(msg: impl fmt::Display) -> Self {
        DevboxError::Other(msg.to_string())
    }
}

pub type Result<T> = std::result::Result<T, DevboxError>;
