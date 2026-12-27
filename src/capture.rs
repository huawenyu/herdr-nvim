//! Capture a pane's recent output to a temporary Markdown file and open it
//! in the tab's Neovim sidebar. The file is never executed.

use crate::edit;
use crate::herdr::PaneScroll;
use crate::pick;
use crate::sidebar::Host;
use anyhow::{bail, Context, Result};
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Default, PartialEq, Eq)]
struct CaptureArgs {
    target: Option<String>,
    lines: Option<u32>,
    app_history: Option<bool>,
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
            "--app-history" => out.app_history = Some(true),
            "--no-app-history" => out.app_history = Some(false),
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

pub(crate) const CAPTURE_PREFIX: &str = "herdr-nvim-capture-";

/// True for the temp files `write_temp_markdown` creates. They are scratch
/// output, not a file-backed Neovim instance worth preserving.
pub(crate) fn is_capture_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let Some(stem) = name
        .strip_prefix(CAPTURE_PREFIX)
        .and_then(|n| n.strip_suffix(".md"))
    else {
        return false;
    };
    let mut parts = stem.split('-');
    let (Some(stamp), Some(pid), Some(attempt), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if ![stamp, pid, attempt]
        .iter()
        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    let tmp = std::env::temp_dir();
    path.parent() == Some(tmp.as_path())
        || std::fs::canonicalize(&tmp).ok().as_deref() == path.parent()
}

fn write_temp_markdown(content: &str) -> Result<PathBuf> {
    let dir = std::env::temp_dir();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock is before the Unix epoch")?
        .as_millis();
    let pid = std::process::id();

    for attempt in 0..1000u32 {
        let path = dir.join(format!("{CAPTURE_PREFIX}{stamp}-{pid}-{attempt}.md"));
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

/// Choose the read source and line budget. Without application-history
/// collection, stay inside Herdr's host scrollback so the agent TUI is not
/// driven to reveal older rows. Unknown scroll geometry falls back to the
/// visible viewport, which cannot trigger history collection.
fn read_plan(
    configured: u32,
    scroll: Option<PaneScroll>,
    allow_app_history: bool,
) -> (&'static str, u32) {
    if allow_app_history {
        ("recent_unwrapped", configured)
    } else if scroll.is_some() {
        (
            "recent_unwrapped",
            pick::effective_scan_lines(configured, scroll),
        )
    } else {
        ("visible", configured)
    }
}

/// Read `target` and write it to a temp Markdown file.
pub(crate) fn capture_to_temp(
    host: &Host,
    target: &str,
    lines: u32,
    allow_app_history: bool,
) -> Result<PathBuf> {
    let info = host
        .herdr
        .pane_get(target)?
        .with_context(|| format!("pane {target} no longer exists"))?;
    let (source, lines) = read_plan(lines, info.scroll, allow_app_history);
    let text = host
        .herdr
        .pane_read(target, source, lines)
        .with_context(|| format!("cannot read pane {target}"))?;
    if text.trim().is_empty() {
        bail!("pane {target} has no capturable text");
    }
    write_temp_markdown(&text)
}

/// Capture the coding agent's recent output for the sidebar fallback.
pub(crate) fn capture_agent_to_temp(host: &Host) -> Result<Option<PathBuf>> {
    let Some(target) = pick::target_for_capture(host)? else {
        return Ok(None);
    };
    capture_to_temp(
        host,
        &target,
        host.cfg.capture_lines,
        host.cfg.capture_app_history,
    )
    .map(Some)
}

/// Capture the focused pane's recent output for `prefix+e`. When the sidebar
/// itself is focused, capture the tab's agent instead so the sidebar does not
/// capture its own UI.
pub(crate) fn capture_focused_to_temp(host: &Host) -> Result<Option<PathBuf>> {
    let Some(target) = host.ctx.pane_id.as_deref().filter(|pane| !pane.is_empty()) else {
        return Ok(None);
    };
    if host.existing_sidebar()?.as_deref() == Some(target) {
        return capture_agent_to_temp(host);
    }
    capture_to_temp(
        host,
        target,
        host.cfg.capture_lines,
        host.cfg.capture_app_history,
    )
    .map(Some)
}

/// `herdr-nvim capture [--target <pane_id>] [--lines <N>] [--app-history|--no-app-history]`
pub fn capture(args: &[String]) -> Result<i32> {
    let opts = parse_args(args)?;
    let host = Host::new()?;
    let target = resolve_target(opts.target.as_deref(), host.ctx.pane_id.as_deref())?;
    let lines = opts.lines.unwrap_or(host.cfg.capture_lines);
    let allow_app_history = opts.app_history.unwrap_or(host.cfg.capture_app_history);
    let path = capture_to_temp(&host, &target, lines, allow_app_history)?;
    println!("{}", path.display());
    edit::edit_capture(&[path.to_string_lossy().into_owned()])?;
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
        assert_eq!(parsed.app_history, None);

        let args: Vec<String> = ["--target=w1:p3", "--lines=20"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let parsed = parse_args(&args).unwrap();
        assert_eq!(parsed.target.as_deref(), Some("w1:p3"));
        assert_eq!(parsed.lines, Some(20));
        assert_eq!(parsed.app_history, None);

        assert_eq!(
            parse_args(&["--app-history".into()]).unwrap().app_history,
            Some(true)
        );
        assert_eq!(
            parse_args(&["--no-app-history".into()])
                .unwrap()
                .app_history,
            Some(false)
        );
        assert!(parse_args(&["--lines".into(), "0".into()]).is_err());
        assert!(parse_args(&["--nope".into()]).is_err());
    }

    #[test]
    fn read_plan_avoids_app_history_by_default() {
        let scroll = PaneScroll {
            viewport_rows: 59,
            max_offset_from_bottom: 100,
        };
        assert_eq!(
            read_plan(1000, Some(scroll), false),
            ("recent_unwrapped", 159)
        );
        assert_eq!(
            read_plan(1000, Some(scroll), true),
            ("recent_unwrapped", 1000)
        );
        assert_eq!(read_plan(1000, None, false), ("visible", 1000));

        let no_scrollback = PaneScroll {
            viewport_rows: 0,
            max_offset_from_bottom: 0,
        };
        assert_eq!(
            read_plan(1000, Some(no_scrollback), false),
            ("recent_unwrapped", 1)
        );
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

    #[test]
    fn capture_files_are_recognised_as_scratch() {
        let dir = std::env::temp_dir();
        assert!(is_capture_file(&dir.join("herdr-nvim-capture-1-2-0.md")));
        assert!(is_capture_file(
            &dir.join("herdr-nvim-capture-1798336009873-2779660-12.md")
        ));
        assert!(!is_capture_file(&dir.join("herdr-nvim-capture-1-2.md")));
        assert!(!is_capture_file(&dir.join("herdr-nvim-capture-a-2-0.md")));
        assert!(!is_capture_file(
            &dir.join("herdr-nvim-capture-1-2-0.md.bak")
        ));
        assert!(!is_capture_file(&dir.join("notes.md")));
        assert!(!is_capture_file(
            &dir.join("elsewhere").join("herdr-nvim-capture-1-2-0.md")
        ));
        if let Ok(canonical) = std::fs::canonicalize(&dir) {
            assert!(is_capture_file(
                &canonical.join("herdr-nvim-capture-1-2-0.md")
            ));
        }

        let path = write_temp_markdown("x").unwrap();
        assert!(is_capture_file(&path));
        let _ = std::fs::remove_file(path);
    }
}
