//! devbox-adapters — integraciones opcionales sobre el core (§10-13).
//!
//! Todo aquí degrada con gracia: si la herramienta no está, se informa y se
//! sigue. El core nunca depende de este crate.

pub mod claude;
pub mod editor;
pub mod starship;
pub mod tmux;

use devbox_core::util::which;

/// Estado de una integración opcional para reportes (`doctor`, `list`).
#[derive(Debug, Clone)]
pub struct ToolStatus {
    pub name: &'static str,
    pub available: bool,
    pub path: Option<String>,
}

pub fn probe(name: &'static str) -> ToolStatus {
    let path = which(name);
    ToolStatus {
        name,
        available: path.is_some(),
        path,
    }
}
