//! Implementación de cada subcomando. Capa delgada: valida, llama al core,
//! formatea salida y gestiona confirmaciones.

use crate::context::{self, confirm, open_storage};
use crate::output::{emit, ok_msg};
use crate::Command;
use devbox_adapters::{claude, editor, starship, tmux};
use devbox_core::util::{human_bytes, which};
use devbox_core::{doctor, git, mem, project, DevboxError, Mode, Result, Storage};
use serde_json::json;
use std::path::Path;
use std::process::Command as Proc;

pub fn dispatch(cmd: &Command, storage_flag: Option<&str>, json: bool, yes: bool) -> Result<()> {
    match cmd {
        Command::Init { usb, local } => cmd_init(*usb, local.as_ref(), storage_flag, json, yes),
        Command::Doctor => cmd_doctor(storage_flag, json),
        Command::Clone { url, nombre } => cmd_clone(storage_flag, json, url, nombre.as_deref()),
        Command::Open { proyecto, rama } => cmd_open(storage_flag, json, proyecto, rama.as_deref()),
        Command::List => cmd_list(storage_flag, json),
        Command::Status { proyecto, rama } => cmd_status(storage_flag, json, proyecto, rama.as_deref()),
        Command::Fetch { proyecto } => cmd_fetch(storage_flag, json, proyecto),
        Command::Branch { proyecto, rama } => cmd_open(storage_flag, json, proyecto, Some(rama)),
        Command::Editor { proyecto, rama, editor } => {
            cmd_editor(storage_flag, json, proyecto, rama.as_deref(), editor.as_deref())
        }
        Command::Finish { proyecto, rama, message, push } => {
            cmd_finish(storage_flag, json, yes, proyecto, rama.as_deref(), message.as_deref(), *push)
        }
        Command::Close { proyecto, rama } => cmd_close(storage_flag, json, proyecto, rama.as_deref()),
        Command::Discard { proyecto, rama } => {
            cmd_discard(storage_flag, json, yes, proyecto, rama.as_deref())
        }
        Command::Time { proyecto } => cmd_time(storage_flag, json, proyecto.as_deref()),
        Command::Disk => cmd_disk(storage_flag, json),
        Command::Clean => cmd_clean(storage_flag, json),
        Command::Repair => cmd_repair(storage_flag, json),
        Command::Config { path } => cmd_config(storage_flag, json, *path),
        Command::Eject => cmd_eject(storage_flag, json, yes),
    }
}

// --- init -------------------------------------------------------------------

fn cmd_init(
    usb: bool,
    local: Option<&Option<String>>,
    _storage_flag: Option<&str>,
    json: bool,
    yes: bool,
) -> Result<()> {
    let (mode, root) = if usb {
        let cwd = std::env::current_dir().map_err(|e| DevboxError::io(".", e))?;
        (Mode::Usb, cwd)
    } else if let Some(path_opt) = local {
        let root = match path_opt {
            Some(p) => std::path::PathBuf::from(p),
            None => devbox_core::storage::default_local_root()?,
        };
        (Mode::Local, root)
    } else {
        // Sin flags: sugerir según heurística, pedir confirmación (§5).
        let cwd = std::env::current_dir().map_err(|e| DevboxError::io(".", e))?;
        let suggested = if devbox_core::identity::looks_removable(&cwd) {
            Mode::Usb
        } else {
            Mode::Local
        };
        let (label, root) = match suggested {
            Mode::Usb => ("USB (v1)".to_string(), cwd),
            Mode::Local => (
                "local (v2)".to_string(),
                devbox_core::storage::default_local_root()?,
            ),
        };
        confirm(
            &format!("¿Inicializar storage en modo {label} en {}?", root.display()),
            yes,
        )?;
        (suggested, root)
    };

    // En USB, capturar el fs_uuid para la identidad.
    let fs_uuid = if mode == Mode::Usb {
        let fstype = devbox_core::identity::fs_type(&root)?;
        if fstype != "btrfs" {
            return Err(DevboxError::Identity(format!(
                "el modo USB requiere Btrfs; {} es {fstype}",
                root.display()
            )));
        }
        Some(devbox_core::identity::fs_uuid(&root)?)
    } else {
        None
    };

    let storage = Storage::init(&root, mode, fs_uuid)?;
    context::set_current(&root)?;

    emit(
        json,
        json!({
            "ok": true,
            "mode": format!("{:?}", mode),
            "root": root.to_string_lossy(),
            "uuid": storage.identity.uuid,
        }),
        || {
            println!("Storage Devbox inicializado.");
            println!("  modo:  {:?}", mode);
            println!("  ruta:  {}", root.display());
            println!("  uuid:  {}", storage.identity.uuid);
            println!("\nActivo por defecto. Probá: devbox doctor");
        },
    );
    Ok(())
}

