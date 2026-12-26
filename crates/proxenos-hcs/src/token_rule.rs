// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Whose rights a shared folder gets (owed release-readiness/t6/03): the rules
//! about the connected process's token, apart from the calls that read and cut it
//! (`user_token`, Windows only), so their tables run on every platform.

/// `LocalSystem`, in the form that a token's user is read in.
const LOCAL_SYSTEM: &str = "S-1-5-18";

/// The integrity level of a user's ordinary programs
/// (`SECURITY_MANDATORY_MEDIUM_RID`).
pub(crate) const MEDIUM_LEVEL: u32 = 0x2000;

/// Why the connected process's token gives a share no rights.
#[derive(Debug, thiserror::Error)]
pub enum UserTokenError {
    /// LocalSystem has no fewer rights to be cut down to.
    #[error("it runs as LocalSystem, and a share must have a user's rights")]
    LocalSystem,
    /// The process id has gone to a process of somebody else, or the pipe's own
    /// answer was about another client.
    #[error("it runs as {process}, and the pipe's client is {pipe}")]
    OtherUser {
        /// The user of the process's token.
        process: String,
        /// The user that the pipe reported.
        pipe: String,
    },
    /// The token still has more than a user's ordinary rights after the cut.
    #[error("its token without admin rights still has {0}")]
    StillPrivileged(String),
    /// A call on the token failed.
    #[error("{context}: {source}")]
    Io {
        /// What was being attempted.
        context: &'static str,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
}

/// The user of the process's token against the one that the pipe reported.
pub(crate) fn check_user(process: &str, pipe: &str) -> Result<(), UserTokenError> {
    if process != pipe {
        return Err(UserTokenError::OtherUser {
            process: process.to_owned(),
            pipe: pipe.to_owned(),
        });
    }
    if process == LOCAL_SYSTEM {
        return Err(UserTokenError::LocalSystem);
    }
    Ok(())
}

/// What decides whether a cut token is a user's ordinary one.
#[derive(Debug, Clone)]
pub(crate) struct TokenFacts {
    /// Windows calls it elevated.
    pub elevated: bool,
    /// Its integrity level.
    pub level: u32,
    /// `BUILTIN\Administrators` is in it for more than denials.
    pub administrator: bool,
    /// The privileges it holds, enabled or not, that pass over access lists.
    pub past_access_lists: Vec<&'static str>,
}

/// Refuse a token that the cut left with more than a user's ordinary rights.
/// `CreateRestrictedToken` answers success, not what it did.
pub(crate) fn check_cut(facts: &TokenFacts) -> Result<(), UserTokenError> {
    let mut left: Vec<String> = Vec::new();
    if facts.elevated {
        left.push("elevation".into());
    }
    if facts.administrator {
        left.push("the Administrators group".into());
    }
    if facts.level > MEDIUM_LEVEL {
        left.push(format!("integrity level {:#x}", facts.level));
    }
    left.extend(facts.past_access_lists.iter().map(ToString::to_string));
    if left.is_empty() {
        Ok(())
    } else {
        Err(UserTokenError::StillPrivileged(left.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: &str = "S-1-5-21-1-2-3-1001";

    #[test]
    fn only_the_pipes_own_user_gives_a_share_its_rights() {
        check_user(USER, USER).unwrap();
        for (process, pipe) in [
            ("S-1-5-21-1-2-3-1002", USER),
            (USER, "S-1-5-18"),
            ("S-1-5-18", USER),
            (USER, ""),
        ] {
            let error = check_user(process, pipe).unwrap_err();
            assert!(
                matches!(error, UserTokenError::OtherUser { .. }),
                "{process} on {pipe}: {error}"
            );
        }
    }

    #[test]
    fn local_system_gives_no_share_its_rights() {
        let error = check_user("S-1-5-18", "S-1-5-18").unwrap_err();
        assert!(matches!(error, UserTokenError::LocalSystem), "{error}");
    }

    /// Each fact alone is enough, and the refusal names it.
    #[test]
    fn a_cut_token_with_more_than_a_users_rights_is_refused() {
        let ordinary = TokenFacts {
            elevated: false,
            level: MEDIUM_LEVEL,
            administrator: false,
            past_access_lists: Vec::new(),
        };
        check_cut(&ordinary).unwrap();
        let low = TokenFacts {
            level: 0x1000,
            ..ordinary.clone()
        };
        check_cut(&low).unwrap();

        for (facts, named) in [
            (
                TokenFacts {
                    elevated: true,
                    ..ordinary.clone()
                },
                "elevation",
            ),
            (
                TokenFacts {
                    administrator: true,
                    ..ordinary.clone()
                },
                "the Administrators group",
            ),
            (
                TokenFacts {
                    level: MEDIUM_LEVEL + 1,
                    ..ordinary.clone()
                },
                "integrity level 0x2001",
            ),
            (
                TokenFacts {
                    past_access_lists: vec!["SeBackupPrivilege"],
                    ..ordinary.clone()
                },
                "SeBackupPrivilege",
            ),
        ] {
            let error = check_cut(&facts).unwrap_err().to_string();
            assert!(error.ends_with(&format!("still has {named}")), "{error}");
        }
    }
}
