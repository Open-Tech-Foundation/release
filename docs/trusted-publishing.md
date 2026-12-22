# Trusted publishing

**Publish to npm and crates.io without storing a token.** The release workflow proves its identity
to the registry, and gets access that lasts for that one publish.

npm plans to end direct publishing with tokens that bypass 2FA on **February 28, 2027**, so a repo
that publishes to npm with `NPM_TOKEN` should move before then.

## Set it up

```
release version          # as usual: bump, changelog, release PR
release trust            # before merging that PR
```

[`release trust`](./commands/trust.md) covers every package in the repo in one run. It sets
`publish.trusted = true`, regenerates the workflow with `id-token: write`, and registers the workflow
with npm and crates.io. Commit what it changed to the release PR, then merge.

You are asked for two things: npm's 2FA in the browser, once, and a crates.io token with the
`trusted-publishing` scope.

**Run it again** whenever packages are added, or when more of them are being released. It skips what is
already set up, and a package that is not set up still publishes with the secret.

### Why not all npm packages at once

npm deletes a new setup unless that package is published through it **within 2 days**. So
`release trust` sets up the npm packages whose version is waiting to be published, and lists the rest
for their next release. crates.io has no such limit, so every crate is set up right away.

If an npm setup did expire, remove it in the package's settings on npmjs.com (or with
`npm trust list` and `npm trust revoke`), then run `release trust` again.

### Requirements

- npm 11.15 or later on your machine, and `origin` on github.com.
- An npm package needs a `repository` in its `package.json` that names this GitHub repo. A trusted
  publish from a public repo is always signed with provenance, and npm rejects it when the two
  differ. `release doctor` reports packages without one.
- GitHub-hosted runners, for npm.
- `release` 0.47.0 or later in CI, for crates.io. An older pinned `otf_release_version` keeps using
  the secret.

## The token is the fallback

A package that does not exist on the registry yet cannot be set up, so **its first version needs a
token**. The workflow therefore still passes `NPM_TOKEN` and `CARGO_REGISTRY_TOKEN`, and they are used
only when the registry does not accept the workflow's identity. Once every package is set up you can
delete the secrets; an absent one is simply empty.

## See also

- [commands/trust.md](./commands/trust.md) — the command and its options.
- [configuration.md](./configuration.md) — `publish.trusted`, `secrets`, `provenance`.
- [npm](https://docs.npmjs.com/trusted-publishers) and
  [crates.io](https://crates.io/docs/trusted-publishing) documentation.
