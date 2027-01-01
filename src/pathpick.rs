//! `herdr-nvim pick-path`: collect path-like tokens from every pane in the
//! current tab and insert the fzf selection into the focused pane.
//!
//! Candidates are the filtered tokens exactly as displayed (including
//! `:line[:col]` suffixes); no filesystem or existence checks are performed.
//! The popup and its script contract are shared with `shell-popup`.

use crate::extract;
use crate::shell::{self, PopupOutcome};
use crate::sidebar::Host;
use anyhow::{Context as _, Result};
use std::collections::HashSet;
use std::path::PathBuf;

fn path_script() -> Result<PathBuf> {
    let path = crate::daemon::plugin_root()
        .context("cannot locate the plugin root for the path picker script")?
        .join("scripts/herdr-nvim-path-popup.sh");
    shell::ensure_executable(&path)?;
    Ok(path)
}

fn collect(texts: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for text in texts {
        for token in extract::extract_tokens(&text) {
            if seen.insert(token.clone()) {
                out.push(token);
            }
        }
    }
    out
}

fn join_selection(text: &str) -> String {
    text.lines()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Herdr action: pick path(s) from this tab's panes and insert them into the
/// focused pane.
pub fn pick_path() -> Result<i32> {
    let host = Host::new()?;
    let pane = host
        .ctx
        .pane_id
        .clone()
        .context("no focused pane for pick-path")?;
    let tab = host
        .ctx
        .tab_id
        .clone()
        .context("no tab context for pick-path")?;
    let panes = host.herdr.panes_in_tab(&tab)?;
    let texts = panes.iter().filter_map(|info| {
        host.herdr
            .pane_read(&info.pane_id, "visible", host.cfg.shell_capture_lines)
            .ok()
    });
    let candidates = collect(texts);
    if candidates.is_empty() {
        println!("no paths found in this tab");
        return Ok(0);
    }

    let input = candidates.join("\n");
    let script = path_script()?;
    let cwd = host.ctx.resolve_cwd(&host.herdr);
    match shell::run_popup(&host, &pane, &cwd, &input, &script)? {
        PopupOutcome::Text(text) => {
            let joined = join_selection(&text);
            if joined.is_empty() {
                println!("no paths selected");
                return Ok(0);
            }
            host.herdr.pane_send_input(&pane, Some(&joined), &[])?;
            println!("inserted path(s) into {pane}");
        }
        PopupOutcome::Empty => println!("no paths selected"),
        PopupOutcome::Cancelled => println!("pick-path cancelled"),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_dedupes_across_panes_in_order() {
        let out = collect(vec![
            "/tmp/a.rs\n/tmp/b.rs".to_string(),
            "/tmp/b.rs\n/tmp/c.rs".to_string(),
        ]);
        assert_eq!(out, vec!["/tmp/a.rs", "/tmp/b.rs", "/tmp/c.rs"]);
    }

    #[test]
    fn join_selection_spaces_multiple_paths() {
        assert_eq!(
            join_selection("/tmp/a.rs\n/tmp/b.rs\n"),
            "/tmp/a.rs /tmp/b.rs"
        );
        assert_eq!(join_selection("/tmp/a.rs"), "/tmp/a.rs");
    }
}