// --- doctor -----------------------------------------------------------------

fn cmd_doctor(storage_flag: Option<&str>, json: bool) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let checks = doctor::run(&storage)?;
    emit(
        json,
        json!({ "ok": true, "worst": format!("{:?}", doctor::worst(&checks)), "checks": checks }),
        || {
            for c in &checks {
                let mark = match c.severity {
                    doctor::Severity::Ok => "✓",
                    doctor::Severity::Warn => "!",
                    doctor::Severity::Error => "✗",
                };
                println!("{mark} {:<12} {}", c.name, c.detail);
                if let Some(s) = &c.suggestion {
                    println!("               → {s}");
                }
            }
        },
    );
    Ok(())
}

// --- clone ------------------------------------------------------------------

fn cmd_clone(storage_flag: Option<&str>, json: bool, url: &str, nombre: Option<&str>) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let name = project::clone(&storage, url, nombre)?;
    emit(json, json!({ "ok": true, "project": name }), || {
        println!("Clonado '{name}' como bare repo.");
        println!("Abrí con: devbox open {name}");
    });
    Ok(())
}

// --- open / branch ----------------------------------------------------------

fn cmd_open(storage_flag: Option<&str>, json: bool, project: &str, branch: Option<&str>) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    // El guard mantiene el lock durante la operación; se libera al retornar.
    let (opened, _guard) = project::open(&storage, project, branch)?;
    check_tmpfs_pressure(&storage, &opened.worktree, json);
    emit(
        json,
        json!({
            "ok": true,
            "project": opened.project,
            "branch": opened.branch,
            "worktree": opened.worktree.to_string_lossy(),
            "reused": opened.reused,
        }),
        || {
            let verb = if opened.reused { "Reusando" } else { "Creado" };
            println!("{verb} worktree {}@{}", opened.project, opened.branch);
            println!("  {}", opened.worktree.display());
            println!("\ncd (worktree efímero, vive en tmpfs):");
            println!("  cd {}", opened.worktree.display());
        },
    );
    Ok(())
}

// --- list -------------------------------------------------------------------

fn cmd_list(storage_flag: Option<&str>, json: bool) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let projects = storage.list_projects()?;
    let mut rows = Vec::new();
    for p in &projects {
        let meta = project::load_meta(&storage, p)?;
        let mut wts = Vec::new();
        for wt in &meta.worktrees {
            let alive = wt.path.exists();
            wts.push(json!({
                "branch": wt.branch,
                "path": wt.path.to_string_lossy(),
                "alive": alive,
            }));
        }
        rows.push(json!({
            "project": p,
            "url": meta.url,
            "default_branch": meta.default_branch,
            "worktrees": wts,
        }));
    }
    emit(json, json!({ "ok": true, "projects": rows }), || {
        if projects.is_empty() {
            println!("No hay proyectos. Cloná uno: devbox clone <url>");
            return;
        }
        for p in &projects {
            let meta = project::load_meta(&storage, p).unwrap_or_default();
            println!("● {p}");
            if meta.worktrees.is_empty() {
                println!("    (sin worktrees abiertos)");
            }
            for wt in &meta.worktrees {
                let state = if wt.path.exists() { "activo" } else { "huérfano" };
                println!("    {} [{}]", wt.branch, state);
            }
        }
    });
    Ok(())
}

