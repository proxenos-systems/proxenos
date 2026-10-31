// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Structural request attribution.

use proxenos_types::SandboxId;

/// Who a request arrived from — established **structurally by the ingress
/// source**, never read from request contents (design-notes decision 5;
/// Principle 14). Injected into the `axum` request extensions by the serve path;
/// milestone 7.2's dispatch renders it into the `route.decided` requestor-context
/// field via [`Attribution::context_str`].
#[derive(Debug, Clone)]
pub enum Attribution {
    /// The opt-in host loopback listener (`PROXENOS_HTTP_LISTEN`).
    HostLoopback,
    /// A per-sandbox inference channel — the channel *is* the identity. Wired in
    /// milestone 7.4; the variant exists now so the serve seam is complete.
    Sandbox(SandboxId),
}

impl Attribution {
    /// The `route.decided` requestor-context rendering: `host-loopback` or
    /// `sandbox:<uuid>`. Defined here so the rendering lives with the type;
    /// consumed by 7.2 dispatch.
    pub fn context_str(&self) -> String {
        match self {
            Attribution::HostLoopback => "host-loopback".to_string(),
            Attribution::Sandbox(id) => format!("sandbox:{}", id.0),
        }
    }

    /// The envelope's `actor_sandbox`: the channel's sandbox, or `None` for
    /// the host listener, which authenticates no caller. Shared by
    /// `route.decided` and the egress verdict rows (`docs/future/0150`).
    pub fn sandbox(&self) -> Option<SandboxId> {
        match self {
            Attribution::Sandbox(id) => Some(*id),
            Attribution::HostLoopback => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn host_loopback_context() {
        assert_eq!(Attribution::HostLoopback.context_str(), "host-loopback");
    }

    #[test]
    fn sandbox_context_carries_the_id() {
        let id = SandboxId(Uuid::from_u128(7));
        assert_eq!(
            Attribution::Sandbox(id).context_str(),
            "sandbox:00000000-0000-0000-0000-000000000007"
        );
    }
}
