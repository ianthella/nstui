//! Config file load and save. M3.
//!
//! Format, decided in M1 and implemented here: plain `key=value` text, one
//! setting per line, with `#` comment lines. Parsed by hand, no crate.
//! Location on Windows is `%APPDATA%\nstui\config.txt`. On other platforms
//! (development and CI only, the target is Windows 10 and later) the file
//! is `$XDG_CONFIG_HOME/nstui/config.txt`, or `$HOME/.config/nstui/config.txt`
//! when XDG_CONFIG_HOME is unset or empty.
//!
//! No secret is ever stored here. Keys naming a password, pin, or autologin
//! value are rejected with an error, so a secret cannot be saved into this
//! plain text file by accident. Credentials stay in memory only (see
//! DECISIONS.md, M2 credential storage, and the M3 secure store entry).

use crate::http::auth::NationName;
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// Keys that must never appear in the config file. Compared in lower case.
const SECRET_KEYS: [&str; 6] = [
    "password",
    "x-password",
    "pin",
    "x-pin",
    "autologin",
    "x-autologin",
];

/// Application configuration. A missing `updates_enabled` means the user
/// has not answered the first-launch prompt yet, so the prompt is shown and
/// updates stay off by default until then.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Config {
    /// Update checks on launch. None: not asked yet. Some(false): off.
    pub updates_enabled: Option<bool>,
    /// The user's nation, normalized for API use. None: not configured.
    pub nation: Option<NationName>,
}

impl Config {
    /// Parse config file text. Blank lines and lines starting with `#`
    /// (after trimming) are skipped. Unknown keys are ignored, for forward
    /// compatibility. A repeated known key overrides the earlier value.
    /// Secret keys, lines without `=`, and invalid values are errors that
    /// state the line number and the next step.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let mut config = Config::default();
        for (index, raw_line) in text.lines().enumerate() {
            let line_number = index + 1;
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(ConfigError::InvalidLine {
                    line: line_number,
                    reason: "expected key=value".to_string(),
                });
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            if SECRET_KEYS.contains(&key.as_str()) {
                return Err(ConfigError::InvalidLine {
                    line: line_number,
                    reason: format!(
                        "{key} stores a secret, and secrets are never stored in this file. \
                         Remove this line and keep credentials out of the config file"
                    ),
                });
            }
            match key.as_str() {
                "updates_enabled" => {
                    config.updates_enabled =
                        Some(parse_bool(value).ok_or_else(|| ConfigError::InvalidLine {
                            line: line_number,
                            reason: format!(
                                "updates_enabled={value:?} is not a boolean. \
                                 Use true or false"
                            ),
                        })?);
                }
                "nation" => {
                    if value.is_empty() {
                        config.nation = None;
                    } else {
                        config.nation = Some(NationName::new(value).map_err(|err| {
                            ConfigError::InvalidLine {
                                line: line_number,
                                reason: format!("nation is not usable: {err}"),
                            }
                        })?);
                    }
                }
                _ => {}
            }
        }
        Ok(config)
    }

    /// Serialize to the on-disk format. Unset values are omitted, so an
    /// unanswered prompt stays unanswered until the user answers it.
    pub fn to_file_text(&self) -> String {
        let mut out = String::from("# nstui configuration. Secrets are never stored here.\n");
        if let Some(enabled) = self.updates_enabled {
            out.push_str(&format!("updates_enabled={enabled}\n"));
        }
        if let Some(nation) = &self.nation {
            out.push_str(&format!("nation={}\n", nation.as_str()));
        }
        out
    }

    /// Load the config at `path`. A missing file is not an error: it loads
    /// as defaults, which triggers the first-launch prompt.
    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|err| match err {
                ConfigError::InvalidLine { line, reason } => ConfigError::InFile {
                    path: path.to_path_buf(),
                    line,
                    reason,
                },
                other => other,
            }),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
            Err(err) => Err(ConfigError::Io {
                path: path.to_path_buf(),
                reason: format!("could not read the file: {err}"),
            }),
        }
    }

    /// Save the config at `path`, creating the parent directory first.
    /// The write goes to a temporary file in the same directory and is
    /// renamed over the target, so a crash mid-write cannot leave a half
    /// written config. On Unix the file is created with mode 600.
    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|err| ConfigError::Io {
                    path: parent.to_path_buf(),
                    reason: format!("could not create the directory: {err}"),
                })?;
            }
        }
        let temp_path = temp_path_for(path);
        write_temp(&temp_path, self.to_file_text().as_bytes()).map_err(|err| ConfigError::Io {
            path: temp_path.clone(),
            reason: format!("could not write the file: {err}"),
        })?;
        std::fs::rename(&temp_path, path).map_err(|err| {
            let _ = std::fs::remove_file(&temp_path);
            ConfigError::Io {
                path: path.to_path_buf(),
                reason: format!("could not replace the file: {err}"),
            }
        })?;
        Ok(())
    }
}