// --- status -----------------------------------------------------------------

fn cmd_status(storage_flag: Option<&str>, json: bool, project: &str, branch: Option<&str>) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let st = project::status(&storage, project, branch)?;
    emit(json, json!({ "ok": true, "status": st }), || {
        println!("{project}@{}", st.branch);
        println!("  staged:    {}", st.staged);
        println!("  unstaged:  {}", st.unstaged);
        println!("  untracked: {}", st.untracked);
        if st.has_upstream {
            println!("  ahead/behind: +{} / -{}", st.ahead, st.behind);
        } else {
            println!("  upstream:  (sin configurar)");
        }
        if st.has_unsaved_work() {
            println!("  ⚠ hay trabajo sin guardar/pushear");
        } else {
            println!("  ✓ limpio");
        }
    });
    Ok(())
}

// --- fetch ------------------------------------------------------------------

fn cmd_fetch(storage_flag: Option<&str>, json: bool, project: &str) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let bare = storage.bare_path(project);
    if !bare.exists() {
        return Err(DevboxError::Validation(format!("no existe el proyecto '{project}'")));
    }
    git::fetch(&bare)?;
    ok_msg(json, &format!("fetch completado para {project}"));
    Ok(())
}

// --- editor -----------------------------------------------------------------

fn cmd_editor(
    storage_flag: Option<&str>,
    json: bool,
    project: &str,
    branch: Option<&str>,
    editor_override: Option<&str>,
) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let (opened, _guard) = project::open(&storage, project, branch)?;

    let global = storage.global_config().unwrap_or_default();
    let pcfg = storage.project_config(project)?;
    let proj_editor = pcfg.as_ref().and_then(|c| c.editor.clone());

    let chosen = editor::resolve(
        editor_override,
        proj_editor.as_deref(),
        global.editor.as_deref(),
    );

    match chosen {
        Some(ed) => {
            if json {
                emit(json, json!({ "ok": true, "editor": ed, "worktree": opened.worktree.to_string_lossy() }), || {});
            } else {
                println!("Abriendo {} con {ed}…", opened.worktree.display());
            }
            let status = Proc::new(&ed)
                .arg(&opened.worktree)
                .current_dir(&opened.worktree)
                .status()
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::NotFound {
                        DevboxError::MissingTool(ed.clone())
                    } else {
                        DevboxError::other(format!("no se pudo lanzar {ed}: {e}"))
                    }
                })?;
            if !status.success() {
                return Err(DevboxError::other(format!("{ed} salió con {status}")));
            }
            Ok(())
        }
        None => {
            ok_msg(
                json,
                &format!(
                    "ningún editor detectado; trabajá desde la terminal en {}",
                    opened.worktree.display()
                ),
            );
            Ok(())
        }
    }
}

// --- finish -----------------------------------------------------------------

fn cmd_finish(
    storage_flag: Option<&str>,
    json: bool,
    yes: bool,
    project: &str,
    branch: Option<&str>,
    message: Option<&str>,
    push: bool,
) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let (opened, _guard) = project::open(&storage, project, branch)?;
    let wt = &opened.worktree;

    let st = git::status(wt)?;
    let mut committed = false;
    if !st.is_clean() {
        let msg = match message {
            Some(m) => m.to_string(),
            None => {
                return Err(DevboxError::Validation(
                    "hay cambios sin commitear; pasá -m \"<mensaje>\"".into(),
                ))
            }
        };
        git::commit_all(wt, &msg)?;
        committed = true;
    }

    let mut pushed = false;
    if push {
        // Push requiere confirmación explícita (§8, §15).
        confirm(&format!("¿Push de {}@{} al remoto?", opened.project, opened.branch), yes)?;
        git::push(wt)?;
        pushed = true;
    }

    project::close(&storage, project)?;
    emit(
        json,
        json!({ "ok": true, "committed": committed, "pushed": pushed, "branch": opened.branch }),
        || {
            if committed {
                println!("✓ commit creado en {}", opened.branch);
            }
            if pushed {
                println!("✓ push realizado");
            }
            if !committed && !pushed {
                println!("Nada que commitear; sesión cerrada.");
            }
            println!("Worktree conservado en {}", wt.display());
        },
    );
    Ok(())
}

