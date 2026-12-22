# Changelog

All notable changes to **otf-release** are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/), and this project
adheres to [Semantic Versioning](https://semver.org/). Work in progress lives under
`[Unreleased]` until it ships.

## [Unreleased]

## [0.47.0] - 2026-12-22

### Added

- **Trusted publishing to npm and crates.io.** With `trusted = true` under `[publish]`, the workflow
  publishes with its own identity instead of a stored token. npm plans to end direct publishing with
  tokens that bypass 2FA on February 28, 2027. The secrets remain as the fallback, used for packages
  not set up yet and for a first version, which registries do not accept any other way. See
  [trusted-publishing.md](docs/trusted-publishing.md).
- **`release doctor --json`** prints the report as JSON, for CI and AI agents, with the same exit code.
- **`release trust` sets up trusted publishing for every package in one run.** It turns the setting
  on, regenerates the workflow, and registers it with npm and crates.io, asking for 2FA once. npm
  deletes a setup that is not used within 2 days, so npm packages with nothing to publish are left for
  their next release. Running it again skips what is done. `doctor` lists the packages still on
  tokens, and reports a workflow without the needed permission and npm packages with no `repository`
  field.

### Fixed

- **Cargo dependencies under `[target.<cfg>]` and renamed ones are followed.** Only the three
  top-level tables were read, and only by key, so a sibling declared in
  `[target.'cfg(unix)'.dependencies]` or as `core = { package = "acme-core", path = "…" }` was not
  an internal dependency at all: its dependent was not released with it, could be published ahead of
  it, and kept a stale requirement. A rename with no `path` is still treated as an external crate.
- **A bumped Cargo requirement keeps its operator and precision.** Every requirement was replaced
  with the bare version, so an exact pin `=1.0.0` became `1.1.0`, which allows any later 1.x. It is
  now `=1.1.0`, and `1.0` becomes `1.1`. A trailing comment on the line survives too.
- **A `version` run that fails is undone.** A failed lockfile refresh, `post_version` hook or commit
  left the repo on the release branch with half-applied edits. They are now discarded and the
  original branch checked out. Cancelling at the review also removes files the run created, which
  it used to leave behind. A failed push keeps the release commit and says how to push it.
- **`doctor` no longer reports problems that are not there.** A lockstep crate with no `[[package]]`
  block set off two false tag collisions. A missing block was always an error, though a package that
  needs no build publishes without one; it is now an error only when the package would ship unbuilt
  or not at all. `[discovery] npm` entries such as `./packages/*`, `packages/a/` and `!packages/b`
  were said to match nothing. Lockstep groups were warned about a shared legacy tag format, and
  packages that are never released about empty `ignore_paths`. A package that a `prepack`, `prepare`
  or `prepublishOnly` hook builds was said to be published unbuilt. A package kept unreleased on
  purpose failed the audit over a missing block or build command, though `publish` holds it back; that
  is now a suggestion until its first release.
- **`doctor` no longer calls a broken setup healthy.** It now warns when no workflow runs `publish`
  or `github-release` (`missing-workflow`), and when `release.toml` has a key nothing reads
  (`unknown-setting`), such as a misspelled `attest`.
- **A tag shared by several packages is written after the last one is published.** It was written
  after the first, and `check` reads an existing tag as "released". If a later package failed, only
  re-running the failed jobs could ship it: any new run reported nothing to release.
- **A generic package is not published twice.** Its adapter always looked for the tag
  `name@version`, so under `v{version}` or any other `tag_format` it never saw that a version had
  shipped, and ran the publish command again.
- **Bumping a generic JSON manifest changes only the version.** A `version` field could rewrite the
  first `version` in the file, whichever object it sat in, and a nested field such as `app.version`
  sorted and reindented the whole file.
- **`[workspace] exclude` is honoured in Cargo workspaces.** Excluded crates under a `members` glob
  were offered for release.
- **`release version` no longer offers `0.0.0` as a first release.** `0.0.0` means no version was
  chosen yet, but a never-released package at `0.0.0` was offered "as-is", and picking that would
  have published `0.0.0`. It is now offered under Major, Minor and Patch (`0.0.0 -> 0.1.0`), and a
  bumped dependency no longer pulls such a package into a release. `publish` refuses `0.0.0` too, and
  `doctor` reports a `0.0.0` release that was already cut (`placeholder-release`).
- **A package is no longer told that another package's old tags are its own.** With `v{version}`
  declared as one package's `legacy_tag_formats`, its never-released siblings were warned that their
  history was hidden, and following that advice would have given them the wrong history.
- **`rc.10` counts as later than `rc.9`.** Tags of one version's prereleases were compared as text,
  so the last release of a package could be read as an older one.
- **A second release on the same day gets its own branch.** It reused `release/<date>`: the push was
  rejected while the first PR was open, and a release commit that had failed to push was discarded.
  The next one is now `release/<date>-2`.
- **`self-update` fails when the installer cannot be downloaded.** It reported a successful update.

## [0.46.0] - 2026-12-17

### Fixed

- **The release bump leaves a path-only dev-dependency path-only too.** 0.45.0 stopped the publish
  step from giving one a `version`, but the version bump still did: updating the crates that depend
  on a bumped sibling wrote a `version` into every dependency section, dev-dependencies included.
  The release commit then shipped the dev-dependency, and 2D-Engine 0.3.0's draw failed to publish
  with `otf-2d-engine-cpu = "^0.3.0"` not found. A dev-dependency with a path and no version is now
  left alone by the bump as well; a versioned dev-dependency and normal dependencies are still
  bumped.

## [0.45.0] - 2026-12-15

### Fixed

- **A crate whose tests use a later sibling publishes again.** Before `cargo publish`,
  `resolve_workspace_links` wrote a `version` onto every internal path dependency, dev-dependencies
  included. cargo drops a path-only dev-dependency on publish, but with a version it stays, and
  crates.io must hold the sibling first, while the publish order (dev edges left out since 0.44.0)
  may put the crate ahead of it. 2D-Engine's draw, whose tests render with its cpu backend, was
  published before cpu and failed with `no matching package named otf-2d-engine-cpu`. A path-only
  dev-dependency is now left as it is; one that already names a version is still bumped.

## [0.44.0] - 2026-12-02

### Fixed

- **`publish` and `snapshot` no longer fail on a dev-only dependency cycle.** The publish order
  followed dev-dependency edges, so a Rust workspace whose crates' tests use a test-support crate
  that depends back on them stopped with `dependency cycle among: …` before publishing anything,
  though `cargo publish` accepts it. Dev edges never ship, and the version cascade already skipped
  them; the order now does too. A cycle through real dependencies is still an error.

## [0.43.0] - 2026-12-02

### Changed

- **Generated workflows clone SHA-256 repositories.** The workflow now pins
  `actions/checkout@v7`. Versions before v6.0.3 always clone as SHA-1, so in a repository with
  SHA-256 object IDs every job failed at its first step with `fatal: mismatched algorithms: client
  sha1; server sha256`. The other actions move to their current majors too: `setup-node@v7`,
  `upload-artifact@v7`, `download-artifact@v8`, `attest-build-provenance@v4`, `setup-deno@v2`,
  `pnpm/action-setup@v6`. `setup-node` steps set `package-manager-cache: false`, so a release
  workflow still builds without a dependency cache, as it did under v4. Run `release upgrade` to
  regenerate.

### Added

- **`doctor` checks action versions in every workflow.** `checkout-sha256` (error) flags an
  `actions/checkout` older than v6 in a SHA-256 repository. `outdated-action` (suggestion) flags
  any action `release` generates that is pinned to an older major than it now emits. Every file
  in `.github/workflows/` is checked, including workflows `upgrade` does not write.
- **`doctor` lists packages that publish with no build step.** `publish-without-build` (info)
  names released packages with no detected build script and no `command`, so a package expected
  to ship compiled output is easy to spot.

## [0.42.0] - 2026-10-27

### Changed

- **A lockstep crate group can share one tag.** `doctor` no longer reports `tag-collision` when
  every package on a nameless `tag_format` (such as `v{version}`) has the same version, writes to
  the same changelog, and is `mode = "publish"`. Such a workspace releases as one tag and one GitHub
  Release while each crate still publishes to crates.io. A `build-only` member still collides,
  because its assets need a release of its own.

## [0.41.0] - 2026-10-07

### Added

- **Per-package build environment.** `env = { ES_RUNTIME_INSPECTOR = "1" }` on a `[[package]]` is
  emitted as `env:` on its build steps — forwarded into the guest for VM targets — and set by a
  local `release build`, so a local build and a CI build of the package match. Writing
  `$GITHUB_ENV` from a setup step only ever affected CI.
- **Setup steps can be scoped to a kind of job** with `jobs = ["build"]` (also `check-release`,
  `matrix`, `publish`, `github-release`). A package's steps reach all of its jobs, and only a matrix
  build has `matrix.triple`; a cache keyed on it no longer needs an every-triple `targets` filter to
  stay out of the others.
- **`upgrade` reports hand edits before overwriting them.** Generated workflows carry a SHA-256
  stamp; a file edited since generation has the lines regeneration would discard listed, then
  `upgrade` asks (or, with `--force`, overwrites and leaves the list as the record). `doctor`
  reports the drift as `workflow-hand-edited`.
- `doctor` warns (`setup-matrix-outside-build`) about a setup step that reads `matrix.*` but runs in
  jobs with no matrix, where the expression is empty.

### Fixed

- `doctor` no longer suggests dropping an every-triple `targets` filter from a step that reads
  `matrix.*` — the filter was what kept that step out of jobs with no matrix. It suggests
  `jobs = ["build"]` instead.
- A malformed setup step reports the actual field error rather than serde's "data did not match any
  variant of untagged enum".
- The generated Windows "Expose release command" step indents its `Out-File` line inside its `if`
  block, like the lines around it.

## [0.40.0] - 2026-10-07

### Fixed

- Cargo crates that were never published were reported as already published, so `publish` tagged
  them and created GitHub Releases without uploading anything, and still exited successfully.
  Run from the workspace root, `cargo info name@version` resolves the local workspace member and
  succeeds; the probe now passes `--registry crates-io` and ignores any answer read from a local
  path.

## [0.39.0] - 2026-10-07

### Added

- `version` can run on a feature branch: the release commit is added to that branch and its PR
  (opened if it has none), so a feature and its version bump merge together. On the default
  branch it still cuts `release/<date>`.
- `version` fetches tags from `origin` before planning, so a clone missing the tags CI pushed no
  longer offers an already-published version as a first release.
- Registry publishes (cargo, npm, JSR) retry: rate limits are waited out for the time the
  registry names, network failures and 5xx responses are retried with backoff, and the registry
  is checked before each retry so a version that landed is never sent twice.

### Changed

- Complete the config TUI's schema coverage with tool pins, secret names, npm discovery globs,
  publish ignore paths, binary settings, release packaging, custom tag formats, package legacy
  formats, custom target detail screens, manual package creation, and restoring inherited setup.
- Save TUI edits by patching the original TOML document, preserving unrelated comments, quote
  styles, formatting, target details, and extension values.

- Rename the executable from `otf-release` to `release`. Update generated workflows, installers,
  release asset names, and command documentation; retain support for older pinned installers and assets.

- **A setup step has its own screen in `config`, and *Build setup* is one row per step.** Four rows
  per step turned a two-step list into eight near-identical lines that read as noise rather than as
  an ordered list. The screen already had the right idiom: a package is one summary row that opens a
  detail view, and a setup step now works the same way. The row summarises what the step runs — its
  action, a command count for a script-only step, the number of targets when it is filtered — and
  enter opens its four fields, with *Add step* and *Remove step* either side. Esc retraces the way
  in, so a step opened from a package's screen returns to that package.

- **`config` picks setup targets from a checklist** of the triples the packages in scope actually
  build — a package's own declared targets, or the union across every package still on the repo-wide
  list — rather than taking a typed list. Checking none, or all, writes no filter. Typing a triple
  from memory is the one way to produce a filter that silently never matches, which `doctor` can
  only report after the fact as `setup-targets-unknown`.

### Fixed

- A new package merged to `main` is no longer published without going through `version`. `check`
  and `publish` now require a dated `## [version]` changelog section for the version, which only
  `version` writes; `publish` lists any package it held back. Snapshots are unaffected.

- Dev-dependencies no longer trigger releases. A package that only dev-depends on a bumped one gets
  its range updated without being released, and release commits no longer count as changes to a
  package.

- First releases that depend on each other now keep their manifest version. A crate picked as an
  initial release was bumped to a patch (`0.1.0` -> `0.1.1`) when another unreleased crate it
  depends on was released in the same run.

- Preserve custom target definitions when selecting build targets, correctly resolve musl target
  names, and edit hook commands, setup commands, and action inputs as separate entries so commas
  inside values are preserved. Long picker lists now scroll to the focused option.

- Expose npm publishing's **Provenance** toggle in the package config screen and preserve the
  reminder to run `release upgrade` after enabling signing. The saved setting enables
  `npm publish --provenance` and the generated workflow's `id-token: write` permission.

- Generated pnpm setup honors the repository's `packageManager` pin instead of forcing `latest`.
  Without a pin, known lockfile formats select a compatible pnpm major, including independent
  package directories. Applies to workflow generation through `init` and `upgrade`.

## [0.38.0] - 2026-08-15

### Added

- **`setup.targets` — confine a setup step to the matrix rows it supports.** A repo-wide installer
  is not automatically runnable everywhere its packages build; naming the triples it does support
  beats making the whole package opt out of a step its other legs want. Emitted as a
  `contains(fromJSON(…), matrix.triple)` guard, combined with the existing VM guard when both
  apply. It selects matrix rows, so a step naming `targets` is left out of a job that has no matrix
  rather than emitted with a guard that could never be true.

- **`doctor` reports three ways a `targets` filter goes wrong**, all of them silent in CI:
  `setup-targets-unknown` (warning) for a triple no package it applies to builds, which never
  matches and so skips the step on every row; `setup-targets-never-runs` (warning) for a filter on
  a step no matrix package receives, which is emitted in no job at all; and
  `setup-targets-redundant` (suggestion) for a filter naming every triple those packages build.

### Changed

- **`[setup]` is now a list, `[[setup]]`.** One job can run several steps, in the order the blocks
  appear. Real release pipelines do not have one setup step: a polyglot repo's npm packages may
  build through a task runner *and* a repo-local CLI, while the Rust matrix beside them needs only
  the first. The single `uses` this replaces could only serve that through a wrapper composite
  action per combination, forking the very definition that pointing `uses` at an action the repo
  already has exists to keep single.

  Not a breaking change: a single `[setup]` table still parses, read as a one-step list, so an
  existing `release.toml` keeps working unchanged. It is rewritten in list form on the first save
  from `config`.

- **`[package.setup]` is a list too, and still replaces the repo-wide one** rather than appending
  to it. `setup = []` opts a package out entirely, as an empty `[package.setup]` table did.
  Replace and not append is deliberate: the commonest reason a package declares a list is that it
  must run *less* than the repo does, and appending cannot express removal.

- **`init` keeps asking for setup steps until you say there are no more**, and `config` → *Build
  setup* edits the list — one row per field per step, with an *Add step* row at the end. Blanking a
  step's action and script removes it from the list.

## [0.37.0] - 2026-08-14

### Added

- **`[setup]` — one step run in every job of the generated workflow**, for a repo that builds and
  publishes through a tool the runner does not ship and no adapter knows about (a task runner, a
  bundler with its own `install.sh`, a private toolchain). It takes `uses` + `with` to point at a
  composite action the repo already has, or `run` commands. Neither existing mechanism could do
  this: hooks are executed by `otf-release publish` *after* the build step in the same job — and
  are themselves written in the tool — while an install folded into `command` both runs on
  contributors' machines via `otf-release build` and cannot use `$GITHUB_PATH`, whose writes only
  reach later steps. As its own step it can, so a composite action's PATH exports reach what
  follows. Emitted at most once per job. `init` asks for it and `config` → *Build setup* edits it.

  A `[package.setup]` block replaces it in one package's own jobs, and an empty table opts that
  package out — needed when the repo-wide installer cannot run everywhere: a `curl | bash` task
  runner supporting Linux/macOS/FreeBSD fails the `windows-latest` leg of a Rust matrix build, at a
  step that build never needed. Jobs belonging to no package always use the repo-wide block.

- **`doctor` reports a setup action that is not in the repo** (`setup-action-missing`, error).
  GitHub resolves `uses: ./…` against the checkout and fails the job at startup.

### Fixed

- **`doctor` no longer reports a freshly generated npm workflow as stale.** `stale-workflow`
  expected a `build-<pkg>` job for every package with a build command, but an inline-build package
  has none by design — the generator builds it inside `publish-<pkg>`. A workflow `init` had just
  written failed its own audit, and `upgrade --force` could never clear it. The check now expects
  the publish job for those packages, and still reports one that has no job at all.

## [0.36.0] - 2026-08-13

### Added

- **`doctor` reports a workflow that has no job for a configured package** (`stale-workflow`,
  error). `release.yml` is generated from `release.toml` and adding a `[[package]]` does not touch
  it, so a package configured after the last `upgrade` was versioned and tagged and then built
  nothing and attached nothing to its release. Nothing else in the tool reads the workflow, so the
  first sign was an empty GitHub Release.

- **npm packages can publish with provenance.** `provenance = true` in a `[[package]]` block passes
  `--provenance`, signing the tarball with the workflow's OIDC identity — the npm twin of `attest`
  for release assets. The workflow now grants `id-token: write` only when something actually signs:
  enabling npm used to request the scope and never use it.

- **`version --exclude-package`**, repeatable, matching `publish` and `check`. Previously the only
  way to hold a package back was to remember not to tick it in the picker.

- **`snapshot --dry-run`** prints the versions it would publish and stops. Snapshot rewrites every
  manifest and the lockfile in place with no restore, which is harmless on a runner and destructive
  in a working tree.

- **Registry secret names are configurable** via a `[secrets]` table (`npm`, `cargo`). The defaults
  are unchanged; an org with its own naming no longer has to hand-edit generated YAML and then
  avoid regenerating it.

- **`legacy_tag_formats` can be scoped to one package.** A format with no `{name}` — `v{version}` —
  matches any package's tag, so the repo-wide list handed one package's release history to every
  package in the repo. A crate that had never shipped therefore read as already released, stopped
  being offered as a first release, and was bumped from a version it never published. A
  `[[package]]` block can now carry its own `legacy_tag_formats`, which replaces the repo-wide list
  for that package. `doctor` reports a nameless repo-wide entry in a multi-package repo as
  `shared-legacy-tag-format`.

### Fixed

- **The `generated` changelog strategy now honours `publish.ignore_paths`.** Curated notes skipped
  a docs-only change because nobody writes an `[Unreleased]` entry for a README fix; generated notes
  read git directly and offered the package anyway. The same commit in the same repo produced a
  different release decision depending only on the changelog strategy. Both paths now share one
  rule.

## [0.35.0] - 2026-08-13

### Added

- **A package that has never shipped can release its current version as-is.** Every available bump
  skipped the version the author had already written down: a crate sitting at `0.1.0` with no tag
  anywhere could only be released as `0.2.0`. `version` now offers an *Initial releases* group,
  listed first and containing only packages with no tag under any configured format, which ships
  the manifest version unchanged. A peerDep on such a package still gets a patch rather than
  mirroring it — mirroring would re-release a version the dependent already published.

- **Preflight warnings appear on the review screen.** They were printed before the review opened,
  and the review is a full-screen TUI — so the alternate screen wiped them at exactly the moment
  they had to be read. Warnings now travel in the plan and render above the packages, in the TUI
  and in the `--dry-run` output.

- **The release review shows the git tag each package will get.** `tag_format` decides what
  `last_tag` reads back and whether two packages collide on one tag, and it was the one thing the
  review screen could not show — so changing it looked like it had done nothing. Every package in
  the plan now carries its formatted tag, in the TUI review and in the `--dry-run` table.

- **Preflight warns when a `tag_format` change orphans the release history.** Editing the format
  makes every tag written under the old one invisible to `last_tag`: the package reads as never
  released, notes are generated from the whole history, and nothing is diffed against its real last
  release. Nothing errored, so there was no way to notice. When a package has no history under the
  configured formats but a built-in format finds a tag, preflight names the tag it found and the
  exact `legacy_tag_formats` line to add. A genuine first release, which has no tag under any
  format, is not reported.

### Changed

- **`config` is a full-screen editor instead of a chain of prompts.** The old flow asked which
  area, then which setting, then the value — and a nine-item menu rendered in `inquire`'s
  seven-row window, so half the options sat behind scroll arrows and no setting showed what it was
  currently set to without opening it. Every setting, its current value, and every package now sit
  on one screen: `↑↓`/`jk` to move, `enter` to edit, `esc` to back out, `q` to leave. Editing opens
  a modal over the screen and closes back onto the same row. Unset values read as what the repo
  will actually do (`(repo default: v{version})`), and the footer carries the focused row's
  explanation. Built on the same `ratatui` foundation as the `version` review screen.

  It requires a terminal on stdin and stdout, and says so with an actionable error when it does not
  have one — the previous prompt-based editor also refused to run without a TTY, so nothing that
  worked before stopped working. `release.toml` remains the interface for anything scripted.

### Fixed

- **npm packages are published with the access their manifest asks for.** `npm publish` was always
  invoked with `--access public`, and a CLI `--access` overrides `publishConfig.access` — so a
  package declaring `"access": "restricted"` was published world-readable on its first release,
  irreversibly, since npm has no un-publish that makes a package private again. The flag now comes
  from `publishConfig.access`, defaulting to `public` only when the manifest has no opinion (a
  scoped package's first publish needs that).

- **`snapshot` no longer writes git tags.** It reused the publish flow's tagging step, so a repo
  running snapshots got one tag per commit on `main` — and because snapshot versions are built from
  the manifest's version core, those tags match the repo's `tag_format`. A snapshot tag could
  therefore become what `last_tag` returns for a package, zeroing `commit_count_since`, emptying
  preflight, and silently taking the package out of every future release. Snapshots publish to the
  registry only; their version already carries the commit hash.

- **Registry probes survive a transient failure.** `npm view` and `cargo info` — the read-only
  checks that decide whether a version is already published — ran once and aborted the release on
  any error, including a dropped connection *before anything had been published*. They now retry
  with exponential backoff on transient signals only; a 404, which is the expected "not published
  yet", still returns immediately. JSR's HTTP probe got the same treatment.

- **A hung external command is killed instead of holding the runner.** Every `npm`/`cargo`
  invocation now runs under a 15-minute cap — a hang guard, not a latency budget, since
  `cargo publish` legitimately blocks while crates.io indexes. Output is drained by reader threads
  so a child that outgrows the pipe buffer cannot deadlock the wait loop.

- **The snapshot workflow serializes its runs.** It fires on every push to `main` with no
  `concurrency` block, so two commits landing together published in parallel.
  `cancel-in-progress: false`, because cancelling mid-publish is the half-released state the
  guard exists to prevent. (The release workflow already had one.)

### Changed

- **`publish.ignore_paths` is seeded per adapter instead of empty.** `init` wrote an empty list for
  every package, which does nothing — so the first README-only or test-only release failed
  preflight for want of changelog notes, and `doctor` then reported the empty entries the tool
  itself had written. A package now starts with `**/*.md` plus its ecosystem's test layout
  (`__tests__`/`*.test.*`/`test/` for npm, `tests/`+`benches/` for cargo, `*_test.ts` for jsr,
  docs only for generic), whether it was configured by `init` or adopted later by `config`. Cargo
  unit tests inside `src/` are deliberately not covered — a `#[cfg(test)]` change usually rides
  along with the code it tests.

- **`doctor` reports repeated findings once.** `empty-ignore-paths` and `missing-changelog` printed
  one near-identical paragraph per package, so a six-package repo got six copies of the same
  sentence and the same fix. Each is now a single finding listing every package it applies to.

## [0.34.0] - 2026-08-13

### Added

- **`config` → *Packages* now lists packages the repo has but `release.toml` does not**, marked
  `[new]`. Adding a package sends you straight to this menu, and it used to be the one place the
  new package could not appear — the block list was read back from the file, and only *Ecosystems*
  re-scanned the repo. Listing writes nothing: picking a `[new]` entry asks whether to release it
  (writes its block, then drops into the field editor) or skip it (records it in `skip_publish`),
  and backing out leaves the file untouched.

- **`config` picks from lists instead of asking you to retype one.** `skip_publish` was a
  comma-separated text field that made you re-enter every package to change one; it is now a
  checklist over every package the repo knows about — including ones already skipped, which
  discovery cannot see precisely because they are skipped. `provider` is the same list `init`
  offers, `legacy_tag_formats` a checklist of the common patterns plus anything already configured,
  and a package's own tag format the repo-wide list with an *inherit* row on top. Free text is kept
  only where the value genuinely is free text: hook commands, build commands, globs, and paths.

- **Every command's output is styled, not just `config`'s.** `doctor` was the worst of it — a plain
  wall of text where the severity of a finding was a word you had to read. Its groups now carry the
  severity's colour and a marker (`✖` error, `!` warning, `›` suggestion, `·` info), the finding
  code is bold so the thing you grep for stands out from the prose, and the closing tally takes the
  colour of the worst thing in it. `init`, `version`, `publish`, `github-release`, `build`,
  `upgrade`, `snapshot`, hooks and `self-update` all print through the same marked helpers, and
  errors from any command use the same palette rather than looking like an escaped stack trace.

  Machine-readable output is deliberately untouched: `check` still prints bare `true`/`false` and
  `matrix` still prints bare JSON, so nothing that a workflow parses gained a decoration. Colour is
  dropped whenever stdout is not a terminal, so a `doctor` run redirected to a file or read by CI
  stays plain text.

- **The interactive prompts are restyled.** `◆` marks the question in progress and `✓` the ones
  already answered, the question itself is bold, and everything that is context rather than content
  — help lines, defaults, placeholders — is dimmed instead of competing with it. The option cursor
  is `❯`, scroll indicators are arrows, and errors get a red `✖`. Esc now renders as `back` rather
  than `<canceled>`, which read like a failure. List prompts show 12 rows before scrolling instead
  of 7, so an ordinary monorepo's package list is not a peephole. `config` opens with a one-line
  summary of what `release.toml` currently says, and the lines it prints between prompts are
  marked (`✓` written, `›` context, `!` needs attention) rather than bare text — colour is dropped
  automatically when stdout is not a terminal, so piped output and CI logs stay clean.

- **Esc goes back instead of quitting `config`.** Every prompt reported Esc as an error that
  unwound the whole session, so one stray press dropped you at the shell and lost your place. It
  now abandons the open prompt and returns to the menu above, saving nothing. At the root menu, one
  Esc arms the exit and a second one leaves; Ctrl-C still quits from anywhere.

### Fixed

- **This repo's own workflow ignored its `otf_release_version` pin.** It pinned `v0.25.0`, and that
  release's `install.sh` predates `OTF_RELEASE_VERSION` support — it hardcodes
  `releases/latest/download`, so every CI run installed whatever had shipped most recently rather
  than the pinned build. Visible in a run's log as a script fetched from `.../v0.25.0/install.sh`
  downloading from `.../releases/latest/download/...`. The pin is raised to `v0.32.0`, and `doctor`
  now reports any pin below `v0.26.0` as `inert-tool-pin`.

- **`install.sh` failed the whole job on a reset connection.** Downloading a multi-megabyte asset
  from a CI runner dies often enough to matter; curl's own reconnect gives up with exit 56 and the
  install aborted. The canonical asset name is now fetched with `--retry 5 --retry-delay 2`, plus
  `--retry-all-errors` where curl supports it, since plain `--retry` treats only timeouts and 5xx
  as transient. The legacy fallback names still fail fast — they are expected to 404, and retrying
  those would add ten seconds each.

## [0.33.0] - 2026-08-12

### Added

- **`otf-release doctor` — a read-only audit of the release setup.** Every other command acts at
  one moment, and the failures that hurt most are the ones none of them can see there: a
  `release.toml` that parses, generates a workflow, and runs green while quietly shipping nothing.
  `doctor` inspects the committed setup against what the adapters discover on disk and reports
  errors, warnings, suggestions, and the resolved facts — every package, its tag, and how it ships.
  Each finding names what breaks and the edit that fixes it.

  It catches the silent ones: packages sharing a `{name}`-less tag format (whose second GitHub
  Release is skipped as already-shipped, with no assets and no error), a package whose manifest
  declares a build but whose block configures none (publishing an empty `dist/`), a `[discovery]`
  entry matching nothing (dropping a package from the release entirely), and a block for a package
  no adapter finds. Exits non-zero on any error, so it works as a CI gate; `--strict` fails on
  warnings too. See [docs/commands/doctor.md](./docs/commands/doctor.md).

### Fixed

- **`config` could enable an ecosystem and leave a repo it could not release from.** `[discovery]`
  was written and the packages were discovered, but not one of them got a `[[package]]` block — so
  a package whose publish needs a build got no build step (npm packed an unbuilt `dist/`), and
  there was nowhere to scope a per-package `tag_format`, which is what keeps two independently
  versioned packages off one tag. Finishing the setup needed `init`, which rewrites the whole file
  and re-asks every question.

  Confirming *Ecosystems* now reconciles the blocks with what the adapters discover and reports
  what changed: a released package with no block gets one, carrying the build command its adapter
  detects (with npm's pack/publish hooks stripped, as `init` does) or identity only. Existing
  blocks are never rewritten, so a build matrix or a scoped tag format survives, and re-running is
  a no-op. A block is removed only when its ecosystem is switched off or the package moves into
  `skip_publish` — never because a single discovery run came back empty.

## [0.32.0] - 2026-08-12

### Added

- **A package can now scope its own `tag_format` and `changelog`.** Both were repo-wide, which a
  polyglot monorepo cannot always satisfy — a Rust workspace shipping a CLI under `v{version}` (the
  tag its installer and self-updater read) alongside independently versioned npm packages had no way
  to keep the two apart. Two packages formatting to the same tag was not a warning either:
  `github-release` treats an existing release as already shipped, so **a second build-only binary at
  the same workspace version silently attached no assets at all**. The rule is now: a repo-wide
  setting applies unless the package's own `[[package]]` block sets its own value.

  ```toml
  [[package]]
  name       = "es-dev-cli"
  adapter    = "crates.io"
  mode       = "build-only"
  command    = "cargo build --release --target {triple}"
  tag_format = "{name}@{version}"               # off the repo's product tag line
  changelog  = "crates/dev-cli/CHANGELOG.md"    # with notes of its own
  ```

  Both fields are optional and independent, so every existing `release.toml` behaves as before. A
  package that scopes its format deliberately does *not* fall back to the global one when reading
  its history — that is the tag line it was moved out of. Editable from `otf-release config` →
  *Packages*, and validated on load, so a format with no `{version}` or a changelog path outside
  the repo fails at parse time rather than mid-release.

- **`init` writes a `[[package]]` block for every package the repo releases**, not only those with
  a build step. A package its adapter publishes as-is (an npm package with no `build` script, a
  crate pushed straight to crates.io) gets a block carrying only its identity and an empty
  `command` — so there is always one place to configure a package, and per-package settings have
  somewhere to live. Packages in `skip_publish` get no block: the blocks describe what ships.

### Fixed

- **A repo with no root `package.json` generated a workflow that installed at the root and failed
  immediately.** Every npm job ran `npm ci` in the repo root, but a repo that declares its members
  in `[discovery] npm` has no root `package.json` *by construction* — that table exists for a
  polyglot repo whose root belongs to another ecosystem. `npm ci` there fails with "can only
  install with an existing package-lock.json", so no package was ever built or published. Such a
  repo now installs each package in its own directory, with the tool that package's own lockfile
  implies — which also fixes a repo whose packages use different package managers, something one
  repo-root detection could not express. The catch-all publish job, which builds nothing, installs
  nothing. A repo with a real root workspace is unchanged: one install, at the root.

- **A package with a `[[package]]` block but no build step was gated out of every release path.**
  The generated `check-release` job emitted a `release_<pkg>` output and an `--exclude-package` for
  *every* block, but build and publish jobs are only generated for a package that has a build
  command. A block without one — a JSR or generic package whose publish needs no build — was
  therefore removed from the catch-all `should_release` gate while having no job of its own to
  release it, so it never shipped. Both are now emitted only for packages that actually get their
  own jobs.

- **A cargo/JSR/generic repo that publishes packages with no build step generated no publish job
  at all.** The workflow decided which ecosystems to set up by looking for `[[package]]` blocks,
  and those repos had none, so `release.yml` came out with no `publish` job, no toolchain, and no
  registry token. Now that every released package has a block, the catch-all publish job is
  generated with the right toolchain and `CARGO_REGISTRY_TOKEN`/`NODE_AUTH_TOKEN` wiring.
  Existing repos pick this up by re-running `otf-release init`.

## [0.31.0] - 2026-08-11

- **npm — a polyglot monorepo could not release its JS packages at all.** Discovery read the
  member list from one place only: the root `package.json`'s `workspaces` globs. A repo whose root
  belongs to another ecosystem has no root `package.json` to put them in, so adding `"npm"` to
  `adapters` made `init`, `check`, `version`, and `publish` all fail with
  `reading manifest ./package.json: No such file or directory` — taking the repo's *working*
  crates.io release down with them. Adding a bare root `package.json` recovered the commands and
  still discovered nothing, silently, which reads as "npm is enabled and working".

  A missing root manifest is now an empty result rather than an error, so enabling npm can never
  break another adapter. And package locations can be declared in `release.toml` instead of in
  npm's own manifest:

  ```toml
  [discovery]
  npm = ["packages/*", "types"]
  ```

  `init` and `config` → *Ecosystems* write that list: they scan the repo, show every `package.json`
  with a `name` and a `version`, pre-check the publishable ones, and save what you confirm. The
  scan is a suggestion engine for setup only — release-time discovery stays declaration-driven,
  because a repo walk finds test fixtures and scaffolding templates just as happily as real
  packages. Repos that declare `workspaces` themselves are untouched: that declaration stays the
  single source of truth and no `[discovery]` table is written.

  This exists because the alternative is not a neutral edit. A root `workspaces` key is acted on
  by npm, pnpm, and bun — it hoists every member into one root `node_modules` behind a single
  lockfile — so a repo with independent per-package installs would have had to restructure how it
  installs, builds, and tests just to be discoverable.

  The lockfile refresh after a version bump is skipped when the root has neither a lockfile nor a
  `package.json`: there is no root install to run, and no root lockfile that could have gone stale.

- **npm — a pnpm monorepo discovered zero packages, silently.** pnpm is the one package manager
  that does not use `package.json`'s `workspaces` field, keeping its member list in
  `pnpm-workspace.yaml` instead. Discovery never read that file, so the repo looked like a
  single-package one whose private root was then skipped: no packages, no error, no note. Its
  `packages` key is now read and wins when present, since it is what actually installs the repo. A
  `pnpm-workspace.yaml` holding only a `catalog:` declares no members and falls through to
  `package.json` as before.

- **npm — a negated workspace pattern was ignored.** `!packages/private-app`, which npm, pnpm, and
  bun all accept, was globbed as a literal path, matched nothing, and silently excluded nothing —
  so a package the repo deliberately kept out of its workspace was still discovered and released.
  Exclusions now remove directories the other patterns matched.

- **crates.io — the same missing-root-manifest failure as npm.** A repo with no root `Cargo.toml`
  (crates under `rust/`, with the root belonging to another ecosystem) failed with
  `reading manifest ./Cargo.toml: No such file or directory` as soon as `"crates.io"` was enabled,
  taking every other adapter's release down with it. It is now an empty result.

## [0.30.0] - 2026-07-29

- **npm — a dependency pinned to a URL, path, or git ref was corrupted by `version`.** Internal
  range rewriting split the old range at its first digit and appended the new version, which is
  right for `^1.2.3` but destroys anything else that merely *contains* a digit. A website pinning
  a workspace package to its published tarball
  (`https://registry.npmjs.org/@scope/pkg/-/pkg-0.14.1.tgz` — the usual shape when the deploy has
  no access to the workspace `dist`) became
  `https://registry.npmjs.org/@scope/pkg/-/pkg-0.15.0`: `.tgz` lopped off, and pointing at a
  version that is not published until *after* the run. The lockfile refresh then failed and took
  the whole `version` command with it. `file:` paths, `git+ssh://…#v1.2.3`, `github:owner/repo#tag`,
  `npm:` aliases and compound ranges (`>=1.0.0 <2.0.0`) were mangled the same way.

  Only a single comparator followed by a complete `x.y.z` version is rewritten now; every other
  spec is left exactly as written, so it keeps resolving to the version it already names. The plan
  marks those rows `pinned spec, left unchanged` rather than showing an edit that will not happen —
  and range rows in general now preview the *actual* rewrite, so a `~` or `>=` range no longer
  displays as `^`.

## [0.29.0] - 2026-07-24

- **version — a package mid-prerelease could not cut a stable release.** Every bump was computed
  from the manifest, and a package mid-prerelease holds the *prerelease* there. So a package that
  had shipped `0.13.0` and was now on `1.0.0-beta.3` offered "Minor" as `1.0.0-beta.3` → `1.1.0`,
  silently skipping the unreleased `1.0.0` and dropping the beta line — with no way to reach the
  `0.14.0` that a minor on the stable line actually means.

  The two lines are now tracked independently. A stable bump on a package mid-prerelease reads its
  stable head from the last stable tag, so `0.13.0` + Minor is `0.14.0`; prerelease bumps still read
  the manifest, so continuing or graduating the beta is unchanged. Bump rows also render the version
  they produce (`@scope/pkg  0.13.0 -> 0.14.0  [1.0.0-beta.3 in flight]`) instead of just the
  current version, so the line being advanced is visible before selecting. A package with no stable
  tag, or one whose manifest is already stable, keeps reading the manifest — a tag must never pull a
  version backwards.

## [0.28.0] - 2026-07-22

- **adapters — a single-package repo discovered nothing.** The cargo adapter built its crate list
  purely from `[workspace] members`, and the npm adapter purely from `workspaces`. A plain
  `Cargo.toml` or `package.json` with no workspace section therefore matched no members and
  discovered *zero* packages — so `init` skipped the build-step questions without a word and wrote
  a `release.toml` with no `[[package]]` entries at all, leaving nothing to build or publish. Only a
  monorepo worked.

  Each adapter now classifies the repo from its root manifest *before* looking for members, rather
  than inferring the shape from whether a glob happened to match. A root manifest that declares a
  package and no workspace is a single-package repo, and the root is that package. A workspace takes
  its members from the globs — plus the root itself when the root manifest declares a package too,
  which cargo and npm both treat as a member and which was previously dropped on the floor.

  jsr had the inverse bug. It recovered the root package through an `if members.is_empty()` fallback,
  which cannot distinguish a single-package repo from a workspace whose globs match nothing — so an
  empty workspace published its own root as a package. It follows the same explicit split now, with
  a third case for a repo that has no root manifest yet (`init` scaffolds one, so that stays an
  empty result rather than an error).

- **adapters (cargo)** — A root `Cargo.toml` with neither `[package]` nor `[workspace]` is now a
  clear error instead of an empty package list.

- **init** — Says so when cargo discovery finds no publishable crates, rather than skipping the
  build-step questions in silence. Silence read as "this repo has no build step" when it actually
  meant "discovery came back empty", which is what kept the bug above invisible.

- **init (generic)** — The package picker marks manifests that are private to their registry:

  ```
  app  (v1.0.0, Node / npm, private)  — apps/web/package.json
  ```

  The scan lists every manifest carrying a version, and the label showed name, version, ecosystem,
  and path — nothing to distinguish a package its own manifest says not to publish. Selecting one
  there makes it a full release package, so the marker is read from `"private": true`
  (`package.json`), `publish = false` / `publish = []` (`Cargo.toml`), and `"publish": false`
  (`deno.json`, `jsr.json`). The remaining recognized manifests have no convention worth trusting
  and report unmarked rather than guess.

  It is a label, not a filter — private candidates are still listed and still selectable. "Private
  to a registry" is the *normal* state of a generic build-only package: a binary shipped through a
  GitHub Release never goes to crates.io or npm. Filtering those out would hide the main thing the
  generic adapter is for. Nothing is pre-selected, so the choice was always opt-in; now it is
  visibly so.

## [0.27.0] - 2026-07-20

- **workflow/init — supply chain.** Generated workflows no longer track a moving target for their
  own tooling. Both the installer script and the release it downloads are pinned to the tool version
  that generated the workflow:

  ```yaml
        env:
          OTF_RELEASE_VERSION: v0.25.0
        run: curl -fsSL https://raw.githubusercontent.com/Open-Tech-Foundation/release/v0.25.0/install.sh | bash
  ```

  Previously every generated job fetched `install.sh` from this repo's `main` and the binary from
  `releases/latest`. That put our default branch inside every consumer's pipeline — a push here
  executed in their CI with nothing merged on their side — and made their releases irreproducible,
  since the same commit could build with a different tool on a different day. Attestation does not
  cover this; it protects the downloaded binary, not the script that fetches it.

  `install.sh` and `install.ps1` now honour `OTF_RELEASE_VERSION` (a tag, or unset for `latest`,
  which stays the default for a human running the one-line install by hand). `otf-release upgrade`
  bumps both pins.
- **config** — New optional `otf_release_version` overriding that pin. The default — the generating
  binary's version — is right whenever the generator was itself a released build, which is every
  normal repo. It breaks for a repo that generates its own workflow from an unreleased tree: the pin
  would name a tag that does not exist yet, and the release could never install its own tooling.
  This repo sets it for exactly that reason.
- **ci** — The installer smoke test now asserts that a pinned version installs *that* version. A
  silently ignored pin would fall back to `latest` and leave every consumer floating with nothing to
  show for it.

- **ci** — Added an installer smoke test (`.github/workflows/installer-smoke.yml`). It runs
  `install.sh` on Ubuntu and macOS under both `sh` and `bash`, runs `install.ps1` on Windows, and
  asserts in each case that the installer exits 0 *and* that the installed binary actually runs. A
  third job serves a deliberately corrupted asset from a local fixture and asserts the installer
  refuses it, writes no binary, and refuses specifically because of the checksum — so the security
  behavior is guarded, not just the happy path.

  The scripts under test come from the checkout rather than `main`, so a pull request tests its own
  changes. It also runs on a daily schedule, because a new release can break the installers with no
  code change at all — which is precisely how the archive-rename breakage shipped. Both installer
  bugs in 0.26.0 (the release deadlock and the Windows `$LASTEXITCODE` leak) would have been caught
  here rather than in a release job.

- **install (Windows)** — `install.ps1` failed its GitHub Actions step *after installing
  successfully*. GitHub appends `exit $LASTEXITCODE` to every `pwsh` step, and the `gh auth status`
  probe added for provenance verification leaves a non-zero exit code behind on a runner where `gh`
  is unauthenticated. The install completed, printed its success messages, and the step then failed
  on a stale exit code from a check whose failure is explicitly non-fatal. Every native `gh` call
  now clears `$LASTEXITCODE` as soon as its result has been read, and the script ends by setting it
  to `0`. Setting the variable rather than calling `exit 0` keeps `irm | iex` from closing an
  interactive session.

- **install — fixes a release deadlock introduced in 0.26.0.** Provenance verification treated
  "cannot verify" as "verification failed" and aborted the install. GitHub Actions runners ship the
  `gh` CLI but leave it unauthenticated unless `GH_TOKEN` is set, so the fatal branch was the
  *default* branch in CI — the opposite of the documented best-effort behavior. Worse, it
  deadlocked: the release that would publish the first attestation could not run, because installing
  the tool already demanded one.

  The scripts now distinguish three states instead of two. No provenance published for the asset
  (any release predating attestation) is a note and installation proceeds. Provenance published but
  uncheckable — no `gh`, or `gh` unauthenticated — is a note, since inability to verify is not
  evidence of tampering. Provenance published and **failing** verification is fatal: that is a
  positive signal something replaced a signed asset, not an unknown. Existence is settled with an
  unauthenticated call to the attestations API keyed by the download's SHA-256.
  `OTF_RELEASE_REQUIRE_ATTESTATION=1` still turns every non-verified state into a hard failure.

## [0.26.0] - 2026-07-20

- **config** — New optional `executable` field for build-only packages, controlling whether the
  staged artifact is stored executable inside its release archive. Omitting it keeps the inference
  (executable unless `compress` is set, since a brotli-staged `.br` is data the install step
  decompresses, not a program); an explicit `true`/`false` overrides it. Use `false` for a
  build-only package shipping a payload rather than a program — a `.wasm`, a `.jar`, a model file —
  which no inference can detect. `include` files always keep their own mode.

  Deliberately an override rather than an opt-in: defaulting to *not* executable would silently
  ship archives whose binary needs a `chmod +x`, the exact bug the mode override exists to prevent.

- **github-release/config** — New `attest` field for build-only packages. `attest = true` adds an
  `actions/attest-build-provenance@v2` step to the generated release job and the `id-token: write` +
  `attestations: write` permissions it needs, signing every released asset with the workflow's OIDC
  identity. Consumers verify with `gh attestation verify <file> --repo <owner/repo>`.

  This closes the gap `checksums` cannot: a `checksums.txt` served from the same release proves an
  asset arrived **intact**, but an attacker who can replace the binary can replace the checksum
  beside it. Provenance is signed by GitHub and proves the asset was built by this repo's workflow
  from this commit — **authenticity**, not just integrity. The step's `subject-path` and the
  command's asset output directory come from one shared function (`github_release::assets_subdir`),
  so the glob cannot drift and silently sign nothing. Signing runs after the release is created, so
  a signing outage cannot block shipping.

  Off by default, because enabling it changes a workflow's permissions and `upgrade` must not do
  that silently. `init` proposes it (default yes) when configuring a build-only package.
- **install** — `install.sh` and `install.ps1` now verify what they download. The checksum from the
  release's `checksums.txt` is compared before install and a mismatch is fatal; build provenance is
  verified with `gh attestation verify` when the `gh` CLI is present. Set
  `OTF_RELEASE_REQUIRE_ATTESTATION=1` to make provenance mandatory instead of best-effort. Both
  checks run on the downloaded asset before it is unpacked, and both degrade cleanly against older
  releases that carry neither. Previously the only check was a magic-byte test, which distinguishes
  a binary from an HTML error page but accepts a malicious binary without complaint.
- **self** — This repo now publishes `checksums.txt` and provenance for its own releases.

- **github-release** — Fixed: the binary inside a release archive was **not executable**. v0.25.0's
  assets stored it as mode 644, so every extracted `otf-release` needed a `chmod +x` — the exact
  papercut archiving was meant to remove. The cause is upstream of the archiving code:
  `upload-artifact`/`download-artifact` zip the staged tree and drop POSIX permissions, so the
  binary always arrives at the release job non-executable no matter what the build produced. The
  archive writer now stores the binary member as mode `755` explicitly instead of inheriting it from
  disk. `include` files keep their own mode. Verified against both `.tar.gz` and `.zip`.
- **docs** — Corrected the "preserves the executable bit" claim in the README and docs, which was
  true of the archiving code in isolation but false of the actual CI pipeline.
- **install/README** — Documented FreeBSD in the install section and listed the published target set.

## [0.25.0] - 2026-07-20

- **install — required for 0.24.0 → next.** `install.sh` and `install.ps1` now unpack archive
  assets. Since 0.24.0 made archives the default, the next release publishes
  `otf-release-<os>-<arch>.tar.gz` / `.zip`, which the old installers could not fetch (they
  requested the bare name and 404'd) or validate (a gzip fails the ELF/PE magic check). Both scripts
  now try the archive name first, fall back to the bare name so older releases still install, and
  extract the binary before the existing "is this really an executable" guard runs. `self-update`
  reruns these scripts, so it is fixed by the same change. **Without this, the release after 0.24.0
  would have broken every `curl install.sh | bash`, including the tool's own CI jobs.**
- **install** — `install.sh` recognizes FreeBSD (`uname -s` = `freebsd`), so the FreeBSD asset is
  installable rather than published-but-unreachable.
- **self** — Added a FreeBSD x86_64 target to this repo's own `release.toml`, so the VM build path
  is exercised by a real release. aarch64 is left off: it is fully emulated and much slower.

## [0.24.0] - 2026-07-20

- **github-release — BREAKING.** Build-only binaries now ship as **archives by default**: a package
  that sets no `archive` key gets `"auto"` (`.zip` for Windows targets, `.tar.gz` elsewhere) instead
  of a raw, extensionless binary. Every asset therefore carries an extension, and the executable bit
  survives the download — a raw GitHub Release asset loses it, forcing a `chmod +x` on every install.
  Asset names change (`esrun-linux-x86-64` → `esrun-linux-x86-64.tar.gz`), so **any installer that
  downloads a release asset by name needs updating** before the next release. There is currently no
  way to opt back into raw binaries; an `archive = "none"` escape hatch can be added if one is
  wanted. `init` no longer offers "attach the raw binaries" — it asks only which format.
- **init** — `init` now offers `skip_publish` instead of leaving it to be hand-written. When a repo
  configures a `build-only` package but other discovered crates remain publishable, those crates are
  listed (pre-selected) and the answer is recorded. This closes a real footgun for binary-only Cargo
  workspaces: library crates carry no `publish = false`, nothing else stopped them, and the first
  `publish` run would have pushed them to crates.io. Skipped packages are still versioned in
  lockstep — only the registry push is suppressed. Repos that publish everything are never asked.

## [0.23.0] - 2026-07-20

- **targets** — Added FreeBSD build targets to the registry: `freebsd` / `x86_64`
  (`x86_64-unknown-freebsd`) and `freebsd` / `aarch64` (`aarch64-unknown-freebsd`), staged as
  `freebsd-x64` / `freebsd-arm64` and released as `<bin>-freebsd-<arch>`. Both are opt-in.

  GitHub hosts no FreeBSD runner, and cross-compiling from Linux does not work off the shelf —
  linking needs FreeBSD base-system libraries Rust does not ship, and `aarch64-unknown-freebsd` is
  tier 3 with no prebuilt `std`. So these targets build **natively inside a FreeBSD guest** on the
  Linux runner via `vmactions/freebsd-vm`, which makes every target the guest's host target and
  sidesteps both problems. `init` generates the full leg (boot, sync, `pkg install -y rust`, build,
  `copyback`). Note that the aarch64 leg is fully emulated and correspondingly slow.
- **targets** — New `vm` field on `[[package.targets]]` (and in the `matrix` JSON) marking a target
  that builds inside a VM guest rather than on the host runner. Host toolchain setup and cross prep
  are gated off for those rows. Generalizes to any `vmactions/<name>-vm` image; only FreeBSD ships
  in the registry today.
- **build** — New `otf-release build --stage-only` flag: skip the toolchain setup and build command
  and stage a binary an earlier step already produced. Required by VM targets (the compile happens
  in the guest, the staging on the host), and usable for any externally-built artifact — a container
  build, a Zig cross-compile, another action. A missing artifact now reports that the expected file
  was never produced instead of implying a build failure that never ran.
- **cargo** — Internal crates pinned in the root `[workspace.dependencies]` table (a `path` dep with
  an explicit `version`, referenced by members via `{ workspace = true }`) now have their version
  pins bumped in lockstep with the workspace version — previously only member `[dependencies]`
  sections were updated, so a workspace using the `[workspace.dependencies]` layout stranded stale
  pins that `cargo update`/publish could not resolve. Inherited `{ workspace = true }` member entries
  are also no longer given a conflicting `version` key. External pins (e.g. `serde`) are untouched.
- **targets** — Added musl (statically linked Linux) build targets to the registry: `linux-musl` /
  `x86_64` (`x86_64-unknown-linux-musl`) and `linux-musl` / `aarch64` (`aarch64-unknown-linux-musl`).
  Keyed under a distinct `linux-musl` OS name so they ship alongside the glibc `linux` targets with
  their own assets (`<bin>-linux-musl-<arch>`); `x86_64` builds self-contained, `aarch64` cross-links
  on the x64 runner. Both are opt-in (off by default) — select them in `init` or add a
  `name = "linux-musl"` target to `release.toml`.
- **github-release** — New first-class CI command `otf-release github-release` that owns the
  build-only release path end-to-end, so the generated `release.yml` no longer embeds inline
  `gh`/`awk`/`jq`/`sed` bash. It reads the package's version through its adapter (the same read
  `check`/`publish` use — never `cargo metadata | jq '.packages[0].version'`, which read whichever
  crate was first rather than the package's own), renders the tag from `tag_format`, builds the
  release body from `github_release_notes` (curated changelog / semantic commits / GitHub-generated,
  falling back to generated notes when a source is empty), renames the staged
  `bin/<stage_as>/<bin>` binaries into OS/arch assets (`<bin>-<os>-<arch>[.ext]`), and creates the
  Release idempotently. The generated `github-release-<pkg>` job is now a thin, stable call like the
  registry `publish` job — no `# edit me` version line. `otf-release upgrade` regenerates it into an
  existing workflow.
- **github-release/config** — Build-only packages can now ship the archives + checksums the old
  hand-written release scripts produced, via new `release.toml` fields: `archive` (`"tar.gz"` /
  `"zip"` / `"auto"` — `.zip` for Windows targets, `.tar.gz` elsewhere) packages each staged binary
  (preserving the executable bit), `include` bundles extra files (repo-relative paths or globs, e.g.
  `README.md`, `LICENSE`, `types/*.d.ts`) inside each archive, and `checksums = true` attaches a
  combined `sha256sum`-style `checksums.txt`. `init` prompts for these when configuring a build-only
  package. The generated workflow is unchanged — the binary reads them from `release.toml`.
- **init/discover** — Fixed package-name detection for a virtual Cargo workspace scanned from its
  own root: `init` passes `root = "."`, so the root `./Cargo.toml` had a parent of `.` with no
  `file_name()` and an unnamed workspace collapsed to the literal `package`. Discovery now
  canonicalizes to recover the real project directory name.

## [0.22.0] - 2026-07-18

- **publish** — `--exclude-package` (and `--package`) now keep the filtered package in the
  dependency graph as a known, resolvable node instead of dropping it before the graph is built. A
  dependent that references an excluded package — e.g. a JS package pinning a compiler published by
  its own job — no longer fails with `depends on unknown internal package`; the dependency resolves
  normally and the dependent publishes with it intact. The excluded package is simply skipped when
  choosing what to publish.

## [0.21.0] - 2026-07-18

- **workflow/init** — The generated catch-all `publish` job now waits on each dedicated
  `publish-<pkg>` job and gates on their results (`always() && … result != 'failure' && result != 'cancelled'`),
  so a dependent that exact-pins a package built by its own job (e.g. a JS package pinning a
  compiler) can no longer publish before — or despite a failed publish of — the package it pins.
  Added a top-level `concurrency: { group: release, cancel-in-progress: false }` so two quick pushes
  to `main` can't run two publish pipelines at once, and dropped the never-firing Windows install
  steps from every `ubuntu-latest` job (only the build matrix, which can run on Windows, keeps the
  PowerShell branch). `otf-release upgrade` regenerates these fixes into an existing workflow.
- **jsr** — Added native JSR ecosystem support. The tool can now auto-configure JSR/Deno packages, surgically update versions in `deno.json`/`deno.jsonc`/`jsr.json` and in internal workspace dependency ranges within the `"imports"` object, rewrite `workspace:*` specifiers before publication, query package publication state via registry API, and run JSR publishers. During `init`, if the JSR adapter is enabled but no JSR manifest exists, it prompts the user to scaffold a new `jsr.json` with smart default TypeScript entrypoint suggestions (`./src/index.ts`, `./mod.ts`, etc.) based on existing workspace files.

## [0.20.0] - 2026-07-18

- **init/npm** — Added `id-token: write` permission to the generated main release workflow
  when the npm adapter is active, allowing npm packages to publish with OIDC provenance.
- **internal** — Fixed the CI clippy failure (`clippy::too_many_arguments`, denied by `-D warnings`)
  by dropping two always-empty parameters (`needs`, `matrix_pubs`) and their now-dead
  artifact-download code from the workflow publish-job renderer — leftovers from the 0.18.0
  package-local refactor. The generated workflow is unchanged.

## [0.19.0] - 2026-07-16

- **npm/init** — The tool now owns the build for plain npm packages; npm just publishes. For a
  non-matrix npm publish package, `init` auto-detects its `package.json` `scripts.build` (no prompt)
  and generates a `publish-<pkg>` job that runs `npm run build` inline (scoped to the package
  directory) before `npm publish` — dropping the separate build job and cross-job artifact staging
  (`--artifacts-dir`). It also strips npm's pack/publish lifecycle hooks (`prepublish`,
  `prepublishOnly`, `prepack`, `prepare`) from `package.json` surgically, printing what it removed,
  so npm can't re-run a build behind the pipeline. Matrix npm packages (native binaries wrapped in
  npm) keep the build-job + staging path.

## [0.18.0] - 2026-07-12

- **docs** — Added dedicated command references for `upgrade`, experimental snapshot releases,
  and `self-update`, and linked them from the root and documentation indexes.
- **workflow** — Generated release workflows now gate, build, and publish configured packages
  independently. `check --package` and `publish --package` keep a package's matrix and publish job
  isolated, while the fallback publisher excludes packages owned by those local pipelines, so an
  unrelated release can neither trigger their builds nor be blocked by their skipped jobs.
- **docs** — Refactored root `README.md` into a longer landing page: centered title, highlighted
  core rule, quick start with install as step 1, role-based links into `docs/`, grouped
  command/adapter/capability tables with reference links, a collapsible doc index at the bottom,
  a broader tagline (single projects and monorepos, including polyglot setups), and removal of
  stale `--first-release` references.
- **docs** — Removed the status column from command and adapter tables in `README.md`.

## [0.17.0] - 2026-07-03

- **check** — Added `otf-release check`, the CI release gate. It prints `true` when any configured
  package has a real (non-`0.0.0`) version whose tag doesn't exist yet, else `false`, reusing the
  same version/tag logic `publish` ships with. The generated `check-release` job is now the one-line
  `should_release=$(otf-release check)`, replacing hand-rolled bash that read a single sentinel
  package: in a multi-package repo, a bump to any other package was skipped whenever the sentinel's
  tag already existed. Build-only packages are counted too, so a build-only-only release isn't
  missed. `init`/`upgrade` emit the delegated gate (with `fetch-depth: 0` so tags are present).

## [0.16.0] - 2026-07-02

- **internal** — Removed the crate-wide `#![allow(dead_code, unused_variables)]` from the core
  crate so drift warnings (and CI's `-D warnings`) are visible again; removed the one dead local it
  was masking.
- **internal** — Removed the same crate-wide allow from the adapters crate (scoping a test-only
  constructor to test builds), refreshed stale "npm is the only adapter" doc comments now that
  cargo and generic are real, and made `last_tag` prefer the stable tag over a same-core-version
  prerelease so the pick no longer depends on `git tag --list` order.
- **self-update** — Now compares versions semantically instead of by string equality, so a local
  dev build ahead of the latest release (e.g. `0.15.0` vs a `0.14.0` release) no longer "updates"
  and downgrades itself.
- **publish** — `cargo publish` now runs with `--allow-dirty`. `resolve_workspace_links` may edit
  `Cargo.toml` to inject concrete dependency versions right before publish; without this flag any
  such edit would dirty the tree and make cargo refuse to publish mid-run, after earlier crates in
  the graph had already shipped.
- **config** — Added a `default_branch` key to `release.toml` (defaults to `main`). `version` now
  starts a release from, and returns to, this branch, so repos on `master`, `trunk`, or a release
  train branch can use the tool.
- **version** — Iterating a prerelease now matches the channel on its exact first identifier
  instead of a prefix, so bumping channel `rc` against an existing `rc2.1` (or `beta` against
  `beta2`) correctly starts a fresh `rc.0` rather than treating `rc2` as the same channel.
- **version** — Cascade and lockstep-group bump merges are now prerelease-aware: a package reached
  by both a prerelease path (e.g. a peerDep mirroring a `PreMajor` beta) and a stable path no
  longer silently collapses to the stable bump — the prerelease intent wins, so a stable release
  can't ship with an internal range pointing at a `-beta` version. Two conflicting prerelease
  channels reaching one package are now a clear error instead of an order-dependent guess.

## [0.15.0] - 2026-07-02

- **workflow** — Bun-based npm publish jobs now still configure npm registry auth via
  `actions/setup-node`, so `otf-release publish` can run `npm publish` with `NPM_TOKEN`.

## [0.14.0] - 2026-07-02

- **upgrade** — Regenerated npm release workflows now use the repo's detected package manager
  instead of falling back to `npm ci`, fixing Bun/pnpm/Yarn repos without `package-lock.json`.
- **version** — Release review now groups selected packages, dependency-rule bumps, dependency
  range updates by package and dependency section, and the exact branch/commit created after
  confirmation.
- **version** — After creating and pushing the release branch, the command now prints a completion
  summary before PR and cleanup prompts so the next prompt has clear context.

## [0.13.0] - 2026-07-01

- **version** — Grouped bump prompts now print an explicit selected/skipped summary after each
  group, and changelog rewrite errors include the package name and changelog path.
- **version** — The grouped bump prompt now keeps an `Other release types` path so prerelease
  and graduate releases remain available after the changeset-style stable release selection.
- **version** — Auto-bumped packages with a missing changelog file or missing `[Unreleased]`
  section now receive the `_Dependency updates._` changelog stub instead of aborting during
  changelog rewrite; CLI errors also print their cause chain.

## [0.12.0] - 2026-07-01

- **version** — After pushing the release branch, the command now asks before switching back to
  `main`, pulling tags, and deleting the local release branch; declining still prints the manual
  post-release cleanup commands.
- **version** — The release review confirmation footer now shows explicit inline `Yes | No`
  choices instead of only key hints.
- **version** — Package bump selection now follows a changeset-style flow: choose all major
  packages, then minor, then patch, with a select-all option in each group.
- **npm** — Lockfile refresh now uses the repo's detected package manager instead of always
  running `npm install --package-lock-only`, fixing Bun/pnpm/Yarn workspaces that use
  `workspace:` ranges.

## [0.11.0] - 2026-07-01

- **version** — First releases no longer require a global `--first-release` override; publishable
  packages without prior tags are allowed when they have release notes, and `skip_publish` can
  exclude packages that should not be managed by the tool.

## [0.10.0] - 2026-07-01

### Fixed
- **release assets** — GitHub Release binaries are now named as public downloads with the binary
  name, OS, and architecture (for example `otf-release-linux-x86-64`) instead of leaking internal
  staging directories such as `darwin-arm64` or `win32-x64.exe`.
- **installer** — `install.sh` and `install.ps1` now request standardized public release asset
  names first, then fall back to legacy release asset names so existing published releases remain
  installable during the naming migration.
- **workflow** — Generated release workflows now use `install.sh` on Linux/macOS and `install.ps1`
  on Windows, so Windows runners no longer execute the Unix installer through Git Bash.

## [0.9.0] - 2026-07-01

### Fixed
- **installer** — `install.sh` and `install.ps1` now download deterministic release assets through
  GitHub's `/releases/latest/download/...` redirect instead of querying the unauthenticated
  GitHub API, avoiding CI failures from API rate limits.
- **init/config** — Tag-format prompts now present common formats as selectable options with
  custom input still available; `init` also suggests a format from existing repo tags and preserves
  the detected pattern as `legacy_tag_formats` when the user edits it to migrate schemes.
- **version** — Added `legacy_tag_formats` so repos can migrate tag schemes without rewriting old
  tags; preflight and generated changelog notes read both current and legacy formats while new
  release tags still use `tag_format`.

## [0.8.0] - 2026-06-30

### Fixed
- **workflow** — Generated matrix build jobs now omit the cross-toolchain install step when none
  of the selected targets need cross-compilation, avoiding a no-op step in native-only matrices.
- **version** — After pushing the release branch and opening or skipping PR creation, the command
  now prints next-step commands to return to `main` and delete the local release branch.
- **workflow** — Regenerated the repository release workflow and updated its matrix package
  config to the current `otf-release build` placeholders, so post-release pushes skip existing tags
  and real releases stage binaries correctly.
- **workflow** — Generated release workflows now use the npm package manifest path discovered
  during `init` to read versions directly, avoiding a large inline workspace-scanning script.
- **init** — Reworded the package build selection prompt around built artifacts so binary-backed
  packages are clearer without implying every package needs a generic build step.

## [0.7.0] - 2026-06-30

### Fixed
- **workflow** — Generated npm release workflows now detect Bun, pnpm, and Yarn lockfiles, use
  Node 24 for Node-based package managers, and use the matching setup/install command instead of
  always running `npm ci`.

## [0.6.0] - 2026-06-30

### Fixed
- **workflow** — An npm matrix package set to `mode = "build-only"` no longer publishes a
  binary-less package: `build-only` is meaningless for npm (its per-platform binaries ship inside
  the tarball, not as GitHub Release assets), so an npm + matrix package is now always routed
  through the publish job — which `needs` the build, merges the per-target artifacts into
  `.artifacts/<pkg>`, and runs `otf-release publish --artifacts-dir` — and gets no cosmetic
  GitHub Release.
- **workflow** — `check-release` now skips when the release tag already exists on the remote, so
  ordinary pushes to `main` (docs, chores) don't re-run the full cross-platform build.
- **workflow** — Removed the stray `# edit me: where the version lives` comment when the version
  read is a generated npm/cargo/generic-manifest command, and dropped a redundant
  `download-artifact` in the publish job when only matrix packages feed it.

### Changed
- **init** — Made the setup flow self-explanatory: a short intro, an inline hint under every prompt
  (what it means and its consequence), placeholders, and pre-filled defaults you can edit or accept
  with Enter. Also corrected the generic Rust/matrix command/artifacts defaults to use the
  `{triple}`/`{ext}`/`{bin}` placeholders (they still showed stale GitHub `${{ matrix.* }}` syntax).
- **init** — An npm package is no longer offered the `build-only` mode: its prebuilt binaries ship
  inside the npm tarball, so it is always `publish`. `build-only` (standalone binaries on a GitHub
  Release) is now only prompted for cargo/generic packages, and its label clarifies that.
- **init** — Default-selected build targets are now the five widely-supported platforms
  (`linux-x64/arm64`, `darwin-x64/arm64`, `win32-x64`); `win32-arm64` and 32-bit targets remain in
  the registry for explicit opt-in (they are rarely in a package's resolver set and need extra
  cross-setup).
- **version** — The final release review is now an interactive full-screen TUI (raw mode +
  scrollable, color-coded plan: green = publishing, yellow = cascade, dim = range-only/private)
  with `y`/`n` keys, replacing the static boxed text + line prompt.
- **ui** — Applied a consistent accent theme to every `inquire` prompt across `init`, `config`, and
  `version` (prompt markers, selected/highlighted options, checkboxes, help text).

### Fixed
- **installer** — `install.sh` derives the release tag and constructs the asset URL deterministically
  (robust to minified API JSON), so `self-update` no longer downloads the release API object and
  refuses to install. `install.ps1` uses a JSON parser and was unaffected.

## [0.5.0] - 2026-06-30

### Added
- **matrix/build commands** — Added `otf-release matrix` (emits the GitHub Actions build matrix
  from `release.toml`) and `otf-release build --package --target` (cross-compiles one target and
  stages its binary). The generated matrix workflow now drives both, so cross-compiled binary
  packages build and publish with no hand-edited YAML.
- **target registry** — `[[package.targets]]` now reconciles the Rust triple, the CI runner, and
  the Node `process.platform-process.arch` stage directory (`stage_as`), plus `ext`/`cross`. A
  hand-written file may list just `name`/`arch`; the built-in registry fills the rest. Added
  per-package `bin_name` and `compress` (brotli) fields.

### Changed
- **init** — The matrix workflow is regenerated as a dynamic `matrix-<pkg>` → `build-<pkg>` →
  `publish` DAG that calls `otf-release matrix`/`build`, removing the `# edit me` target list and
  the untemplated build command. Staged binaries land at `bin/<platform>-<arch>/<bin>[.br]`, the
  exact path an npm package's install-time resolver reads.
- **init** — Removed snapshot tag prompting and `snapshot.yml` generation from the setup flow;
  snapshot releases remain available through the dedicated `snapshot` command.
- **changelog config** — Added `changelog_scope` with strict root-level or per-package changelog
  modes, updated `init` to ask only where release notes are maintained, and made package-scope
  GitHub Release bodies combine notes from all configured package changelogs.

### Fixed
- **publish** — A `matrix` publish-mode package is now refused if its per-platform binaries were
  not staged under `--artifacts-dir`, replacing the removed `private:true` guard so a binary-less
  package can never reach the registry.
- **npm adapter** — A prerelease version publishes under its own dist-tag (`1.2.3-dev.<hash>` →
  `--tag dev`) instead of `latest`.
- **init** — Unified the npm auth secret to `NPM_TOKEN` across the release and snapshot workflows.
- **publish** — Made tag creation and GitHub Release creation idempotent so interrupted publish
  runs can be resumed without failing on already-created remote state.
- **cargo adapter** — Treated missing `cargo info` package results as unpublished and aligned the
  workspace MSRV to Rust 1.82.
- **generic adapter** — Tightened version-field matching so separators must directly follow the
  configured version key.
- **installers** — Prevented Unix and PowerShell install scripts from clobbering an already-running
  `otf-release` binary before the replacement download is ready.

## [0.4.0] - 2026-06-29

### Added
- **config/init** — Added `github_release_notes` to choose GitHub Release body content for
  build-only packages: GitHub-generated notes, the curated `CHANGELOG.md` release section, or a
  semantic-style commit list since the previous matching configured tag. The option is prompted
  during `init` and editable through `config`.

### Changed
- **config** — Normalized this repo's `release.toml` by writing default global settings
  explicitly and expanding build targets into standard TOML tables.

### Fixed
- **generic adapter** — Cleaned up Cargo manifest version-field matching to satisfy clippy without
  changing behavior.

## [0.3.0] - 2026-06-29

### Added
- **config** — Added global `tag_format` to `release.toml` (default `v{version}`) and exposed it
  in `init` and `config`, so preflight, publish, and generated GitHub Release jobs use the repo's
  configured tag convention instead of an implicit package-scoped format.

### Fixed
- **version** — Modified `git checkout -b` to `git checkout -B` so that release branch creation gracefully handles previously abandoned branches by resetting them instead of crashing.
- **version** — Removed the startup `gh` confirmation prompt and moved confirmation to a final
  review that shows the computed plan and changed-file stats before commit/push/PR.
- **init/npm** — npm workspace discovery now skips workspace manifests that are not release
  packages because they lack `name` or `version`, prints each skipped manifest with the reason,
  and still fails on malformed `package.json` files.
- **generic adapter** — `Cargo.toml` manifests with `version_field = "version"` now read and bump
  `[workspace.package].version` (or `[package].version`) instead of failing on root Cargo
  workspaces.

## [0.2.0] - 2026-06-28

### Added
- **version** — Added interactive pre-release channel selection (stable, alpha, beta, rc). Choosing a pre-release channel unlocks the new `prerelease` bump strategy for iterating tags, and automatically formats transitions from stable to pre-release (e.g., `1.0.0` to `1.1.0-beta.0`).
- **config** — Added global lifecycle hooks (`pre_version`, `post_version`, `pre_publish`, `post_publish`) to `release.toml`, allowing users to execute custom shell scripts across OS environments during critical release orchestration steps.
- **init** — Emits all known targets in the generated `.github/workflows/release.yml` matrix with unselected ones commented out, allowing users to easily toggle builds on and off.
- **core** — Added automated `install.sh` and `install.ps1` scripts for seamless downloads of GitHub Release assets.
- **docs** — Redesigned the `README.md` into a polished landing page with a commands table and a visual Mermaid workflow diagram.

### Changed
- **core** — Refactored CI target matrix configurations from Rust-specific strings to generic `Target` objects (`{ name, arch }`) making the schema fully language-agnostic.

## [0.1.0] - 2026-06-27

### Added
- **init** — The `generic` adapter wizard is now much smarter: it explicitly asks for the `mode` using a Select menu, prompts for the binary name for Rust projects, provides matrix-aware default commands (`rustup target add ...`), and automatically extracts versions from `.toml` files using `grep`.
- **init** — All `y/n` typing prompts have been replaced with arrow-key `Select` components for a smoother, typing-free UX.
- **upgrade** — A brand new top-level subcommand that updates configurations and regenerates `.github/workflows/release.yml` to match the latest CLI version, allowing you to easily adopt new CI pipeline features (like the new `check-release` job that guards expensive cross-compilation).

### Changed
- **project** — Renamed the workspace from `opentf-release` to `otf-release` across all `Cargo.toml` files, updated authors to "OTF Contributors", and updated the GitHub repository URL.

- **npm adapter** — workspace discovery, format-preserving `package.json` edits (version &
  dependency ranges), `workspace:` link resolution, lockfile refresh, and `is_published` /
  `publish` behind a testable command runner. Keeps the npm gotchas: `--access public`,
  `--no-workspaces`, idempotent `npm view`.
- **cargo adapter** — `Cargo.toml` discovery and format-preserving edits via `toml_edit`,
  `resolve_workspace_links` that injects concrete versions onto path deps for publish,
  `cargo update --workspace` lockfile refresh, and `cargo info` / `cargo publish -p` registry
  calls. Cargo has no peerDep concept, so internal dependents take a patch.
- **Lockstep workspace versioning (cargo)** — crates that inherit `version.workspace = true` are
  bumped by writing the shared `[workspace.package] version` in the root manifest (every
  inheriting crate moves together) and share a **single root `CHANGELOG.md`**. Crates with a
  concrete `[package] version` are still versioned independently.
- **cargo binary-release workflow** — a `build-only` cargo package makes `init` generate a workflow
  that cross-compiles a target matrix (each on a matching runner) and attaches the binaries to a
  **GitHub Release** `vX.Y.Z`, idempotently — **no crates.io**. This is how `otf-release` ships
  itself; `crates/core` and `crates/adapters` are marked `publish = false` so only the binary is
  released.
- **`release.toml` — the committed source of truth.** A new `config` module persists which
  ecosystems are enabled and the per-package build steps. Every command reads it; there is **no
  `--adapter` flag**. See [docs/configuration.md](docs/configuration.md).
- **Per-package `publish` vs `build-only` mode.** `publish` builds then pushes to the ecosystem's
  registry; `build-only` builds then attaches the artifacts to a **GitHub Release** (no registry
  push). A polyglot repo can mix modes and adapters freely.
- **`generic` adapter** — a bring-your-own-commands ecosystem for registries the tool doesn't
  natively support (e.g. Deno's JSR). The version is read/bumped from a manifest you name
  (`manifest` + `version_field`, the git-tag source); an optional `publish` command (e.g.
  `npx jsr publish`) makes it `publish` mode, otherwise it's build-only. The generated workflow
  injects no toolchain for generic build steps and marks registry toolchain/secrets `# edit me`.
- **Generic package auto-discovery** — instead of hand-typing a manifest path, `init` scans the
  repo for recognized manifests carrying a version and presents them in a multi-select to import,
  inferring each package's name + version (single project or monorepo). Generic is the *custom-way*
  path, so the scan spans **all** project types — `Cargo.toml`, `package.json`, `deno.json`/
  `jsr.json`, `pyproject.toml`, `composer.json`, `gleam.toml`, `mix.exs` — not just ecosystems
  without a native adapter (cargo-workspace-inherited versions, build output, and hidden dirs are
  skipped). You can still add packages by hand. See `crates/core/src/discover.rs`.
- **Single unified `publish` job** — the generated workflow now emits one `publish` job (running
  `otf-release publish` once across all enabled adapters) instead of per-registry jobs, setting up
  only the toolchains the active registries need.
- **Modern interactive prompts** — `init` and `version` now use arrow-key select, spacebar
  multi-select, and confirm prompts (via `inquire`) instead of typing numbers.
- **Changelog engine** — Keep a Changelog parser/rewriter: read `[Unreleased]`, move it under a
  dated `## [x.y.z] - YYYY-MM-DD` section, leave a fresh `[Unreleased]`, stub auto-bumped-only
  packages with `_Dependency updates._`.
- **Dependency graph** — topological sort (Kahn, cycle-reporting) and a transitive, max-merged
  bump cascade that mirrors peerDeps and terminates at private leaves.
- **Strict preflight gate** — derives state from the last `name@x.y.z` tag, counts commits since
  it scoped to the package directory, and aborts (all-or-nothing) when changed/selected/
  first-release packages have an empty `[Unreleased]`.
- **`version` command** — interactive local flow: discover → preflight → select + bump →
  cascade → summary → dry-run/confirm → branch guard (clean + on `main`) → apply (versions,
  ranges incl. private apps, changelogs, lockfile) → commit → push → open PR. Side effects are
  behind `Prompt` / `GitOps` / `Forge` traits.
- **`publish` command** — non-interactive CI flow: topological, idempotent (`is_published`
  skip), halt-on-failure with forward-resume; tags and optional GitHub Releases from the dated
  changelog section. Staged binaries attached only when `<artifacts-dir>/<pkg>/` exists.
  **Skips `build-only` packages** (they ship via the GitHub Release the workflow creates).
- **`init` command** — interactive setup (no flags): multi-select adapters (`npm`, `crates.io`),
  then per package its mode, build matrix, command, and artifacts. Persists `release.toml` and
  generates a single `.github/workflows/release.yml` from it — a `build-<pkg>` job per build step
  feeding an `npm-publish` / `cargo-publish` job (registry) and/or a `github-release` job
  (build-only). Both writes guarded by `--force`.
- **Docs** — `docs/` reference tree (architecture, commands, adapters, changelog format,
  preflight, CI workflow, roadmap) and a phased implementation plan.
- **CI** — `.github/workflows/ci.yml` running `cargo fmt --check`, `clippy -D warnings`, and the
  test suite.

### Notes

- Nothing has been released yet; the first tagged release will move these notes into a dated
  section. The tool ships **its own binary** via a GitHub Release (cross-OS artifacts), generated
  by `init --adapter cargo` and tagged on merge — **not** published to crates.io. See
  [docs/ci-workflow.md](docs/ci-workflow.md).