/// The default config path for this platform. See the module docs.
pub fn default_config_path() -> Result<PathBuf, ConfigError> {
    default_config_path_from(
        std::env::var_os("APPDATA"),
        std::env::var_os("XDG_CONFIG_HOME"),
        std::env::var_os("HOME"),
    )
}

/// Platform path selection, separated from the environment so it can be
/// tested. On Windows only `appdata` is used. Elsewhere `xdg_config_home`
/// wins over `home` joined with `.config`.
pub fn default_config_path_from(
    appdata: Option<OsString>,
    xdg_config_home: Option<OsString>,
    home: Option<OsString>,
) -> Result<PathBuf, ConfigError> {
    #[cfg(windows)]
    {
        let _ = (&xdg_config_home, &home);
        let base = non_empty(appdata).ok_or(ConfigError::NoConfigDir {
            variable: "APPDATA",
        })?;
        return Ok(PathBuf::from(base).join("nstui").join("config.txt"));
    }
    #[cfg(not(windows))]
    {
        let _ = &appdata;
        if let Some(base) = non_empty(xdg_config_home.clone()) {
            return Ok(PathBuf::from(base).join("nstui").join("config.txt"));
        }
        let home = non_empty(home).ok_or(ConfigError::NoConfigDir { variable: "HOME" })?;
        Ok(PathBuf::from(home)
            .join(".config")
            .join("nstui")
            .join("config.txt"))
    }
}