// --- close ------------------------------------------------------------------

fn cmd_close(storage_flag: Option<&str>, json: bool, project: &str, _branch: Option<&str>) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    project::close(&storage, project)?;
    ok_msg(json, &format!("sesión de '{project}' cerrada (working tree intacto)"));
    Ok(())
}

// --- discard ----------------------------------------------------------------

fn cmd_discard(
    storage_flag: Option<&str>,
    json: bool,
    yes: bool,
    project: &str,
    branch: Option<&str>,
) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    // Avisar del alcance real antes de confirmar: mostrar si hay trabajo.
    if let Ok(st) = project::status(&storage, project, branch) {
        if st.has_unsaved_work() && !yes {
            println!(
                "⚠ {project}@{} tiene cambios sin guardar (staged {}, unstaged {}, untracked {}, ahead {}).",
                st.branch, st.staged, st.unstaged, st.untracked, st.ahead
            );
        }
    }
    confirm(
        &format!("¿Descartar el working tree de '{project}' y TODOS sus cambios sin commit?"),
        yes,
    )?;
    let wt = project::discard(&storage, project, branch)?;
    ok_msg(json, &format!("working tree descartado: {}", wt.display()));
    Ok(())
}

// --- time -------------------------------------------------------------------

fn cmd_time(storage_flag: Option<&str>, json: bool, project: Option<&str>) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let projects = match project {
        Some(p) => vec![p.to_string()],
        None => storage.list_projects()?,
    };
    let mut reports = Vec::new();
    for p in &projects {
        reports.push(project::time_report(&storage, p)?);
    }
    let grand: u64 = reports.iter().map(|r| r.total_secs).sum();
    emit(
        json,
        json!({ "ok": true, "total_secs": grand, "projects": reports }),
        || {
            if reports.is_empty() {
                println!("No hay proyectos.");
                return;
            }
            for r in &reports {
                let live = if r.open_worktrees > 0 {
                    format!(" (en vivo {}, {} worktree abiertos)", project::fmt_duration(r.live_secs), r.open_worktrees)
                } else {
                    String::new()
                };
                println!("● {:<20} {}{}", r.project, project::fmt_duration(r.total_secs), live);
            }
            if reports.len() > 1 {
                println!("  total: {}", project::fmt_duration(grand));
            }
        },
    );
    Ok(())
}

// --- disk -------------------------------------------------------------------

fn cmd_disk(storage_flag: Option<&str>, json: bool) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let repos = project::dir_size(&storage.repos_dir());
    let mut tmpfs_total = 0u64;
    let mut per_project = Vec::new();
    for p in storage.list_projects()? {
        let meta = project::load_meta(&storage, &p)?;
        for wt in &meta.worktrees {
            if wt.path.exists() {
                let sz = project::worktree_size(&wt.path);
                tmpfs_total += sz;
                per_project.push(json!({ "project": p, "branch": wt.branch, "bytes": sz }));
            }
        }
    }
    // Límite vigente de tmpfs para contexto.
    let mode = storage.mode()?;
    let m = mem::MemInfo::read().ok();
    let limit = m.map(|m| mem::compute_limit(m, mode, storage.global_config().ok().and_then(|c| c.tmpfs_limit_bytes)));

    emit(
        json,
        json!({
            "ok": true,
            "repos_bytes": repos,
            "tmpfs_used_bytes": tmpfs_total,
            "tmpfs_limit_bytes": limit.map(|l| l.bytes),
            "worktrees": per_project,
        }),
        || {
            println!("Bare repos (persistente): {}", human_bytes(repos));
            print!("tmpfs en uso (efímero):   {}", human_bytes(tmpfs_total));
            if let Some(l) = limit {
                let pct = if l.bytes > 0 { tmpfs_total as f64 / l.bytes as f64 * 100.0 } else { 0.0 };
                println!(" / {} ({:.0}%)", human_bytes(l.bytes), pct);
            } else {
                println!();
            }
            for wt in &per_project {
                println!(
                    "  {}@{}: {}",
                    wt["project"].as_str().unwrap_or("?"),
                    wt["branch"].as_str().unwrap_or("?"),
                    human_bytes(wt["bytes"].as_u64().unwrap_or(0))
                );
            }
        },
    );
    Ok(())
}

