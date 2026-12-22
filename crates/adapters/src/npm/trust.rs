//! Telling npm to trust a repository's release workflow, through `npm trust`.

use std::path::Path;

use anyhow::{bail, Context, Result};

use crate::command::CommandRunner;

/// The first npm whose `npm trust` can grant publishing.
const MIN_NPM: semver::Version = semver::Version::new(11, 15, 0);

/// Runs npm on the user's terminal, so it can open the browser and wait for 2FA. `true` on success.
pub type Interactive<'a> = &'a dyn Fn(&[&str]) -> Result<bool>;

/// What npm holds of a package: every published version, or `None` when it does not exist.
pub fn published_versions(runner: &dyn CommandRunner, name: &str) -> Result<Option<Vec<String>>> {
    let args = ["view", name, "versions", "--json"];
    let out = crate::command::run_probe(runner, "npm", &args, Path::new("."))?;
    if !out.success {
        if out.stderr.contains("E404") || out.stdout.contains("E404") {
            return Ok(None);
        }
        bail!("`npm view {name}` failed:\n{}", out.stderr);
    }
    // A package with one version prints a string, not a list of one.
    Ok(Some(match serde_json::from_str(&out.stdout)? {
        serde_json::Value::String(version) => vec![version],
        serde_json::Value::Array(list) => list
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }))
}

/// Fail early, and once, when this npm cannot do it at all.
pub fn check_npm(runner: &dyn CommandRunner) -> Result<()> {
    let out = runner.run("npm", &["--version"], Path::new("."))?;
    let version = semver::Version::parse(out.stdout.trim()).context("reading npm's version")?;
    if version < MIN_NPM {
        bail!("npm {version} is too old for `npm trust`; run `npm install -g npm@latest`");
    }
    Ok(())
}

/// Let `workflow` in `repo` publish `name`. `false` when npm already had it.
///
/// npm accepts several trusted publishers per package, so the list is read first; adding blindly
/// would pile up duplicates on every run.
pub fn ensure_trusted(
    runner: &dyn CommandRunner,
    interactive: Interactive,
    name: &str,
    repo: &str,
    workflow: &str,
) -> Result<bool> {
    let list = |json: bool| {
        let mut args = vec!["trust", "list", name];
        if json {
            args.push("--json");
        }
        args
    };
    let mut out = runner.run("npm", &list(true), Path::new("."))?;
    if !out.success && out.stderr.contains("EOTP") {
        // Reading the answer means capturing the output, which leaves npm no terminal to ask for
        // 2FA on. Ask once on the real one; the approval then covers the next five minutes.
        interactive(&list(false))?;
        out = runner.run("npm", &list(true), Path::new("."))?;
        if !out.success && out.stderr.contains("EOTP") {
            bail!(
                "npm asks for 2FA on every request; run this again and tick \"skip two-factor \
                 authentication for the next 5 minutes\" in the browser"
            );
        }
    }
    if !out.success {
        if out.stderr.contains("ENEEDAUTH") || out.stderr.contains("E401") {
            bail!("not logged in to npm; run `npm login` and try again");
        }
        bail!("`npm trust list {name}` failed:\n{}", out.stderr.trim());
    }
    // One JSON object per publisher, printed one after another.
    let trusted = serde_json::Deserializer::from_str(&out.stdout)
        .into_iter::<serde_json::Value>()
        .map_while(std::result::Result::ok)
        .any(|p| {
            p["repository"]
                .as_str()
                .is_some_and(|r| r.eq_ignore_ascii_case(repo))
                && p["file"] == workflow
                && p["permissions"]
                    .as_array()
                    .is_none_or(|all| all.iter().any(|one| one == "createPackage"))
        });
    if trusted {
        return Ok(false);
    }
    let added = interactive(&[
        "trust",
        "github",
        name,
        "--repo",
        repo,
        "--file",
        workflow,
        "--allow-publish",
        "--yes",
    ])?;
    if !added {
        bail!("`npm trust github {name}` failed; its message is above");
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::CommandOutput;
    use std::cell::RefCell;
    use std::sync::Mutex;

    /// Answers each captured command from a list.
    struct Npm(Mutex<Vec<(bool, &'static str, &'static str)>>);

    impl CommandRunner for Npm {
        fn run(&self, _: &str, _: &[&str], _: &Path) -> Result<CommandOutput> {
            let (success, stdout, stderr) = self.0.lock().unwrap().remove(0);
            Ok(CommandOutput {
                success,
                stdout: stdout.into(),
                stderr: stderr.into(),
            })
        }
    }

    fn npm(answers: &[(bool, &'static str, &'static str)]) -> Npm {
        Npm(Mutex::new(answers.to_vec()))
    }

    fn ensure(answers: &[(bool, &'static str, &'static str)]) -> (Result<bool>, Vec<String>) {
        let asked = RefCell::new(Vec::new());
        let interactive = |args: &[&str]| {
            asked.borrow_mut().push(args.join(" "));
            Ok(true)
        };
        let result = ensure_trusted(
            &npm(answers),
            &interactive,
            "@x/a",
            "Org/repo",
            "release.yml",
        );
        (result, asked.into_inner())
    }

    const ADD: &str = "trust github @x/a --repo Org/repo --file release.yml --allow-publish --yes";

    #[test]
    fn adds_a_publisher_only_when_this_workflow_is_not_trusted_yet() {
        let (added, asked) = ensure(&[(true, "", "")]);
        assert!(added.unwrap());
        assert_eq!(asked, [ADD]);

        // Another repo's publisher, and a stage-only one of ours, do not let us publish.
        let others = r#"
            { "type": "github", "file": "release.yml", "repository": "Org/old", "permissions": ["createPackage"] }
            { "type": "github", "file": "release.yml", "repository": "Org/repo", "permissions": ["createStagedPackage"] }"#;
        assert!(ensure(&[(true, others, "")]).0.unwrap());

        let ours = r#"
            { "type": "gitlab", "file": "x.yml", "project": "p" }
            { "type": "github", "file": "release.yml", "repository": "org/repo", "permissions": ["createPackage"] }"#;
        let (added, asked) = ensure(&[(true, ours, "")]);
        assert!(!added.unwrap());
        assert_eq!(asked, [""; 0]);
    }

    #[test]
    fn asks_for_2fa_once_on_the_terminal() {
        let otp = (false, "", "npm error code EOTP");
        let (added, asked) = ensure(&[otp, (true, "", "")]);
        assert!(added.unwrap());
        assert_eq!(asked, ["trust list @x/a", ADD]);

        let (added, _) = ensure(&[otp, otp]);
        assert!(added.unwrap_err().to_string().contains("5 minutes"));
        let (added, asked) = ensure(&[(false, "", "npm error code ENEEDAUTH")]);
        assert!(added.unwrap_err().to_string().contains("npm login"));
        assert_eq!(asked, [""; 0]);
    }

    #[test]
    fn reads_versions_and_npm_support() {
        let versions = |answer| published_versions(&npm(&[answer]), "a").unwrap();
        assert_eq!(versions((true, r#""1.0.0""#, "")).unwrap(), ["1.0.0"]);
        assert_eq!(
            versions((true, r#"["1.0.0","1.1.0"]"#, "")).unwrap().len(),
            2
        );
        assert_eq!(versions((false, "", "npm error code E404")), None);

        assert!(check_npm(&npm(&[(true, "11.15.0\n", "")])).is_ok());
        assert!(check_npm(&npm(&[(true, "11.6.2\n", "")])).is_err());
    }
}
