//! `herdr-nvim shell-popup`: run a configurable script in a modal shell.
//!
//! The focused pane's recent visible text is written to a file and passed to
//! the script on stdin. The script's stdout is pasted back into that pane at
//! its cursor. The script decides what to do with the text (fzf, navi, a
//! custom picker, anything); this module only owns the popup and the handoff.

use crate::daemon;
use crate::sidebar::Host;
use crate::state::plugin_id;
use anyhow::{bail, Context as _, Result};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const RESULT_TIMEOUT: Duration = Duration::from_secs(300);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Runs in the popup's shell. The script sees the captured text on stdin and
/// writes the text to paste on stdout; its exit status is recorded separately
/// so a cancelled picker never pastes anything.
const SHELL_WRAPPER: &str = r#"trap 'printf "%s" "$?" > "$HERDR_NVIM_SHELL_STATUS"' EXIT; "$HERDR_NVIM_SHELL_SCRIPT" < "$HERDR_NVIM_SHELL_INPUT" > "$HERDR_NVIM_SHELL_RESULT" 2> "$HERDR_NVIM_SHELL_STDERR""#;

fn temp_dir() -> Result<PathBuf> {
    let base = crate::state::state_dir().join("shell-popup");
    fs::create_dir_all(&base)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = base.join(format!("{}-{nanos}", std::process::id()));
    fs::create_dir(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

pub(crate) fn ensure_executable(path: &Path) -> Result<()> {
    if !path.is_file() {
        bail!("script {} does not exist", path.display());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(path)?.permissions().mode() & 0o111 == 0 {
            bail!("script {} is not executable", path.display());
        }
    }
    Ok(())
}

fn resolve_script(host: &Host) -> Result<PathBuf> {
    let path = match &host.cfg.shell_script {
        Some(script) => PathBuf::from(script),
        None => daemon::plugin_root()
            .context("cannot locate the plugin root for the default shell script")?
            .join("scripts/herdr-nvim-shell-popup-default.sh"),
    };
    ensure_executable(&path)?;
    Ok(path)
}

#[cfg(target_os = "linux")]
fn shell_path_for_pid(pid: u32) -> Option<String> {
    fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
}

#[cfg(target_os = "macos")]
fn shell_path_for_pid(pid: u32) -> Option<String> {
    let output = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!path.is_empty()).then_some(path)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn shell_path_for_pid(_pid: u32) -> Option<String> {
    None
}

fn resolve_shell(host: &Host) -> Result<Vec<String>> {
    if !host.cfg.shell.is_empty() {
        return Ok(host.cfg.shell.clone());
    }
    if let Some(pane) = host.ctx.pane_id.as_deref() {
        if let Some(pid) = host.herdr.pane_shell_pid(pane)? {
            if let Some(path) = shell_path_for_pid(pid) {
                return Ok(vec![path]);
            }
        }
    }
    if let Some(shell) = env::var_os("SHELL").filter(|value| !value.is_empty()) {
        return Ok(vec![shell.to_string_lossy().into_owned()]);
    }
    Ok(vec!["zsh".to_string()])
}

fn wait_for_status(path: &Path) -> Result<i32> {
    let deadline = Instant::now() + RESULT_TIMEOUT;
    while Instant::now() < deadline {
        if let Ok(text) = fs::read_to_string(path) {
            if let Ok(status) = text.trim().parse::<i32>() {
                return Ok(status);
            }
        }
        sleep(POLL_INTERVAL);
    }
    bail!("timed out waiting for the shell popup script")
}

/// Metadata the script can use to decide what the captured text means.
fn pane_metadata(host: &Host, pane: &str, cwd: &str) -> Vec<(String, String)> {
    let title = host
        .herdr
        .pane_get(pane)
        .ok()
        .flatten()
        .and_then(|info| info.title)
        .unwrap_or_default();
    let agent = host
        .herdr
        .agents()
        .ok()
        .and_then(|agents| agents.into_iter().find(|agent| agent.pane_id == pane))
        .and_then(|agent| agent.agent.or(agent.display_agent))
        .unwrap_or_default();
    let process = host
        .herdr
        .pane_process_names(pane)
        .ok()
        .and_then(|names| names.into_iter().next())
        .unwrap_or_default();
    vec![
        ("HERDR_NVIM_PANE_ID".to_string(), pane.to_string()),
        ("HERDR_NVIM_PANE_CWD".to_string(), cwd.to_string()),
        ("HERDR_NVIM_PANE_TITLE".to_string(), title),
        ("HERDR_NVIM_PANE_AGENT".to_string(), agent),
        ("HERDR_NVIM_PANE_PROCESS".to_string(), process),
    ]
}

pub(crate) enum PopupOutcome {
    Cancelled,
    Empty,
    Text(String),
}

/// Run a script in the shared popup shell and return its stdout.
///
/// The script sees `input` on stdin and writes the text to paste on stdout.
/// Cancellation and empty output are normal picker outcomes.
pub(crate) fn run_popup(
    host: &Host,
    pane: &str,
    cwd: &Path,
    input: &str,
    script: &Path,
) -> Result<PopupOutcome> {
    run_popup_with_env(host, pane, cwd, input, script, &[])
}

/// `run_popup` with extra environment entries for the popup script.
pub(crate) fn run_popup_with_env(
    host: &Host,
    pane: &str,
    cwd: &Path,
    input: &str,
    script: &Path,
    extra_env: &[(String, String)],
) -> Result<PopupOutcome> {
    let shell = resolve_shell(host)?;
    let dir = temp_dir()?;
    let input_path = dir.join("input");
    let result_path = dir.join("result");
    let status_path = dir.join("status");
    let stderr_path = dir.join("stderr");
    fs::write(&input_path, input.as_bytes())?;

    let cwd = cwd.to_string_lossy().into_owned();
    let mut envs = vec![
        (
            "HERDR_NVIM_SHELL_SCRIPT".to_string(),
            script.to_string_lossy().into_owned(),
        ),
        (
            "HERDR_NVIM_SHELL_INPUT".to_string(),
            input_path.to_string_lossy().into_owned(),
        ),
        (
            "HERDR_NVIM_SHELL_RESULT".to_string(),
            result_path.to_string_lossy().into_owned(),
        ),
        (
            "HERDR_NVIM_SHELL_STATUS".to_string(),
            status_path.to_string_lossy().into_owned(),
        ),
        (
            "HERDR_NVIM_SHELL_STDERR".to_string(),
            stderr_path.to_string_lossy().into_owned(),
        ),
        (
            "HERDR_NVIM_SHELL_ARGV".to_string(),
            serde_json::to_string(&shell)?,
        ),
    ];
    envs.extend(extra_env.iter().cloned());
    envs.extend(pane_metadata(host, pane, &cwd));
    if let Err(err) =
        host.herdr
            .plugin_popup_open(&plugin_id(), "shell-popup", &envs, true, Some(&cwd))
    {
        let _ = fs::remove_dir_all(&dir);
        return Err(err).context("cannot open shell popup");
    }

    let status = wait_for_status(&status_path);
    let _ = host.herdr.popup_close();
    let status = match status {
        Ok(status) => status,
        Err(err) => {
            let _ = fs::remove_dir_all(&dir);
            return Err(err);
        }
    };

    let result = fs::read_to_string(&result_path).unwrap_or_default();
    let stderr = fs::read_to_string(&stderr_path).unwrap_or_default();
    let _ = fs::remove_dir_all(&dir);

    if status != 0 {
        let detail = stderr.lines().next().unwrap_or("").trim();
        // fzf exits 130 on Esc/Ctrl-C and 1 with no match; both are normal
        // picker cancellations, not failures worth a Herdr toast.
        if status == 130 || (status == 1 && detail.is_empty()) {
            return Ok(PopupOutcome::Cancelled);
        }
        if detail.is_empty() {
            bail!("shell popup script exited with status {status}");
        }
        bail!("shell popup script failed: {detail}");
    }

    let text = result.trim_end_matches(['\r', '\n']);
    if text.is_empty() {
        Ok(PopupOutcome::Empty)
    } else {
        Ok(PopupOutcome::Text(text.to_string()))
    }
}

/// Herdr action: run the configured script in a popup shell and paste its
/// stdout into the focused pane.
pub fn shell_popup() -> Result<i32> {
    let host = Host::new()?;
    let pane = host
        .ctx
        .pane_id
        .clone()
        .context("no focused pane for shell popup")?;
    let cwd = host.ctx.resolve_cwd(&host.herdr);
    let input = host
        .herdr
        .pane_read(&pane, "visible", host.cfg.shell_capture_lines)?;
    let script = resolve_script(&host)?;
    let discovery = crate::skills::discover(&cwd);
    let skill_env = [
        ("HERDR_NVIM_SKILLS".to_string(), discovery.list),
        ("HERDR_NVIM_SKILL_RECORDS".to_string(), discovery.records),
    ];

    match run_popup_with_env(&host, &pane, &cwd, &input, &script, &skill_env)? {
        PopupOutcome::Text(text) => {
            host.herdr.pane_send_input(&pane, Some(&text), &[])?;
            println!("inserted shell popup result into {pane}");
        }
        PopupOutcome::Empty => println!("shell popup returned no text"),
        PopupOutcome::Cancelled => println!("shell popup cancelled"),
    }
    Ok(0)
}

/// `[[panes]]` entrypoint: exec the configured shell with the wrapper that
/// runs the script. The popup closes when the shell exits.
pub fn shell_popup_pane() -> Result<i32> {
    let shell: Vec<String> =
        serde_json::from_str(&env::var("HERDR_NVIM_SHELL_ARGV").context("missing shell command")?)
            .context("invalid shell command")?;
    let (program, args) = shell.split_first().context("the shell command is empty")?;

    let mut command = Command::new(program);
    command.args(args).arg("-c").arg(SHELL_WRAPPER);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = command.exec();
        bail!("cannot exec {program}: {err}");
    }
    #[cfg(not(unix))]
    {
        bail!("shell popup requires a Unix shell");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_wrapper_quotes_the_script_contract() {
        assert!(SHELL_WRAPPER.contains("HERDR_NVIM_SHELL_INPUT"));
        assert!(SHELL_WRAPPER.contains("HERDR_NVIM_SHELL_RESULT"));
        assert!(SHELL_WRAPPER.contains("HERDR_NVIM_SHELL_STATUS"));
    }
}
