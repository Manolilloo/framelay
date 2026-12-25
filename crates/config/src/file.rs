use crate::{Config, ConfigError, TEMPLATE};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// `hw-overlay.toml` junto al programa (modo portátil) o en %APPDATA%.
pub fn default_path() -> PathBuf {
    let portable = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("hw-overlay.toml")));
    if let Some(p) = portable.filter(|p| p.is_file()) {
        return p;
    }
    std::env::var_os("APPDATA").map_or_else(PathBuf::new, PathBuf::from).join("hw-overlay").join("config.toml")
}

/// Texto del archivo, o la plantilla si aún no existe.
pub fn read(path: &Path) -> Result<String, ConfigError> {
    match fs::read_to_string(path) {
        Ok(t) => Ok(t.trim_start_matches('\u{feff}').to_owned()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(TEMPLATE.into()),
        Err(e) => Err(ConfigError(format!("no se puede leer {}: {e}", path.display()))),
    }
}

/// Sustituye el archivo de una vez: un corte de luz no puede dejarlo a medias.
/// La versión anterior queda en `.bak`.
pub fn save(path: &Path, text: &str) -> Result<(), ConfigError> {
    Config::parse(text)?;
    let run = || -> io::Result<()> {
        if let Some(d) = path.parent() {
            fs::create_dir_all(d)?;
        }
        let with = |ext: &str| {
            let mut n = path.as_os_str().to_owned();
            n.push(ext);
            PathBuf::from(n)
        };
        let tmp = with(".tmp");
        fs::write(&tmp, text)?;
        fs::File::options().write(true).open(&tmp)?.sync_all()?;
        if path.exists() {
            fs::copy(path, with(".bak"))?;
        }
        fs::rename(&tmp, path)
    };
    run().map_err(|e| ConfigError(format!("no se pudo guardar {}: {e}", path.display())))
}

#[derive(Debug, PartialEq)]
pub enum Change {
    Loaded(Box<Config>),
    /// Se mantiene la configuración anterior.
    Rejected(ConfigError),
}

type Stamp = Option<(SystemTime, u64)>;

/// Vigila el archivo por fecha y tamaño. Si no existe, se usan los valores predeterminados.
pub struct ConfigFile {
    path: PathBuf,
    seen: Option<Stamp>,
}

impl ConfigFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path, seen: None }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Devuelve algo solo si ha cambiado desde la última vez.
    pub fn poll(&mut self) -> Option<Change> {
        let stamp: Stamp = fs::metadata(&self.path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
        if self.seen == Some(stamp) {
            return None;
        }
        let text = match (stamp, fs::read_to_string(&self.path)) {
            (None, Err(e)) if e.kind() == io::ErrorKind::NotFound => {
                self.seen = Some(stamp);
                return Some(Change::Loaded(Box::default()));
            }
            (_, Ok(t)) => t,
            // Un editor puede tenerlo bloqueado un instante: se reintenta en la siguiente vuelta.
            (_, Err(e)) if e.kind() != io::ErrorKind::InvalidData => return None,
            (_, Err(_)) => {
                self.seen = Some(stamp);
                return Some(Change::Rejected(ConfigError("el archivo no es texto UTF-8".into())));
            }
        };
        self.seen = Some(stamp);
        Some(match Config::parse(text.trim_start_matches('\u{feff}')) {
            Ok(c) => Change::Loaded(Box::new(c)),
            Err(e) => Change::Rejected(e),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(n: &str) -> Self {
            let d = std::env::temp_dir().join(format!("hwo-test-{}-{n}", std::process::id()));
            fs::create_dir_all(&d).unwrap();
            Self(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn missing_then_created_then_broken_then_fixed() {
        let d = Dir::new("life");
        let p = d.0.join("sub").join("config.toml");
        let mut f = ConfigFile::new(p.clone());
        assert_eq!(f.poll(), Some(Change::Loaded(Box::default())));
        assert_eq!(f.poll(), None);
        save(&p, "version = 1\n[global]\nvisible = false\n").unwrap();
        assert!(matches!(f.poll(), Some(Change::Loaded(c)) if c.global.visible == Some(false)));
        fs::write(&p, "version = 1\n[global]\nvisible = tal vez\n").unwrap();
        assert!(matches!(f.poll(), Some(Change::Rejected(_))));
        assert_eq!(f.poll(), None, "un error se avisa una sola vez");
        fs::write(&p, [b"\xEF\xBB\xBF".as_slice(), TEMPLATE.as_bytes()].concat()).unwrap();
        assert!(matches!(f.poll(), Some(Change::Loaded(_))), "acepta la marca BOM del Bloc de notas");
        fs::write(&p, [0xFF, 0xFE, 0x41]).unwrap();
        assert!(matches!(f.poll(), Some(Change::Rejected(_))));
    }

    #[test]
    fn save_keeps_a_backup_and_refuses_invalid_text() {
        let d = Dir::new("save");
        let p = d.0.join("config.toml");
        save(&p, TEMPLATE).unwrap();
        save(&p, "version = 1\n").unwrap();
        assert_eq!(fs::read_to_string(d.0.join("config.toml.bak")).unwrap(), TEMPLATE);
        assert!(save(&p, "roto").is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "version = 1\n");
        assert!(!d.0.join("config.toml.tmp").exists());
    }
}
