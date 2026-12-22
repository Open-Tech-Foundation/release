use anyhow::{Context, Result};
use otf_release_core::git::parse_semver;
use otf_release_core::ui;
use std::process::Command;

/// Whether the running build is already at or ahead of `latest`, so no update should run.
///
/// Compares the parsed `x.y.z` cores rather than exact strings: a local dev build at `0.15.0`
/// must not "update" (i.e. downgrade) to a `0.14.0` latest release. Falls back to string equality
/// only when either version can't be parsed.
fn is_up_to_date(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(current), Some(latest)) => latest <= current,
        _ => current == latest,
    }
}

const INSTALL_SH: &str =
    "https://raw.githubusercontent.com/Open-Tech-Foundation/release/main/install.sh";
const INSTALL_PS1: &str =
    "https://raw.githubusercontent.com/Open-Tech-Foundation/release/main/install.ps1";

/// Download, then run. `curl … | bash` exits with bash's status, and bash given nothing succeeds,
/// so a failed download was reported as a finished update.
fn sh_installer(url: &str) -> String {
    format!("script=$(curl -fsSL '{url}') && printf '%s\\n' \"$script\" | bash")
}

/// `Stop` turns a failed download into a failed command, before anything is evaluated.
fn powershell_installer(url: &str) -> String {
    format!("$ErrorActionPreference = 'Stop'; $script = irm '{url}'; iex $script")
}

pub fn run() -> Result<()> {
    let current_version = env!("CARGO_PKG_VERSION");

    ui::step("Checking for updates…");

    // Fetch latest release from GitHub
    let url = "https://api.github.com/repos/Open-Tech-Foundation/release/releases/latest";
    let resp = ureq::get(url)
        .set("User-Agent", "otf-release-updater")
        .call()
        .context("failed to query GitHub API for latest release")?;

    let json: serde_json::Value = resp.into_json()?;
    let latest_tag = json["tag_name"]
        .as_str()
        .context("missing tag_name in github response")?;
    let latest_version = latest_tag.trim_start_matches('v');

    if is_up_to_date(current_version, latest_version) {
        ui::ok(&format!(
            "You are already using the latest version (v{current_version})."
        ));
        return Ok(());
    }

    ui::step(&format!(
        "Updating release from v{current_version} to v{latest_version}…"
    ));

    let (shell, arg, cmd) = if cfg!(windows) {
        ("powershell", "-Command", powershell_installer(INSTALL_PS1))
    } else {
        ("sh", "-c", sh_installer(INSTALL_SH))
    };

    let status = Command::new(shell)
        .arg(arg)
        .arg(cmd)
        .status()
        .context("failed to execute installation script")?;

    if status.success() {
        ui::ok(&format!(
            "Updated release from v{current_version} to v{latest_version}."
        ));
    } else {
        anyhow::bail!("Installation script failed with status: {}", status);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_failed_download_or_installer_fails_the_update() {
        let tmp = tempfile::tempdir().unwrap();
        let run = |script: Option<&str>| {
            let path = tmp.path().join("install.sh");
            let _ = std::fs::remove_file(&path);
            if let Some(script) = script {
                std::fs::write(&path, script).unwrap();
            }
            Command::new("sh")
                .arg("-c")
                .arg(sh_installer(&format!("file://{}", path.display())))
                .output()
                .unwrap()
        };
        assert!(!run(None).status.success(), "the download failed");
        assert!(!run(Some("exit 3\n")).status.success());
        let ok = run(Some("x='a \\n b'\nprintf '%s' \"$x\"\n"));
        assert!(ok.status.success());
        assert_eq!(ok.stdout, b"a \\n b", "the script reaches bash unchanged");
    }

    #[test]
    fn up_to_date_only_when_current_is_at_or_ahead_of_latest() {
        // An older build should update.
        assert!(!is_up_to_date("0.14.0", "0.15.0"));
        // Same version: no update.
        assert!(is_up_to_date("0.14.0", "0.14.0"));
        // A dev build ahead of the latest release must NOT downgrade.
        assert!(is_up_to_date("0.15.0", "0.14.0"));
        // Numeric, not lexical, comparison.
        assert!(!is_up_to_date("0.9.0", "0.10.0"));
    }
}
