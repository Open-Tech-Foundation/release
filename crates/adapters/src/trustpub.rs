//! Tokenless ("trusted") publishing to crates.io.
//!
//! A GitHub Actions job with `id-token: write` can prove which repository and workflow it is.
//! crates.io exchanges that proof for a token that lasts 30 minutes and works only for the crates
//! whose settings trust that workflow. npm needs nothing like this here: its CLI does the same
//! exchange itself, and falls back to `NODE_AUTH_TOKEN` on its own.
//!
//! Protocol: <https://crates.io/docs/trusted-publishing>, as in `rust-lang/crates-io-auth-action`.

use std::path::Path;
use std::thread;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};

use crate::command::{CommandOutput, CommandRunner};

/// crates.io rejects requests with no user agent.
const USER_AGENT: &str = "otf-release (+https://github.com/Open-Tech-Foundation/release)";
const TIMEOUT: Duration = Duration::from_secs(30);
const ATTEMPTS: u32 = 3;
const TOKEN_ENV: &str = "CARGO_REGISTRY_TOKEN";

/// The job's OIDC identity, and where to trade it in.
#[derive(Clone)]
pub struct TrustedPublisher {
    request_url: String,
    request_token: String,
    registry: String,
    /// Whether `CARGO_REGISTRY_TOKEN` is set as well, to publish what the exchange does not cover.
    has_secret: bool,
    backoff: Duration,
}

impl TrustedPublisher {
    /// `None` outside a GitHub Actions job that was granted `id-token: write`.
    pub fn from_env() -> Option<Self> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        Some(Self {
            request_url: var("ACTIONS_ID_TOKEN_REQUEST_URL")?,
            request_token: var("ACTIONS_ID_TOKEN_REQUEST_TOKEN")?,
            registry: "https://crates.io".to_string(),
            has_secret: var(TOKEN_ENV).is_some(),
            backoff: Duration::from_secs(2),
        })
    }

    /// Exchange the job's identity for a temporary token. An identity token is accepted once, so
    /// every attempt asks for a new one.
    fn mint(&self) -> Result<TemporaryToken> {
        let mut delay = self.backoff;
        for _ in 1..ATTEMPTS {
            match self.try_mint() {
                Err(Failure::Transient(_)) => thread::sleep(delay),
                Err(Failure::Refused(err)) => return Err(err),
                Ok(token) => return Ok(token),
            }
            delay *= 2;
        }
        self.try_mint().map_err(Failure::into_error)
    }

    fn try_mint(&self) -> std::result::Result<TemporaryToken, Failure> {
        let agent = ureq::AgentBuilder::new().timeout(TIMEOUT).build();
        let identity = agent
            .get(&self.request_url)
            .query("audience", "crates.io")
            .set("Authorization", &format!("Bearer {}", self.request_token))
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| Failure::from_http("GitHub did not issue an identity token", e))?;
        let jwt = string_field(identity, "value")?;

        let url = format!("{}/api/v1/trusted_publishing/tokens", self.registry);
        let granted = agent
            .post(&url)
            .set("User-Agent", USER_AGENT)
            .send_json(serde_json::json!({ "jwt": jwt }))
            .map_err(|e| Failure::from_http("crates.io refused", e))?;
        Ok(TemporaryToken {
            token: string_field(granted, "token")?,
            url,
        })
    }
}

/// crates.io's own settings for a crate: which workflows may publish it.
pub struct CratesIo {
    registry: String,
}

impl Default for CratesIo {
    fn default() -> Self {
        Self {
            registry: "https://crates.io".to_string(),
        }
    }
}

