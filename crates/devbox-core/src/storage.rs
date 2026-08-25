//! Layout del storage y resolución del directorio temporal (§6).

use crate::config::{GlobalConfig, ProjectConfig};
use crate::error::{DevboxError, Result};
use crate::identity::Identity;
use crate::mem::Mode;
use crate::util;
use std::path::{Path, PathBuf};

/// Subdirectorios persistentes del storage (§6).
const DIRS: &[&str] = &[
    "repos",
    "config",
    "config/projects",
    "config/starship",
    "claude",
    "cache",
    "metadata",
    "metadata/projects",
    "logs",
    "secrets",
    "backups",
];

/// Un storage Devbox montado y validado.
#[derive(Debug, Clone)]
pub struct Storage {
    pub root: PathBuf,
    pub identity: Identity,
}

impl Storage {
    /// Crea la estructura de directorios y escribe la identidad. Usado por
    /// `devbox init`. Falla si ya existe una identidad (no re-inicializa a
    /// ciegas).
    pub fn init(root: &Path, mode: Mode, fs_uuid: Option<String>) -> Result<Storage> {
        std::fs::create_dir_all(root).map_err(|e| DevboxError::io(root, e))?;
        let id_path = root.join(crate::identity::IDENTITY_FILE);
        if id_path.exists() {
            return Err(DevboxError::Validation(format!(
                "ya existe un storage Devbox en {} (borrá {} para reinicializar)",
                root.display(),
                crate::identity::IDENTITY_FILE
            )));
        }
        for d in DIRS {
            let p = root.join(d);
            std::fs::create_dir_all(&p).map_err(|e| DevboxError::io(&p, e))?;
        }
        // secrets/ solo lectura-escritura del dueño (§15: nunca texto plano,
        // pero al menos restringir permisos del contenedor).
        restrict_dir(&root.join("secrets"));

        let identity = Identity::new(mode, fs_uuid);
        identity.save(root)?;
        // Config global por defecto.
        GlobalConfig::default().save(&root.join("config/global.toml"))?;
        Ok(Storage {
            root: root.to_path_buf(),
            identity,
        })
    }

    /// Abre un storage existente y valida su identidad (§5).
    pub fn open(root: &Path) -> Result<Storage> {
        let identity = Identity::load(root)?;
        identity.validate(root)?;
        Ok(Storage {
            root: root.to_path_buf(),
            identity,
        })
    }

    pub fn mode(&self) -> Result<Mode> {
        self.identity.mode()
    }

    // --- rutas persistentes -------------------------------------------------

    pub fn repos_dir(&self) -> PathBuf {
        self.root.join("repos")
    }

    pub fn bare_path(&self, project: &str) -> PathBuf {
        self.repos_dir().join(format!("{project}.git"))
    }

    pub fn global_config_path(&self) -> PathBuf {
        self.root.join("config/global.toml")
    }

    pub fn project_config_path(&self, project: &str) -> PathBuf {
        self.root.join("config/projects").join(format!("{project}.toml"))
    }

    pub fn metadata_dir(&self) -> PathBuf {
        self.root.join("metadata")
    }

    pub fn project_meta_path(&self, project: &str) -> PathBuf {
        self.root
            .join("metadata/projects")
            .join(format!("{project}.json"))
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn global_config(&self) -> Result<GlobalConfig> {
        GlobalConfig::load(&self.global_config_path())
    }

    pub fn project_config(&self, project: &str) -> Result<Option<ProjectConfig>> {
        let path = self.project_config_path(project);
        if path.exists() {
            Ok(Some(ProjectConfig::load(&path)?))
        } else {
            Ok(None)
        }
    }

    /// Lista los proyectos existentes (bare repos en `repos/`).
    pub fn list_projects(&self) -> Result<Vec<String>> {
        let dir = self.repos_dir();
        let mut out = Vec::new();
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(DevboxError::io(&dir, e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| DevboxError::io(&dir, e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(stripped) = name.strip_suffix(".git") {
                out.push(stripped.to_string());
            }
        }
        out.sort();
        Ok(out)
    }

    // --- rutas temporales (tmpfs) -------------------------------------------

    /// Raíz temporal para worktrees/deps/locks (§6). Prefiere
    /// `$XDG_RUNTIME_DIR/devbox`; si no existe, cae a `/tmp/devbox-<uid>`.
    pub fn runtime_root(&self) -> PathBuf {
        if let Some(x) = std::env::var_os("XDG_RUNTIME_DIR") {
            if !x.is_empty() {
                return PathBuf::from(x).join("devbox");
            }
        }
        let uid = unsafe { libc_getuid() };
        PathBuf::from(format!("/tmp/devbox-{uid}"))
    }

    pub fn worktree_path(&self, project: &str, branch: &str) -> PathBuf {
        self.runtime_root()
            .join("worktrees")
            .join(project)
            .join(sanitize_branch(branch))
    }

    pub fn locks_dir(&self) -> PathBuf {
        self.runtime_root().join("locks")
    }

    pub fn ensure_runtime_dirs(&self) -> Result<()> {
        for d in ["worktrees", "deps", "locks"] {
            let p = self.runtime_root().join(d);
            std::fs::create_dir_all(&p).map_err(|e| DevboxError::io(&p, e))?;
        }
        Ok(())
    }
}

/// Ruta local por defecto para v2: `$XDG_DATA_HOME/devbox` o
/// `~/.local/share/devbox` (§5).
pub fn default_local_root() -> Result<PathBuf> {
    if let Some(x) = std::env::var_os("XDG_DATA_HOME") {
        if !x.is_empty() {
            return Ok(PathBuf::from(x).join("devbox"));
        }
    }
    let home = std::env::var_os("HOME")
        .ok_or_else(|| DevboxError::other("HOME no está definido"))?;
    Ok(PathBuf::from(home).join(".local/share/devbox"))
}

/// Las ramas pueden contener `/` (feature/foo); se aplanan a un componente
/// de ruta seguro para el worktree efímero.
fn sanitize_branch(branch: &str) -> String {
    branch.replace('/', "__")
}

fn restrict_dir(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o700);
            let _ = std::fs::set_permissions(path, perms);
        }
    }
    let _ = util::now_unix(); // no-op para no dejar util sin uso en no-unix.
}

extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}
