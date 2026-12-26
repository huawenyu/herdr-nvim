//! Capture a pane's recent output to a temporary Markdown file and open it
//! in the tab's Neovim sidebar. The file is never executed.

use crate::edit;
use crate::pick;
use crate::sidebar::Host;
use anyhow::{bail, Context, Result};
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Default, PartialEq, Eq)]
struct CaptureArgs {
    target: Option<String>,
    lines: Option<u32>,
}

fn parse_lines(value: &str) -> Result<u32> {
    let lines: u32 = value
        .parse()
        .with_context(|| format!("--lines must be a positive integer, got `{value}`"))?;
    if lines == 0 {
        bail!("--lines must be greater than zero");
    }
    Ok(lines)
}

fn parse_args(args: &[String]) -> Result<CaptureArgs> {
    let mut out = CaptureArgs::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--target" => {
                out.target = Some(iter.next().cloned().context("--target needs a pane ID")?);
            }
            "--lines" => {
                let value = iter.next().context("--lines needs a value")?;
                out.lines = Some(parse_lines(value)?);
            }
            other if other.starts_with("--target=") => {
                out.target = Some(other["--target=".len()..].to_string());
            }
            other if other.starts_with("--lines=") => {
                out.lines = Some(parse_lines(&other["--lines=".len()..])?);
            }
            other => bail!("unknown capture option `{other}`"),
        }
    }
    Ok(out)
}

fn resolve_target(explicit: Option<&str>, context_pane: Option<&str>) -> Result<String> {
    explicit
        .filter(|pane| !pane.is_empty())
        .or(context_pane.filter(|pane| !pane.is_empty()))
        .map(str::to_string)
        .context("no target pane: pass --target or run from a Herdr pane")
}

fn write_temp_markdown(content: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock is before the Unix epoch")?
        .as_millis();
    let pid = std::process::id();

    for attempt in 0..1000u32 {
        let path = dir.join(format!("herdr-nvim-capture-{stamp}-{pid}-{attempt}.md"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(content.as_bytes())?;
                return Ok(path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(err).with_context(|| format!("cannot create {}", path.display()));
            }
        }
    }
    bail!("could not allocate a unique capture file")
}

/// Read `target` and write it to a temp Markdown file.
pub(crate) fn capture_to_temp(host: &Host, target: &str, lines: u32) -> Result<PathBuf> {
    let text = host
        .herdr
        .pane_read(target, "recent_unwrapped", lines)
        .with_context(|| format!("cannot read pane {target}"))?;
    if text.trim().is_empty() {
        bail!("pane {target} has no capturable text");
    }
    write_temp_markdown(&text)
}

/// Capture the coding agent's recent output for `prefix+e`.
pub(crate) fn capture_agent_to_temp(host: &Host) -> Result<Option<PathBuf>> {
    let Some(target) = pick::target_for_capture(host)? else {
        return Ok(None);
    };
    capture_to_temp(host, &target, host.cfg.capture_lines).map(Some)
}

/// `herdr-nvim capture [--target <pane_id>] [--lines <N>]`
pub fn capture(args: &[String]) -> Result<i32> {
    let opts = parse_args(args)?;
    let host = Host::new()?;
    let target = resolve_target(opts.target.as_deref(), host.ctx.pane_id.as_deref())?;
    let lines = opts.lines.unwrap_or(host.cfg.capture_lines);
    let path = capture_to_temp(&host, &target, lines)?;
    println!("{}", path.display());
    edit::edit(&[path.to_string_lossy().into_owned()])?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn capture_args_parse() {
        let args: Vec<String> = ["--target", "w1:p2", "--lines", "50"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let parsed = parse_args(&args).unwrap();
        assert_eq!(parsed.target.as_deref(), Some("w1:p2"));
        assert_eq!(parsed.lines, Some(50));

        let args: Vec<String> = ["--target=w1:p3", "--lines=20"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let parsed = parse_args(&args).unwrap();
        assert_eq!(parsed.target.as_deref(), Some("w1:p3"));
        assert_eq!(parsed.lines, Some(20));

        assert!(parse_args(&["--lines".into(), "0".into()]).is_err());
        assert!(parse_args(&["--nope".into()]).is_err());
    }

    #[test]
    fn target_prefers_explicit_then_context() {
        assert_eq!(
            resolve_target(Some("w1:p2"), Some("w1:p3")).unwrap(),
            "w1:p2"
        );
        assert_eq!(resolve_target(None, Some("w1:p3")).unwrap(), "w1:p3");
        assert!(resolve_target(None, None).is_err());
    }

    #[test]
    fn temp_markdown_is_private_unique_and_exact() {
        let first = write_temp_markdown("hello\nworld").unwrap();
        let second = write_temp_markdown("hello\nworld").unwrap();
        assert_ne!(first, second);
        assert_eq!(first.extension().and_then(|e| e.to_str()), Some("md"));
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "hello\nworld");
        let mode = std::fs::metadata(&first).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_file(first);
        let _ = std::fs::remove_file(second);
    }

    #[test]
    fn temp_path_is_under_the_system_temp_dir() {
        let path = write_temp_markdown("x").unwrap();
        assert!(path.starts_with(std::env::temp_dir()));
        let _ = std::fs::remove_file(path);
    }
}
