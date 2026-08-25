//! Adaptador sobre el binario `git` (§7).
//!
//! Se opta por shell-out al `git` del sistema en vez de libgit2: cero
//! dependencias nativas, binario más portable a musl, y comportamiento
//! idéntico al git que el usuario ya conoce.

use crate::error::{DevboxError, Result};
use crate::util::run;
use std::path::Path;

fn git(args: &[&str], cwd: Option<&Path>) -> Result<String> {
    let out = run("git", args, cwd)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(DevboxError::Git(format!(
            "git {} falló: {}",
            args.join(" "),
            stderr.trim()
        )))
    }
}

/// ¿Está `git` instalado?
pub fn available() -> bool {
    crate::util::which("git").is_some()
}

/// Clona `url` como bare repo en `dest` (§7: clone bare).
pub fn clone_bare(url: &str, dest: &Path) -> Result<()> {
    let dest_s = dest.to_string_lossy();
    git(&["clone", "--bare", url, &dest_s], None)?;
    // Configurar el refspec estándar para que `fetch` traiga todas las ramas
    // remotas — un clone --bare deja un refspec que no las mapea a
    // refs/remotes, lo que rompe worktrees de ramas remotas.
    git(
        &[
            "--git-dir",
            &dest_s,
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/remotes/origin/*",
        ],
        None,
    )?;
    git(&["--git-dir", &dest_s, "fetch", "origin"], None)?;
    Ok(())
}

/// Nombre de la rama principal del remoto (§7: detección de rama principal).
pub fn default_branch(bare: &Path) -> Result<String> {
    let bare_s = bare.to_string_lossy();
    // Intentar leer el HEAD simbólico del remoto.
    if let Ok(out) = git(
        &["--git-dir", &bare_s, "symbolic-ref", "--short", "HEAD"],
        None,
    ) {
        let b = out.trim();
        if !b.is_empty() {
            return Ok(b.to_string());
        }
    }
    // Fallback: preguntar al remoto.
    if let Ok(out) = git(&["--git-dir", &bare_s, "remote", "show", "origin"], None) {
        for line in out.lines() {
            if let Some(rest) = line.trim().strip_prefix("HEAD branch:") {
                return Ok(rest.trim().to_string());
            }
        }
    }
    // Últimos recursos habituales.
    for cand in ["main", "master"] {
        if branch_exists(bare, cand)? {
            return Ok(cand.to_string());
        }
    }
    Err(DevboxError::Git(
        "no se pudo detectar la rama principal".into(),
    ))
}

pub fn branch_exists(bare: &Path, branch: &str) -> Result<bool> {
    let bare_s = bare.to_string_lossy();
    let refspec = format!("refs/heads/{branch}");
    let out = run(
        "git",
        &["--git-dir", &bare_s, "show-ref", "--verify", "--quiet", &refspec],
        None,
    )?;
    Ok(out.status.success())
}

/// Crea un worktree para `branch` en `path`. Si la rama no existe localmente
/// pero sí en el remoto, la crea siguiéndola; si no existe en ningún lado, la
/// crea nueva a partir de `base` (§7: creación de worktree por rama).
pub fn add_worktree(bare: &Path, path: &Path, branch: &str, base: &str) -> Result<()> {
    let bare_s = bare.to_string_lossy();
    let path_s = path.to_string_lossy();

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| DevboxError::io(parent, e))?;
    }

    if branch_exists(bare, branch)? {
        git(
            &["--git-dir", &bare_s, "worktree", "add", &path_s, branch],
            None,
        )?;
    } else {
        let remote_ref = format!("origin/{branch}");
        let has_remote = run(
            "git",
            &[
                "--git-dir",
                &bare_s,
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/remotes/{remote_ref}"),
            ],
            None,
        )?
        .status
        .success();
        if has_remote {
            git(
                &[
                    "--git-dir", &bare_s, "worktree", "add", "--track", "-b", branch, &path_s,
                    &remote_ref,
                ],
                None,
            )?;
        } else {
            git(
                &[
                    "--git-dir", &bare_s, "worktree", "add", "-b", branch, &path_s, base,
                ],
                None,
            )?;
        }
    }
    Ok(())
}

/// Elimina un worktree registrado (§7). `force` permite borrar aunque tenga
/// cambios — solo debe pasarse tras confirmación explícita del usuario.
pub fn remove_worktree(bare: &Path, path: &Path, force: bool) -> Result<()> {
    let bare_s = bare.to_string_lossy();
    let path_s = path.to_string_lossy();
    let mut args = vec!["--git-dir", &bare_s, "worktree", "remove", &path_s];
    if force {
        args.push("--force");
    }
    git(&args, None)?;
    Ok(())
}

/// Poda referencias de worktrees cuyo directorio ya no existe (§7: clean).
pub fn prune_worktrees(bare: &Path) -> Result<()> {
    let bare_s = bare.to_string_lossy();
    git(&["--git-dir", &bare_s, "worktree", "prune"], None)?;
    Ok(())
}

pub fn fetch(bare: &Path) -> Result<()> {
    let bare_s = bare.to_string_lossy();
    git(&["--git-dir", &bare_s, "fetch", "origin"], None)?;
    Ok(())
}

/// Estado de Git de un worktree (§7: detección de untracked/uncommitted/unpushed).
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct WorktreeStatus {
    pub branch: String,
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
    pub ahead: usize,
    pub behind: usize,
    pub has_upstream: bool,
}

impl WorktreeStatus {
    pub fn is_clean(&self) -> bool {
        self.staged == 0 && self.unstaged == 0 && self.untracked == 0
    }
    /// Hay trabajo que se perdería al borrar sin más (§7, regla dura).
    pub fn has_unsaved_work(&self) -> bool {
        !self.is_clean() || self.ahead > 0
    }
}

pub fn status(worktree: &Path) -> Result<WorktreeStatus> {
    let out = run(
        "git",
        &["-C", &worktree.to_string_lossy(), "status", "--porcelain=v2", "--branch"],
        None,
    )?;
    if !out.status.success() {
        return Err(DevboxError::Git(format!(
            "status falló en {}",
            worktree.display()
        )));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut st = WorktreeStatus::default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# branch.head ") {
            st.branch = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("# branch.upstream ") {
            st.has_upstream = !rest.trim().is_empty();
        } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
            // formato: "+A -B"
            for tok in rest.split_whitespace() {
                if let Some(n) = tok.strip_prefix('+') {
                    st.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = tok.strip_prefix('-') {
                    st.behind = n.parse().unwrap_or(0);
                }
            }
        } else if line.starts_with("? ") {
            st.untracked += 1;
        } else if line.starts_with("1 ") || line.starts_with("2 ") {
            // campo XY en la posición 2 (índice 2..4): X=staged, Y=worktree.
            let xy: Vec<char> = line[2..].chars().take(2).collect();
            if xy.first().map_or(false, |c| *c != '.') {
                st.staged += 1;
            }
            if xy.get(1).map_or(false, |c| *c != '.') {
                st.unstaged += 1;
            }
        } else if line.starts_with("u ") {
            // unmerged cuenta como cambio sin resolver.
            st.unstaged += 1;
        }
    }
    Ok(st)
}

/// Commit asistido: agrega todo y commitea con `message` (§7: commit asistido).
pub fn commit_all(worktree: &Path, message: &str) -> Result<()> {
    let wt = worktree.to_string_lossy();
    git(&["-C", &wt, "add", "-A"], None)?;
    git(&["-C", &wt, "commit", "-m", message], None)?;
    Ok(())
}

/// Push de la rama actual (§7: push asistido). Requiere confirmación en la
/// capa CLI (§15).
pub fn push(worktree: &Path) -> Result<String> {
    let wt = worktree.to_string_lossy();
    let st = status(worktree)?;
    if st.has_upstream {
        git(&["-C", &wt, "push"], None)
    } else {
        // primera vez: fijar upstream.
        git(&["-C", &wt, "push", "-u", "origin", &st.branch], None)
    }
}

/// Lista los worktrees registrados en el bare repo (§7). Devuelve (path, branch).
pub fn list_worktrees(bare: &Path) -> Result<Vec<(String, String)>> {
    let bare_s = bare.to_string_lossy();
    let out = git(
        &["--git-dir", &bare_s, "worktree", "list", "--porcelain"],
        None,
    )?;
    let mut result = Vec::new();
    let mut cur_path: Option<String> = None;
    for line in out.lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            cur_path = Some(p.to_string());
        } else if let Some(b) = line.strip_prefix("branch ") {
            let branch = b.strip_prefix("refs/heads/").unwrap_or(b).to_string();
            if let Some(p) = cur_path.take() {
                result.push((p, branch));
            }
        } else if line.is_empty() {
            cur_path = None;
        }
    }
    Ok(result)
}