fn non_empty(value: Option<OsString>) -> Option<OsString> {
    value.filter(|value| !value.is_empty())
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

fn temp_path_for(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(unix)]
fn write_temp(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

#[cfg(not(unix))]
fn write_temp(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)
}

/// Typed config errors. Display states what failed and what to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// No directory variable is set, so no path can be chosen.
    NoConfigDir {
        /// The variable that was expected, for example APPDATA.
        variable: &'static str,
    },
    /// A line in the file is invalid.
    InvalidLine {
        /// 1-based line number.
        line: usize,
        /// Why the line is invalid, and what to do.
        reason: String,
    },
    /// An invalid line, with the file path attached after loading.
    InFile {
        /// Path of the config file.
        path: PathBuf,
        /// 1-based line number.
        line: usize,
        /// Why the line is invalid, and what to do.
        reason: String,
    },
    /// Reading, creating, writing, or renaming a file failed.
    Io {
        /// Path involved in the failure.
        path: PathBuf,
        /// What failed.
        reason: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::NoConfigDir { variable } => write!(
                f,
                "no config directory: {variable} is not set. \
                 Set {variable} and run nstui again."
            ),
            ConfigError::InvalidLine { line, reason } => {
                write!(
                    f,
                    "config line {line}: {reason}. Fix the line and try again."
                )
            }
            ConfigError::InFile { path, line, reason } => write!(
                f,
                "config {} line {line}: {reason}. Fix the line or delete the file and try again.",
                path.display()
            ),
            ConfigError::Io { path, reason } => write!(
                f,
                "config file {}: {reason}. Check the path and permissions, then try again.",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::{default_config_path_from, temp_path_for, Config, ConfigError};
    use std::ffi::OsString;
    use std::path::PathBuf;

    fn must_nation(value: &str) -> crate::http::auth::NationName {
        match crate::http::auth::NationName::new(value) {
            Ok(nation) => nation,
            Err(err) => panic!("unexpected nation error: {err}"),
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("nstui-config-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn parse_defaults_comments_and_unknown_keys() {
        let config = match Config::parse("\n# a comment\nunknown_key=whatever\n") {
            Ok(config) => config,
            Err(err) => panic!("unexpected parse error: {err}"),
        };
        assert_eq!(config, Config::default());

        let config = match Config::parse("  updates_enabled = false \n# note\nnation=Test Landia\n")
        {
            Ok(config) => config,
            Err(err) => panic!("unexpected parse error: {err}"),
        };
        assert_eq!(config.updates_enabled, Some(false));
        assert_eq!(config.nation, Some(must_nation("test_landia")));
    }

    #[test]
    fn parse_rejects_secret_keys_and_bad_lines() {
        for text in [
            "password=hunter2\n",
            "X-Pin=1234\n",
            "autologin=abc\n",
            "updates_enabled=maybe\n",
            "no_equals_sign\n",
            "nation=bad/name\n",
        ] {
            match Config::parse(text) {
                Ok(_) => panic!("expected an error for {text:?}"),
                Err(ConfigError::InvalidLine { line: 1, .. }) => {}
                Err(err) => panic!("wrong error for {text:?}: {err}"),
            }
        }
    }

    #[test]
    fn last_value_wins_and_empty_nation_clears() {
        let config = match Config::parse("updates_enabled=true\nupdates_enabled=false\nnation=\n") {
            Ok(config) => config,
            Err(err) => panic!("unexpected parse error: {err}"),
        };
        assert_eq!(config.updates_enabled, Some(false));
        assert_eq!(config.nation, None);
    }

    #[test]
    fn round_trip_through_file_text() {
        let config = Config {
            updates_enabled: Some(true),
            nation: Some(must_nation("testlandia")),
        };
        let parsed = match Config::parse(&config.to_file_text()) {
            Ok(parsed) => parsed,
            Err(err) => panic!("unexpected parse error: {err}"),
        };
        assert_eq!(parsed, config);

        let unanswered = Config::default().to_file_text();
        assert!(!unanswered.contains("updates_enabled"));
        assert!(!unanswered.contains("nation="));
    }

    #[test]
    fn missing_file_loads_as_defaults_and_save_round_trips() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("nstui").join("config.txt");
        let loaded = match Config::load_from(&path) {
            Ok(loaded) => loaded,
            Err(err) => panic!("missing file must load as defaults: {err}"),
        };
        assert_eq!(loaded, Config::default());

        let config = Config {
            updates_enabled: Some(false),
            nation: Some(must_nation("testlandia")),
        };
        match config.save_to(&path) {
            Ok(()) => {}
            Err(err) => panic!("unexpected save error: {err}"),
        }
        let loaded = match Config::load_from(&path) {
            Ok(loaded) => loaded,
            Err(err) => panic!("unexpected load error: {err}"),
        };
        assert_eq!(loaded, config);
        assert_eq!(
            temp_path_for(&path).extension().and_then(|e| e.to_str()),
            Some("tmp")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn path_resolution_prefers_xdg_then_home() {
        let xdg: Option<OsString> = Some(OsString::from("/xdg"));
        let home: Option<OsString> = Some(OsString::from("/home/tester"));
        let appdata: Option<OsString> = Some(OsString::from("/appdata"));

        let path = match default_config_path_from(appdata.clone(), xdg.clone(), home.clone()) {
            Ok(path) => path,
            Err(err) => panic!("unexpected path error: {err}"),
        };
        assert_eq!(path, PathBuf::from("/xdg/nstui/config.txt"));

        let path = match default_config_path_from(appdata, None, home) {
            Ok(path) => path,
            Err(err) => panic!("unexpected path error: {err}"),
        };
        assert_eq!(path, PathBuf::from("/home/tester/.config/nstui/config.txt"));

        let err = default_config_path_from(None, None, None);
        assert!(matches!(err, Err(ConfigError::NoConfigDir { .. })));
    }

    #[cfg(windows)]
    #[test]
    fn path_resolution_uses_appdata() {
        let path = match default_config_path_from(
            Some(OsString::from(r"C:\Users\tester\AppData\Roaming")),
            None,
            None,
        ) {
            Ok(path) => path,
            Err(err) => panic!("unexpected path error: {err}"),
        };
        assert!(path.ends_with("nstui\\config.txt") || path.ends_with("nstui/config.txt"));
    }
}
