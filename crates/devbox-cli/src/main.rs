//! devbox-cli — binario delgado. Parsea comandos y llama al core (§4).

mod commands;
mod context;
mod output;

use clap::{Parser, Subcommand};
use devbox_core::DevboxError;
use std::process::ExitCode;

/// Devbox — entornos de desarrollo efímeros sobre bare repos (v1 USB / v2 OS).
#[derive(Parser)]
#[command(name = "devbox", version, about, long_about = None)]
struct Cli {
    /// Ruta del storage a usar (override del puntero/env).
    #[arg(long, global = true)]
    storage: Option<String>,

    /// Salida en JSON para automatización.
    #[arg(long, global = true)]
    json: bool,

    /// Asume "sí" en confirmaciones destructivas (solo automatización).
    #[arg(long, global = true)]
    yes: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Inicializa el storage: --usb (v1) o --local [ruta] (v2).
    Init {
        /// Modo USB portátil (v1): requiere Btrfs, valida identidad de unidad.
        #[arg(long)]
        usb: bool,
        /// Modo OS local (v2). Acepta ruta opcional (default ~/.local/share/devbox).
        #[arg(long, value_name = "RUTA")]
        local: Option<Option<String>>,
    },
    /// Diagnóstico completo del storage y el entorno.
    Doctor,
    /// Clona un repositorio como bare repo.
    Clone {
        url: String,
        nombre: Option<String>,
    },
    /// Crea o reutiliza un worktree y muestra su ruta.
    Open {
        proyecto: String,
        rama: Option<String>,
    },
    /// Lista proyectos, ramas y worktrees activos.
    List,
    /// Estado de Git de un proyecto (cambios, untracked, unpushed).
    Status {
        proyecto: String,
        rama: Option<String>,
    },
    /// Fetch del remoto.
    Fetch { proyecto: String },
    /// Crea un worktree para una rama nueva.
    Branch { proyecto: String, rama: String },
    /// Abre el proyecto con el editor configurado o indicado.
    Editor {
        proyecto: String,
        rama: Option<String>,
        #[arg(long)]
        editor: Option<String>,
    },
    /// Commit/push asistidos + cierre.
    Finish {
        proyecto: String,
        rama: Option<String>,
        /// Mensaje de commit; si falta y hay cambios, se pide.
        #[arg(short, long)]
        message: Option<String>,
        /// Hacer push tras el commit.
        #[arg(long)]
        push: bool,
    },
    /// Cierra la sesión sin tocar el working tree.
    Close {
        proyecto: String,
        rama: Option<String>,
    },
    /// Elimina el working tree y sus cambios (DESTRUCTIVO).
    Discard {
        proyecto: String,
        rama: Option<String>,
    },
    /// Tiempo trabajado por proyecto (sesión en vivo + acumulado).
    Time {
        /// Proyecto puntual; si se omite, muestra todos.
        proyecto: Option<String>,
    },
    /// Uso de espacio en storage y tmpfs.
    Disk,
    /// Limpia metadata huérfana y worktrees ya eliminados en disco.
    Clean,
    /// Repara metadata/referencias de worktrees rotas.
    Repair,
    /// Ver/editar configuración global.
    Config {
        /// Muestra la ruta del archivo de config global.
        #[arg(long)]
        path: bool,
    },
    /// Desmontaje seguro (chequea trabajo sin guardar).
    Eject,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let res = commands::dispatch(&cli.command, cli.storage.as_deref(), cli.json, cli.yes);
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            report_error(&e, cli.json);
            ExitCode::from(e.exit_code() as u8)
        }
    }
}

fn report_error(e: &DevboxError, json: bool) {
    if json {
        let obj = serde_json::json!({
            "ok": false,
            "error": e.to_string(),
            "code": e.exit_code() as i32,
        });
        eprintln!("{}", serde_json::to_string(&obj).unwrap_or_default());
    } else {
        eprintln!("error: {e}");
    }
}