impl CratesIo {
    fn call(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> std::result::Result<ureq::Response, Box<ureq::Error>> {
        let mut request = ureq::AgentBuilder::new()
            .timeout(TIMEOUT)
            .build()
            .request(method, &format!("{}/api/v1/{path}", self.registry))
            .set("User-Agent", USER_AGENT);
        if let Some(token) = token {
            request = request.set("Authorization", token);
        }
        match body {
            Some(body) => request.send_json(body),
            None => request.call(),
        }
        .map_err(Box::new)
    }

    pub fn exists(&self, name: &str) -> Result<bool> {
        match self.call("GET", &format!("crates/{name}"), None, None) {
            Ok(_) => Ok(true),
            Err(err) => match *err {
                ureq::Error::Status(404, _) => Ok(false),
                err => Err(Failure::from_http("crates.io", err).into_error()),
            },
        }
    }

    /// Let `workflow` in `repo` (`owner/name`) publish `name`. `false` when it already may.
    /// `token` needs the `trusted-publishing` scope; crates.io refuses older, unscoped ones.
    pub fn ensure_trusted(
        &self,
        token: &str,
        name: &str,
        repo: &str,
        workflow: &str,
    ) -> Result<bool> {
        const CONFIGS: &str = "trusted_publishing/github_configs";
        let failed = |err: Box<ureq::Error>| Failure::from_http("crates.io", *err).into_error();
        let (owner, repo) = repo
            .split_once('/')
            .context("repository is not owner/name")?;

        let query = format!("{CONFIGS}?crate={name}");
        let listed: serde_json::Value = self
            .call("GET", &query, Some(token), None)
            .map_err(failed)?
            .into_json()?;
        let is = |config: &serde_json::Value, key: &str, value: &str| {
            config[key]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(value))
        };
        // One tied to a GitHub environment does not match: the generated workflow names none.
        let trusted = listed["github_configs"].as_array().is_some_and(|all| {
            all.iter().any(|c| {
                is(c, "repository_owner", owner)
                    && is(c, "repository_name", repo)
                    && c["workflow_filename"] == workflow
                    && c["environment"].is_null()
            })
        });
        if trusted {
            return Ok(false);
        }
        let config = serde_json::json!({ "github_config": {
            "crate": name,
            "repository_owner": owner,
            "repository_name": repo,
            "workflow_filename": workflow,
            "environment": null,
        }});
        self.call("POST", CONFIGS, Some(token), Some(config))
            .map_err(failed)?;
        Ok(true)
    }
}

enum Failure {
    Transient(anyhow::Error),
    Refused(anyhow::Error),
}

impl Failure {
    fn into_error(self) -> anyhow::Error {
        match self {
            Self::Transient(err) | Self::Refused(err) => err,
        }
    }

    fn from_http(what: &str, err: ureq::Error) -> Self {
        match err {
            ureq::Error::Status(status, response) => {
                let body = response.into_string().unwrap_or_default();
                let err = anyhow!("{what}: {}", api_error(&body, status));
                if status >= 500 || status == 429 {
                    Self::Transient(err)
                } else {
                    Self::Refused(err)
                }
            }
            // Only the kind: the full error prints the request URL, which identifies the job.
            ureq::Error::Transport(t) => Self::Transient(anyhow!("{what}: {}", t.kind())),
        }
    }
}

/// crates.io explains a refusal as `{"errors":[{"detail":"…"}]}`.
fn api_error(body: &str, status: u16) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| Some(v["errors"][0]["detail"].as_str()?.to_string()))
        .unwrap_or_else(|| format!("HTTP {status}"))
}

fn string_field(response: ureq::Response, field: &str) -> std::result::Result<String, Failure> {
    let read = || -> Result<String> {
        let body: serde_json::Value = response.into_json().context("reading a token response")?;
        match body[field].as_str() {
            Some(value) if !value.is_empty() => Ok(value.to_string()),
            _ => bail!("a token response has no `{field}`"),
        }
    };
    read().map_err(Failure::Refused)
}

/// A minted token, revoked when dropped so it does not outlive the publish that needed it.
struct TemporaryToken {
    token: String,
    url: String,
}

impl Drop for TemporaryToken {
    fn drop(&mut self) {
        // Best effort: it expires by itself within 30 minutes.
        let _ = ureq::AgentBuilder::new()
            .timeout(TIMEOUT)
            .build()
            .delete(&self.url)
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("User-Agent", USER_AGENT)
            .call();
    }
}

/// Runs `cargo publish` with a temporary token, falling back to the `CARGO_REGISTRY_TOKEN` secret.
///
/// It is a runner, not a step before publishing, so each retry mints its own token: waiting out a
/// rate limit can take longer than a token lives.
pub struct TrustedRunner<'a> {
    pub inner: &'a dyn CommandRunner,
    pub publisher: &'a TrustedPublisher,
}

