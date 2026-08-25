//! Utilidades transversales: escritura atómica, ejecución de procesos,
//! formateo humano, tiempo. Sin dependencias de otros módulos del core.

use crate::error::{DevboxError, Result};
use std::path::Path;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

/// Escribe `contents` de forma atómica: temp en el mismo directorio + rename.
///
/// El rename dentro del mismo filesystem es atómico en POSIX, así que un corte
/// de energía deja el archivo viejo intacto o el nuevo completo — nunca a
/// medias (§3, riesgo de corte de energía).
pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| DevboxError::other(format!("ruta sin directorio padre: {}", path.display())))?;
    std::fs::create_dir_all(dir).map_err(|e| DevboxError::io(dir, e))?;

    let pid = std::process::id();
    let tmp = dir.join(format!(
        ".{}.tmp.{pid}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("devbox")
    ));

    std::fs::write(&tmp, contents).map_err(|e| DevboxError::io(&tmp, e))?;
    // fsync del archivo temporal antes del rename, para que el contenido esté
    // en disco cuando el rename lo haga visible.
    if let Ok(f) = std::fs::File::open(&tmp) {
        let _ = f.sync_all();
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        DevboxError::io(path, e)
    })?;
    Ok(())
}

/// Ejecuta un comando y devuelve su `Output` completo, sin heredar stdin.
pub fn run(program: &str, args: &[&str], cwd: Option<&Path>) -> Result<Output> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            DevboxError::MissingTool(program.to_string())
        } else {
            DevboxError::other(format!("fallo al ejecutar {program}: {e}"))
        }
    })
}

/// Como `run`, pero exige exit status 0; en fallo devuelve stderr recortado.
pub fn run_ok(program: &str, args: &[&str], cwd: Option<&Path>) -> Result<String> {
    let out = run(program, args, cwd)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(DevboxError::other(format!(
            "{program} {} falló ({}): {}",
            args.join(" "),
            out.status,
            stderr.trim()
        )))
    }
}

/// ¿Existe el programa en PATH?
pub fn which(program: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(program);
        if cand.is_file() {
            // best-effort: no chequea el bit de ejecución para mantenerlo simple.
            return Some(cand.to_string_lossy().into_owned());
        }
    }
    None
}

/// Segundos Unix actuales.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Formatea bytes en unidades legibles (base 1024).
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes == 0 {
        return "0 B".to_string();
    }
    let mut val = bytes as f64;
    let mut unit = 0;
    while val >= 1024.0 && unit < UNITS.len() - 1 {
        val /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", UNITS[unit])
    }
}

/// Nombre de host del sistema, best-effort.
pub fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Valida que un nombre de proyecto/rama sea seguro como componente de ruta.
///
/// Rechaza vacío, `.`/`..`, separadores y caracteres de control. Permite
/// Unicode (§19 exige soportar nombres Unicode).
pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(DevboxError::Validation("el nombre no puede estar vacío".into()));
    }
    if name == "." || name == ".." {
        return Err(DevboxError::Validation(format!("nombre reservado: {name}")));
    }
    if name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err(DevboxError::Validation(format!(
            "el nombre contiene separadores de ruta inválidos: {name:?}"
        )));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err(DevboxError::Validation(format!(
            "el nombre contiene caracteres de control: {name:?}"
        )));
    }
    Ok(())
}

/// Como `validate_name`, pero permite `/` en ramas (feature/foo). Rechaza
/// componentes vacíos, `.`/`..`, backslash, control y refs mal formadas.
pub fn validate_name_branch(branch: &str) -> Result<()> {
    if branch.is_empty() {
        return Err(DevboxError::Validation("la rama no puede estar vacía".into()));
    }
    if branch.contains('\\') || branch.contains('\0') {
        return Err(DevboxError::Validation(format!(
            "nombre de rama inválido: {branch:?}"
        )));
    }
    if branch.chars().any(|c| c.is_control()) {
        return Err(DevboxError::Validation(format!(
            "la rama contiene caracteres de control: {branch:?}"
        )));
    }
    if branch.starts_with('/') || branch.ends_with('/') || branch.contains("//") {
        return Err(DevboxError::Validation(format!(
            "componente de rama vacío: {branch:?}"
        )));
    }
    for part in branch.split('/') {
        if part == "." || part == ".." {
            return Err(DevboxError::Validation(format!(
                "componente de rama reservado en {branch:?}"
            )));
        }
    }
    Ok(())
}
