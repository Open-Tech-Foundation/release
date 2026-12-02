//! The third-party GitHub Actions the generated workflow uses, and the version each is pinned to.
//!
//! `init`/`upgrade` write these into `release.yml`, and `doctor` compares every workflow in the
//! repo against them, so the two can never disagree about what "current" means. Pins are major
//! tags (`@v7`): the action's own minor and patch fixes arrive without a regeneration, and a major
//! bump — the only kind that can change inputs or behaviour — happens here, deliberately.

/// One action the generator emits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    /// `owner/repo`, as written before the `@`.
    pub repo: &'static str,
    /// The major version the generator pins to.
    pub major: u64,
}

impl Action {
    /// The `uses:` value, e.g. `actions/checkout@v7`.
    pub fn uses(self) -> String {
        format!("{}@v{}", self.repo, self.major)
    }
}

/// v6.0.3 is the first release that initialises its clone with the repository's own object
/// format. Earlier versions always `git init` as SHA-1, and fetching from a SHA-256 repository
/// then fails with `fatal: mismatched algorithms: client sha1; server sha256`.
pub const CHECKOUT: Action = Action {
    repo: "actions/checkout",
    major: 7,
};
/// From v5 the action caches dependencies on its own when `package.json` names a package manager;
/// the generator turns that off (`package-manager-cache: false`), since a release workflow should
/// not build what it ships from a cache another workflow could have written.
pub const SETUP_NODE: Action = Action {
    repo: "actions/setup-node",
    major: 7,
};
pub const UPLOAD_ARTIFACT: Action = Action {
    repo: "actions/upload-artifact",
    major: 7,
};
/// From v8 a download whose digest does not match the upload fails the job instead of warning.
pub const DOWNLOAD_ARTIFACT: Action = Action {
    repo: "actions/download-artifact",
    major: 8,
};
pub const ATTEST_BUILD_PROVENANCE: Action = Action {
    repo: "actions/attest-build-provenance",
    major: 4,
};
/// v1 installs Deno 1.x by default; v2 installs Deno 2.x.
pub const SETUP_DENO: Action = Action {
    repo: "denoland/setup-deno",
    major: 2,
};
pub const SETUP_BUN: Action = Action {
    repo: "oven-sh/setup-bun",
    major: 2,
};
pub const PNPM_SETUP: Action = Action {
    repo: "pnpm/action-setup",
    major: 6,
};
/// The `freebsd`/`openbsd`/`netbsd` VM actions share one major version.
pub const VM_MAJOR: u64 = 1;

/// Every pinned action, for `doctor` to compare workflows against.
pub const ALL: &[Action] = &[
    CHECKOUT,
    SETUP_NODE,
    UPLOAD_ARTIFACT,
    DOWNLOAD_ARTIFACT,
    ATTEST_BUILD_PROVENANCE,
    SETUP_DENO,
    SETUP_BUN,
    PNPM_SETUP,
];

/// The first `actions/checkout` major that can clone a SHA-256 repository.
pub const CHECKOUT_SHA256_FROM: u64 = 6;

// The generated checkout must be able to clone a SHA-256 repository; checked at compile time.
const _: () = assert!(CHECKOUT.major >= CHECKOUT_SHA256_FROM);

/// A `uses:` reference split into the repo and its major version, when it is pinned to a version
/// tag. A commit-SHA pin or a branch (`@main`, `@stable`) carries no comparable version and is
/// `None`, as is a local `./action`.
pub fn parse_pin(uses: &str) -> Option<(&str, u64)> {
    let (repo, rev) = uses.split_once('@')?;
    let digits = rev.strip_prefix('v')?;
    let major = digits.split('.').next()?;
    if major.is_empty() || !major.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((repo, major.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_major_tags_and_full_versions() {
        assert_eq!(
            parse_pin("actions/checkout@v4"),
            Some(("actions/checkout", 4))
        );
        assert_eq!(
            parse_pin("actions/checkout@v4.2.1"),
            Some(("actions/checkout", 4))
        );
    }

    #[test]
    fn ignores_pins_without_a_version() {
        assert_eq!(parse_pin("dtolnay/rust-toolchain@stable"), None);
        assert_eq!(
            parse_pin("actions/checkout@11bd71901bbe5b1630ceea73d27597364c9af683"),
            None
        );
        assert_eq!(parse_pin("./.github/actions/setup"), None);
        assert_eq!(parse_pin("actions/checkout@v"), None);
    }
}
