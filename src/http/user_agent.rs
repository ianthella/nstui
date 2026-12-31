//! Informative User-Agent for NationStates requests.
//!
//! Format, decided in M2 on 2026-12-31 (see DECISIONS.md):
//! `nstui/<version> (https://github.com/ianthella/nstui; nation: <nation>)`
//! with the nation segment omitted before a nation is configured. This
//! identifies the tool and the using nation, as MASTER.md requires, and the
//! project URL gives the server a way to contact the maintainer. The
//! official docs require an informative UserAgent and return 403 without one.

use super::auth::NationName;
use super::error::HttpError;
use std::fmt;

/// Project URL named in the User-Agent.
pub const PROJECT_URL: &str = "https://github.com/ianthella/nstui";

/// A validated User-Agent string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserAgent(String);

impl UserAgent {
    /// Build a User-Agent for a package version, with an optional nation.
    pub fn new(version: &str, nation: Option<&NationName>) -> Result<Self, HttpError> {
        if version.is_empty()
            || !version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        {
            return Err(HttpError::InvalidRequest(format!(
                "version {version:?} cannot be used in a User-Agent"
            )));
        }
        let text = match nation {
            Some(nation) => format!(
                "nstui/{version} ({PROJECT_URL}; nation: {})",
                nation.as_str()
            ),
            None => format!("nstui/{version} ({PROJECT_URL})"),
        };
        Ok(UserAgent(text))
    }

    /// Build with this crate's package version. The version comes from the
    /// build, so it is trusted input and needs no validation fallback.
    pub fn current(nation: Option<&NationName>) -> Self {
        let version = env!("CARGO_PKG_VERSION");
        let text = match nation {
            Some(nation) => format!(
                "nstui/{version} ({PROJECT_URL}; nation: {})",
                nation.as_str()
            ),
            None => format!("nstui/{version} ({PROJECT_URL})"),
        };
        UserAgent(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UserAgent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::UserAgent;
    use crate::http::auth::NationName;
    use crate::http::error::HttpError;

    fn must<T>(result: Result<T, HttpError>) -> T {
        match result {
            Ok(value) => value,
            Err(err) => panic!("unexpected error: {err}"),
        }
    }

    #[test]
    fn format_with_and_without_nation() {
        let nation = must(NationName::new("Test Landia"));
        let with = must(UserAgent::new("0.1.0", Some(&nation)));
        assert_eq!(
            with.as_str(),
            "nstui/0.1.0 (https://github.com/ianthella/nstui; nation: test_landia)"
        );
        let without = must(UserAgent::new("0.1.0", None));
        assert_eq!(
            without.as_str(),
            "nstui/0.1.0 (https://github.com/ianthella/nstui)"
        );
    }

    #[test]
    fn invalid_versions_are_rejected() {
        assert!(UserAgent::new("", None).is_err());
        assert!(UserAgent::new("1.0 beta", None).is_err());
        assert!(UserAgent::new("1.0\n", None).is_err());
        assert!(UserAgent::new("1.0)", None).is_err());
    }

    #[test]
    fn current_uses_package_version() {
        let agent = UserAgent::current(None);
        assert!(agent.as_str().starts_with("nstui/"));
        assert!(agent.as_str().contains("github.com/ianthella/nstui"));
    }
}
