//! devbox-core — motor de Devbox: storage, git, worktrees efímeros, tmpfs,
//! seguridad, config e identidad de unidad. Sin UI.
//!
//! Regla arquitectónica (§4): este crate NO importa nada de `devbox-cli` ni
//! de `devbox-adapters`. Todo lo opcional (editores, tmux, Starship, Claude
//! Code, GUI futura) es una capa encima, nunca al revés.

pub mod config;
pub mod doctor;
pub mod error;
pub mod git;
pub mod identity;
pub mod lock;
pub mod mem;
pub mod project;
pub mod storage;
pub mod util;

pub use error::{DevboxError, ExitCode, Result};
pub use mem::Mode;
pub use storage::Storage;