// --- clean ------------------------------------------------------------------

fn cmd_clean(storage_flag: Option<&str>, json: bool) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let mut pruned = 0;
    let mut reconciled = 0;
    for p in storage.list_projects()? {
        let bare = storage.bare_path(&p);
        // Podar referencias de worktrees cuyo dir ya no existe.
        if git::prune_worktrees(&bare).is_ok() {
            pruned += 1;
        }
        // Reconciliar metadata: quitar entradas cuyo path ya no está.
        let mut meta = project::load_meta(&storage, &p)?;
        let before = meta.worktrees.len();
        meta.worktrees.retain(|w| w.path.exists());
        reconciled += before - meta.worktrees.len();
        if before != meta.worktrees.len() {
            project::save_meta(&storage, &meta)?;
        }
    }
    ok_msg(
        json,
        &format!("limpieza completa: {pruned} repos podados, {reconciled} worktrees huérfanos removidos de metadata"),
    );
    Ok(())
}

// --- repair -----------------------------------------------------------------

fn cmd_repair(storage_flag: Option<&str>, json: bool) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let mut fixed = 0;
    for p in storage.list_projects()? {
        let bare = storage.bare_path(&p);
        // `git worktree prune` corrige punteros rotos sin borrar datos (§7).
        if git::prune_worktrees(&bare).is_ok() {
            fixed += 1;
        }
    }
    ok_msg(json, &format!("reparación completa: {fixed} repos revisados"));
    Ok(())
}

// --- config -----------------------------------------------------------------

fn cmd_config(storage_flag: Option<&str>, json: bool, path_only: bool) -> Result<()> {
    let storage = open_storage(storage_flag)?;
    let path = storage.global_config_path();
    if path_only {
        ok_msg(json, &path.to_string_lossy());
        return Ok(());
    }
    let cfg = storage.global_config()?;
    emit(json, json!({ "ok": true, "path": path.to_string_lossy(), "config": {
        "editor": cfg.editor,
        "tmpfs_limit_bytes": cfg.tmpfs_limit_bytes,
        "use_tmux": cfg.use_tmux,
        "auto_claude": cfg.auto_claude,
        "persistent_caches": cfg.persistent_caches,
    }}), || {
        println!("Config global: {}", path.display());
        println!("  editor:            {:?}", cfg.editor);
        println!("  tmpfs_limit_bytes: {:?}", cfg.tmpfs_limit_bytes);
        println!("  use_tmux:          {}", cfg.use_tmux);
        println!("  auto_claude:       {}", cfg.auto_claude);
        println!("  persistent_caches: {}", cfg.persistent_caches.join(", "));
    });
    Ok(())
}

// --- eject ------------------------------------------------------------------

