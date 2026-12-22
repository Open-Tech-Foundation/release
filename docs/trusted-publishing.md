# Trusted publishing

**Publish to npm and crates.io without storing a token.** The release workflow proves its identity
to the registry, and gets access that lasts for that one publish.

npm plans to end direct publishing with tokens that bypass 2FA on **February 28, 2027**, so a repo
that publishes to npm with `NPM_TOKEN` should move before then.

## Turn it on

1. In `release.toml`:

   ```toml
   [publish]
   trusted = true
   ```

   or `release config` → Registry secrets → Trusted publishing.
2. Run `release upgrade` and commit. The workflow now has `id-token: write`.
3. Tell each registry to trust the workflow, once per package (below).
4. Run `release doctor`.

You can do step 3 a package at a time: one that is not set up yet still publishes with the secret.

### npm

On npmjs.com, open the package's settings → Trusted Publisher → GitHub Actions, enter the repository
and `release.yml`, and allow **`npm publish`**. Or from a terminal, with a recent npm:

```
npm trust github <package> --repo <owner>/<repo> --file release.yml --allow-publish
```

- A new configuration expires unless something is published through it **within 2 days**, so do this
  just before a release.
- `package.json` needs a `repository` that names this GitHub repo. A trusted publish from a public
  repo is always signed with provenance, and npm rejects it when the two differ.
- GitHub-hosted runners only. The generated workflow uses Node 24, whose npm supports it.

### crates.io

On crates.io, open the crate's Settings → Trusted Publishing → Add, and enter the repository and
`release.yml`. `release` requests a separate 30-minute token for every publish attempt and revokes it
afterwards. This needs `release` 0.47.0 or later in CI; an older pinned `otf_release_version` keeps
using the secret.

## The token is the fallback

A package that does not exist on the registry yet cannot be set up, so **its first version needs a
token**. The workflow therefore still passes `NPM_TOKEN` and `CARGO_REGISTRY_TOKEN`, and they are used
only when the registry does not accept the workflow's identity. Once every package is set up you can
delete the secrets; an absent one is simply empty.

## See also

- [configuration.md](./configuration.md) — `publish.trusted`, `secrets`, `provenance`.
- [npm](https://docs.npmjs.com/trusted-publishers) and
  [crates.io](https://crates.io/docs/trusted-publishing) documentation.
