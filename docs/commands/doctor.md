# `release doctor`

**Audit the release setup. Read-only.**

```
release doctor            # report; exits non-zero if any error was found
release doctor --strict   # also exit non-zero on warnings
release doctor --json     # the same report as JSON, with the same exit code
```

Every other command acts at one moment: `check` gates a push, `version` cuts a release, `publish`
ships it. The failures that hurt most are the ones none of them can see at that moment — a
`release.toml` that parses, generates a workflow, and runs green while quietly shipping nothing.

`doctor` inspects the committed setup against what the adapters actually discover on disk, and
reports what breaks and how to fix it. It writes no files and touches no registry.

## Severity

Severity is about **consequence**, not confidence.

| Level | Meaning |
| --- | --- |
| **error** | A release will silently ship the wrong thing, or not ship at all. Exits non-zero. |
| **warning** | A release will work, but something is off that will bite later. |
| **suggestion** | A practice worth adopting; nothing is broken. |
| **info** | The resolved facts — every package, its tag, and how it ships. |

## Checks

| Code | Level | What it catches |
| --- | --- | --- |
| `tag-collision` | error | Two or more released packages share a `tag_format` with no `{name}`. They format to the same tag as soon as their versions meet, and the second then gets no GitHub Release of its own, with no error. *Not* flagged for a lockstep group (one version, one changelog, all publishing to a registry), where one tag is the point; see [configuration.md](../configuration.md). |
| `tag-collision-now` | error | Two packages already resolve to the same tag at their current versions. The tag gets one GitHub Release, so the others get none. The same lockstep exception applies. |
| `missing-package-block` | error / suggestion | A released package has no `[[package]]` block. An **error** when that breaks the release: the package has a build script nothing will run (no publish hook does either), or no package of its ecosystem is configured to publish, so the workflow has no job for it. Otherwise it still ships with the repo-wide settings, and this is a **suggestion**, as is any package `release version` has never cut: `publish` holds it back, so nothing can ship yet. |
| `stale-package-block` | error | A block names a package no enabled adapter discovers. Its generated jobs release nothing. |
| `unbuilt-publish` | error / suggestion | A package whose manifest declares a build script has no `command` in its block, so it is published without ever being built — for a package whose `files` points at `dist/`, an empty tarball. Not flagged when a `prepack`, `prepare` or `prepublishOnly` hook runs the build, since `npm publish` runs those. A **suggestion** until the package has had its first release. |
| `placeholder-release` | error | A package at `0.0.0` has a `## [0.0.0]` changelog section. `0.0.0` means no version was chosen yet, so `publish` never ships it, and with its notes no longer under `[Unreleased]` `version` does not offer it either. A `0.0.0` package *without* that section is only waiting for its first release, and is not flagged. |
| `discovery-matches-nothing` | error | A `[discovery] npm` entry matches no package. The list *is* the member set, so whatever it named is not released at all — and a glob matching nothing raises no error anywhere else. Entries are resolved on disk, so `./packages/*` and `packages/a/` work, and a `!` exclusion is never flagged. |
| `publish-without-build` | info | Packages that publish as-is: no build script was detected and their block sets no `command`. Usual for a crate, a JSR module or plain JS. A package that should ship compiled output and appears here needs a `command`. |
| `missing-changelog` | warning | Released packages have no changelog file. Under the curated strategy their `[Unreleased]` is empty by definition, so they are never offered for release. Reported once, listing every package. |
| `shared-changelog` | warning | Packages at different versions all write notes into one file, interleaving them under a single heading. A lockstep group sharing one changelog is *not* flagged — that is the point of lockstep. |
| `matrix-without-targets` | warning | A `matrix = true` package has no `[[package.targets]]`, so its build fans out to nothing. |
| `inert-tool-pin` | error | `otf_release_version` predates `v0.26.0`, the first release whose installer reads `OTF_RELEASE_VERSION`. The workflow fetches that older script, which always downloads the *latest* release — so CI does not build with the pinned version at all. |
| `unparseable-tool-pin` | warning | `otf_release_version` is not a version tag. |
| `old-tool-pin` | suggestion | CI builds with an older tool than the binary you are running locally. |
| `no-checksums` | suggestion | A build-only package ships assets with no `checksums.txt`, so a download cannot be verified as intact. |
| `no-attestation` | suggestion | A build-only package ships assets with no signed provenance. A checksum can be replaced by whoever replaced the asset; an attestation cannot. |
| `workflow-hand-edited` | warning | `.github/workflows/release.yml` no longer matches the hash stamped on it when it was generated. The next `release upgrade` discards the edit; express it in `release.toml` instead. |
| `stale-workflow` | error | `.github/workflows/release.yml` has no job for a configured package. It will be versioned and tagged, then build nothing. Run `release upgrade --force`. |
| `shared-legacy-tag-format` | warning | A repo-wide `legacy_tag_formats` entry has no `{name}` while several packages are released, so every package reads the same release history. Not flagged for a lockstep group, which shares that history. |
| `setup-action-missing` | error | A `[[setup]]` step points at `uses: ./…` with no `action.yml` in the repo. GitHub resolves the path against the checkout and fails the job at startup, before doing any work. A published `owner/repo@v1` is resolved by GitHub, so it is not checked against disk. See [build-setup.md](../build-setup.md). |
| `checkout-sha256` | error | A workflow in `.github/workflows/` checks out with `actions/checkout` older than v6 in a repository that uses SHA-256 object IDs. Those versions always clone as SHA-1, so every job fails at its first step with `fatal: mismatched algorithms: client sha1; server sha256`. Every workflow is checked, not only `release.yml`. |
| `outdated-action` | suggestion | A workflow pins an action `release` generates (`actions/checkout`, `actions/setup-node`, the artifact actions, …) to an older major version than `release` now emits. Branch and commit-SHA pins are not compared. For a generated workflow the fix is `release upgrade`. |
| `setup-targets-unknown` | warning | A `setup.targets` triple that no package the step applies to builds. It never matches `matrix.triple`, so the step is skipped on every row and the build fails later, at the command that needed the tool. |
| `setup-targets-never-runs` | warning | A `setup.targets` filter on a step no matrix package receives. The filter selects matrix rows and there are none, so the step is emitted in no job at all. |
| `setup-targets-redundant` | suggestion | A `setup.targets` filter naming every triple those packages build, so it selects nothing. For a step that reads `matrix.*` the filter is what keeps it out of jobs with no matrix, so the fix offered is `jobs = ["build"]`, not removal. |
| `setup-matrix-outside-build` | warning | A setup step reads `matrix.*` but also runs in jobs with no matrix, where the expression is an empty string. Add `jobs = ["build"]`. |
| `empty-ignore-paths` | suggestion | One or more released packages have an empty `publish.ignore_paths` list, which does nothing. Reported once for all of them. |
| `missing-workflow` | warning | No workflow in `.github/workflows` runs `release publish` or `release github-release`, so merging a release PR publishes nothing. Run `release upgrade`, unless something outside the repo publishes it. |
| `unknown-setting` | warning | `release.toml` sets a key nothing reads, usually a misspelling. Loading ignores it, so the default stays in force. |
| `token-publishing` | suggestion | Lists the packages published to npm or crates.io with a stored token. [`release trust`](./trust.md) moves them all to trusted publishing. |
| `trusted-publishing` | info | Lists the packages covered by `publish.trusted`. `doctor` asks no registry; `release trust --dry-run` does. |
| `trusted-publishing-inactive` | warning | `publish.trusted` is on, but `release.yml` does not grant `id-token: write`, so the stored tokens are still used. Run `release upgrade`. |
| `missing-repository` | warning | An npm package published with provenance (which trusted publishing from a public repo always adds) has no `repository` in its `package.json`. npm rejects it. |

## In CI

`doctor` exits non-zero on any error, so it works as a gate:

```yaml
- run: release doctor
```

Use `--strict` to fail on warnings too, once the repo is clean enough to hold that line.

## JSON

`--json` prints one object, for scripts, CI annotations and AI agents:

```json
{
  "healthy": false,
  "errors": 1,
  "warnings": 0,
  "suggestions": 0,
  "findings": [
    {
      "severity": "error",
      "code": "unbuilt-publish",
      "package": "@acme/lib",
      "message": "…",
      "fix": "…"
    }
  ]
}
```

`healthy` means no errors and no warnings. Match on `code` and `severity`; `message` and `fix` are
prose and may be reworded. `package` and `fix` are `null` when there is none. `severity` can also be
`info`, for facts rather than problems. If `release.toml` cannot be read, nothing is printed to
stdout and the error goes to stderr.

## See also

- [configuration.md](../configuration.md) — every setting `doctor` reads.
- [preflight.md](../preflight.md) — the changelog/tag gate that runs *during* a release.