fn cmd_eject(storage_flag: Option<&str>, json: bool, yes: bool) -> Result<()> {
    let storage = open_storage(storage_flag)?;

    // 1-3: detectar proyectos activos y trabajo sin guardar (§17).
    let mut unsaved = Vec::new();
    let mut active = 0;
    for p in storage.list_projects()? {
        let meta = project::load_meta(&storage, &p)?;
        for wt in &meta.worktrees {
            if !wt.path.exists() {
                continue;
            }
            active += 1;
            if let Ok(st) = git::status(&wt.path) {
                if st.has_unsaved_work() {
                    unsaved.push(json!({
                        "project": p, "branch": st.branch,
                        "staged": st.staged, "unstaged": st.unstaged,
                        "untracked": st.untracked, "ahead": st.ahead
                    }));
                }
            }
        }
    }

    if !unsaved.is_empty() {
        if !json {
            println!("⚠ Hay trabajo sin guardar en {} worktree(s):", unsaved.len());
            for u in &unsaved {
                println!(
                    "  {}@{}: staged {}, unstaged {}, untracked {}, unpushed {}",
                    u["project"].as_str().unwrap_or("?"),
                    u["branch"].as_str().unwrap_or("?"),
                    u["staged"], u["unstaged"], u["untracked"], u["ahead"]
                );
            }
        }
        confirm("¿Continuar el eject de todas formas?", yes)?;
    }

    // 8: sincronización de escritura.
    let _ = Proc::new("sync").status();

    let mode = storage.mode()?;
    let mut unmounted = false;
    if mode == Mode::Usb {
        // 9: intentar desmontar la USB (best-effort; puede requerir que no
        // haya procesos ocupándola).
        let root = storage.root.to_string_lossy().into_owned();
        match Proc::new("umount").arg(&root).status() {
            Ok(s) if s.success() => unmounted = true,
            _ => {}
        }
    }

    emit(
        json,
        json!({
            "ok": true,
            "active_worktrees": active,
            "unsaved": unsaved,
            "unmounted": unmounted,
            "mode": format!("{:?}", mode),
        }),
        || {
            println!("sync completado.");
            if mode == Mode::Usb {
                if unmounted {
                    println!("✓ USB desmontada; ya se puede retirar.");
                } else {
                    println!("No se pudo desmontar automáticamente; cerrá procesos que la usen y probá `umount` manual.");
                }
            } else {
                println!("Modo local: nada que desmontar. Trabajo sincronizado.");
            }
        },
    );
    Ok(())
}

// --- helpers ----------------------------------------------------------------

/// Advertencia de presión de tmpfs al 70%/90% del límite vigente (§5).
fn check_tmpfs_pressure(storage: &Storage, _wt: &Path, json: bool) {
    if json {
        return;
    }
    let mode = match storage.mode() {
        Ok(m) => m,
        Err(_) => return,
    };
    let mem = match mem::MemInfo::read() {
        Ok(m) => m,
        Err(_) => return,
    };
    let limit = mem::compute_limit(
        mem,
        mode,
        storage.global_config().ok().and_then(|c| c.tmpfs_limit_bytes),
    );
    let used: u64 = storage
        .list_projects()
        .unwrap_or_default()
        .iter()
        .flat_map(|p| project::load_meta(storage, p).map(|m| m.worktrees).unwrap_or_default())
        .filter(|w| w.path.exists())
        .map(|w| project::worktree_size(&w.path))
        .sum();
    if limit.bytes == 0 {
        return;
    }
    let pct = used as f64 / limit.bytes as f64;
    if pct >= 0.9 {
        eprintln!("⚠ tmpfs al {:.0}% del límite ({})", pct * 100.0, human_bytes(limit.bytes));
    } else if pct >= 0.7 {
        eprintln!("! tmpfs al {:.0}% del límite ({})", pct * 100.0, human_bytes(limit.bytes));
    }
}

/// Referencias para evitar warnings de "unused import" en el MVP: estas
/// integraciones se detectan aquí para reportarlas más adelante.
#[allow(dead_code)]
fn _adapters_referenced() {
    let _ = tmux::available();
    let _ = starship::available();
    let _ = claude::available();
    let _ = which("git");
}
