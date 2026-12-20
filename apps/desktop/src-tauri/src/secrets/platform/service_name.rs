//! The name a system store files Cmdr's items under: the Keychain service on macOS, the
//! Credential Manager target prefix on Windows. Instance-suffixed off prod, so a stray dev or E2E
//! launch on a system store can't mix into prod credentials.

use std::sync::OnceLock;

/// Prod (unsuffixed) service name. Prod runs leave `CMDR_INSTANCE_ID` unset and land here so
/// existing entries keep working bit-for-bit.
const PROD_SERVICE_NAME: &str = "Cmdr";

/// Cache the resolved service name across the process. The env var only changes if the
/// process re-execs, so reading it once is the right shape. Tests use a separate pure helper
/// (`compute_service_name`) so the cache here doesn't leak between cases.
static SERVICE_NAME_CACHE: OnceLock<String> = OnceLock::new();

/// Pure helper for `service_name()`: compute the service name from an instance ID string. Empty
/// / whitespace input is treated as unset (matching the wrapper-side convention in
/// `instance-id.js` where the env var either holds a non-empty value or is absent). Unset →
/// `"Cmdr"`; set → `"Cmdr-<instance>"`.
fn compute_service_name(instance_id: Option<&str>) -> String {
    service_name_for(instance_id, crate::config::BUNDLE_ID)
}

/// [`compute_service_name`] with the bundle id injected, so a fork's naming is testable from a
/// test build (which always carries the upstream id).
fn service_name_for(instance_id: Option<&str>, bundle_id: &str) -> String {
    let base = base_service_name(bundle_id);
    match instance_id {
        Some(s) if !s.trim().is_empty() => format!("{base}-{}", s.trim()),
        _ => base.to_string(),
    }
}

/// Official Cmdr keeps `"Cmdr"`; a fork built under its own identity (`config::is_fork_build`)
/// names its items after that identity, so it never reads or overwrites official Cmdr's
/// credentials (which a differently signed app can't use without a Keychain prompt anyway).
fn base_service_name(bundle_id: &str) -> &str {
    if bundle_id == crate::config::UPSTREAM_BUNDLE_ID {
        PROD_SERVICE_NAME
    } else {
        bundle_id
    }
}

/// Resolve the service name from `CMDR_INSTANCE_ID`, cached for the process lifetime. Prod stays
/// on `"Cmdr"`; any non-empty instance ID maps to `"Cmdr-<instance>"` so dev / E2E / per-worktree
/// runs never stomp on prod credentials.
pub(super) fn service_name() -> &'static str {
    SERVICE_NAME_CACHE.get_or_init(|| {
        let instance = std::env::var("CMDR_INSTANCE_ID").ok();
        compute_service_name(instance.as_deref())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_instance_yields_prod_service_name() {
        assert_eq!(compute_service_name(None), "Cmdr");
    }

    #[test]
    fn empty_instance_treated_as_unset() {
        // Mirrors instance-id.js: empty string is the "no instance" sentinel, never a
        // legitimate suffix. Without this branch a stray `CMDR_INSTANCE_ID=` would write to
        // `Cmdr-` and silently fork off prod credentials.
        assert_eq!(compute_service_name(Some("")), "Cmdr");
        assert_eq!(compute_service_name(Some("   ")), "Cmdr");
    }

    #[test]
    fn dev_instance_suffixes_service_name() {
        assert_eq!(compute_service_name(Some("dev")), "Cmdr-dev");
        assert_eq!(compute_service_name(Some("dev-foo")), "Cmdr-dev-foo");
    }

    #[test]
    fn e2e_instance_suffixes_with_full_id() {
        assert_eq!(
            compute_service_name(Some("e2e-nonmtp1-12345")),
            "Cmdr-e2e-nonmtp1-12345"
        );
        assert_eq!(compute_service_name(Some("e2e-mtp-99999")), "Cmdr-e2e-mtp-99999");
    }

    /// Document the once-cache contract: `service_name()` reads the env once via `OnceLock`,
    /// so the first call wins for the process lifetime. Tests use `compute_service_name`
    /// directly to avoid coupling test order to the cache.
    #[test]
    fn service_name_caches_first_resolution() {
        let first = service_name();
        let second = service_name();
        assert_eq!(
            first, second,
            "service_name() must return the cached value on repeat calls"
        );
        // Also assert the cache content is non-empty so a future refactor that returns "" by
        // accident is caught here, not in production.
        assert!(!first.is_empty());
    }

    #[test]
    fn a_fork_build_names_its_items_after_its_own_identity() {
        assert_eq!(service_name_for(None, "com.haxny.cmdr"), "com.haxny.cmdr");
        assert_eq!(service_name_for(Some("dev"), "com.haxny.cmdr"), "com.haxny.cmdr-dev");
        assert_eq!(service_name_for(None, crate::config::UPSTREAM_BUNDLE_ID), "Cmdr");
    }
}