impl CommandRunner for TrustedRunner<'_> {
    fn run(&self, program: &str, args: &[&str], cwd: &Path) -> Result<CommandOutput> {
        let has_secret = self.publisher.has_secret;
        let reason = match self.publisher.mint() {
            Ok(temporary) => {
                let env = [(TOKEN_ENV, temporary.token.as_str())];
                let mut out = self.inner.run_with_env(program, args, cwd, &env)?;
                if out.success || !out.stderr.contains("403") {
                    return Ok(out);
                }
                // Refused before the upload was accepted: the crate is new, or does not trust this
                // workflow although another crate of the repo does.
                if !has_secret {
                    out.stderr.push_str(
                        "\nThe crate must exist on crates.io and trust this workflow (crate \
                         Settings → Trusted Publishing). A new crate's first version needs the \
                         CARGO_REGISTRY_TOKEN secret.",
                    );
                    return Ok(out);
                }
                "crates.io does not accept it for this crate".to_string()
            }
            Err(err) if !has_secret => {
                return Err(err.context(
                    "trusted publishing failed and there is no CARGO_REGISTRY_TOKEN secret to \
                     fall back to",
                ))
            }
            Err(err) => format!("{err:#}"),
        };
        eprintln!("Trusted publishing not used ({reason}); using CARGO_REGISTRY_TOKEN");
        self.inner.run(program, args, cwd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// GitHub's and crates.io's endpoints in one: answers in order, and logs each request as
    /// `METHOD path | authorization | body`.
    fn server(answers: Vec<(u16, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let request = line.rsplit_once(" HTTP").unwrap().0.to_string();
                let (mut auth, mut length) = (String::new(), 0);
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    let Some((name, value)) = header.trim().split_once(':') else {
                        break;
                    };
                    match name.to_ascii_lowercase().as_str() {
                        "authorization" => auth = value.trim().to_string(),
                        "content-length" => length = value.trim().parse().unwrap(),
                        _ => {}
                    }
                }
                let mut sent = vec![0; length];
                reader.read_exact(&mut sent).unwrap();
                let sent = String::from_utf8(sent).unwrap();
                seen.lock()
                    .unwrap()
                    .push(format!("{request} | {auth} | {sent}"));
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        (base, log)
    }

    fn publisher(base: &str, has_secret: bool) -> TrustedPublisher {
        TrustedPublisher {
            request_url: format!("{base}/id?v=1"),
            request_token: "job".into(),
            registry: base.to_string(),
            has_secret,
            backoff: Duration::ZERO,
        }
    }

    /// Records the token each command saw (`secret` for the job's own), refusing the temporary
    /// one when told to.
    struct Cargo {
        refuse_temporary: bool,
        tokens: Mutex<Vec<String>>,
    }

    impl CommandRunner for Cargo {
        fn run(&self, _: &str, _: &[&str], _: &Path) -> Result<CommandOutput> {
            self.run_with_env("", &[], Path::new("."), &[(TOKEN_ENV, "secret")])
        }
        fn run_with_env(
            &self,
            _: &str,
            _: &[&str],
            _: &Path,
            env: &[(&str, &str)],
        ) -> Result<CommandOutput> {
            assert_eq!(env[0].0, TOKEN_ENV);
            self.tokens.lock().unwrap().push(env[0].1.to_string());
            let success = env[0].1 == "secret" || !self.refuse_temporary;
            Ok(CommandOutput {
                success,
                stdout: String::new(),
                stderr: if success {
                    String::new()
                } else {
                    "error: the remote server responded with an error (status 403 Forbidden)".into()
                },
            })
        }
    }

    fn publish(
        answers: Vec<(u16, &'static str)>,
        has_secret: bool,
        refuse_temporary: bool,
    ) -> (Result<CommandOutput>, Vec<String>, Vec<String>) {
        let (base, log) = server(answers);
        let cargo = Cargo {
            refuse_temporary,
            tokens: Mutex::default(),
        };
        let out = TrustedRunner {
            inner: &cargo,
            publisher: &publisher(&base, has_secret),
        }
        .run("cargo", &["publish"], Path::new("."));
        let requests = log.lock().unwrap().clone();
        (out, cargo.tokens.into_inner().unwrap(), requests)
    }

    const ID: (u16, &str) = (200, r#"{"value":"jwt"}"#);
    const GRANT: (u16, &str) = (200, r#"{"token":"tmp"}"#);
    const REVOKED: (u16, &str) = (204, "");
    const NO_CONFIG: (u16, &str) = (
        400,
        r#"{"errors":[{"detail":"No Trusted Publishing config found"}]}"#,
    );

    #[test]
    fn publishes_with_a_temporary_token_and_revokes_it() {
        let (out, tokens, requests) = publish(vec![ID, GRANT, REVOKED], false, false);
        assert!(out.unwrap().success);
        assert_eq!(tokens, ["tmp"]);
        assert_eq!(
            requests,
            [
                "GET /id?v=1&audience=crates.io | Bearer job | ",
                r#"POST /api/v1/trusted_publishing/tokens |  | {"jwt":"jwt"}"#,
                "DELETE /api/v1/trusted_publishing/tokens | Bearer tmp | ",
            ]
        );
    }

    #[test]
    fn a_repo_no_crate_trusts_uses_the_secret_or_says_why_it_cannot() {
        let (out, tokens, _) = publish(vec![ID, NO_CONFIG], true, false);
        assert!(out.unwrap().success);
        assert_eq!(tokens, ["secret"]);

        let (out, tokens, _) = publish(vec![ID, NO_CONFIG], false, false);
        let err = format!("{:#}", out.unwrap_err());
        assert!(err.contains("No Trusted Publishing config found"), "{err}");
        assert!(tokens.is_empty());
    }

    /// A new crate, or one not set up yet, in a repo whose other crates are.
    #[test]
    fn a_crate_the_temporary_token_does_not_cover_uses_the_secret() {
        let (out, tokens, _) = publish(vec![ID, GRANT, REVOKED], true, true);
        assert!(out.unwrap().success);
        assert_eq!(tokens, ["tmp", "secret"]);

        let (out, tokens, _) = publish(vec![ID, GRANT, REVOKED], false, true);
        let out = out.unwrap();
        assert!(
            !out.success && out.stderr.contains("first version"),
            "{out:?}"
        );
        assert_eq!(tokens, ["tmp"]);
    }

    #[test]
    fn a_crate_is_set_up_once_and_only_for_this_workflow() {
        let ensure = |answers| {
            let (registry, log) = server(answers);
            let result =
                CratesIo { registry }.ensure_trusted("cio", "a", "Org/repo", "release.yml");
            let requests = log.lock().unwrap().clone();
            (result, requests)
        };
        const OTHERS: &str = r#"{"github_configs":[
            {"repository_owner":"Org","repository_name":"old","workflow_filename":"release.yml","environment":null},
            {"repository_owner":"Org","repository_name":"repo","workflow_filename":"release.yml","environment":"prod"}]}"#;
        const OURS: &str = r#"{"github_configs":[
            {"repository_owner":"org","repository_name":"repo","workflow_filename":"release.yml","environment":null}]}"#;

        let (added, requests) = ensure(vec![(200, OTHERS), (200, "{}")]);
        assert!(added.unwrap());
        assert_eq!(
            requests[0],
            "GET /api/v1/trusted_publishing/github_configs?crate=a | cio | "
        );
        let (head, body) = requests[1].rsplit_once(" | ").unwrap();
        assert_eq!(head, "POST /api/v1/trusted_publishing/github_configs | cio");
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            body["github_config"],
            serde_json::json!({ "crate": "a", "repository_owner": "Org", "repository_name": "repo",
                "workflow_filename": "release.yml", "environment": null })
        );

        let (added, requests) = ensure(vec![(200, OURS)]);
        assert!(!added.unwrap());
        assert_eq!(requests.len(), 1);

        let refused = r#"{"errors":[{"detail":"You are not an owner of this crate"}]}"#;
        let err = ensure(vec![(400, refused)]).0.unwrap_err().to_string();
        assert!(err.contains("not an owner"), "{err}");
    }

    #[test]
    fn a_registry_hiccup_is_retried_with_a_new_identity_token() {
        let (out, tokens, requests) =
            publish(vec![ID, (503, ""), ID, GRANT, REVOKED], false, false);
        assert!(out.unwrap().success);
        assert_eq!(tokens, ["tmp"]);
        assert_eq!(requests.iter().filter(|r| r.starts_with("GET")).count(), 2);
    }
}
