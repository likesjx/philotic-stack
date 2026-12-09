//! Write-free scanner audit: report what a full scan would change in a graph
//! database without writing to it, its sidecars, the source tree or Git
//! metadata. See `graph_intelligence::scanner::audit`.

use std::path::PathBuf;

use clap::Parser;
use graph_intelligence::scanner::audit::{
    audit_scan, check_output_path, write_new_report, AuditOptions,
};
use graph_intelligence::scanner::ScanConfig;

#[derive(Parser)]
#[command(name = "scan-audit")]
#[command(about = "Report what a graph scan would change, without writing to the graph")]
struct Args {
    /// Graph database to audit. Copied into a private snapshot; never opened
    /// in place and never written.
    #[arg(short, long)]
    db: PathBuf,

    /// Repository root the scan would read
    #[arg(short, long, default_value = ".")]
    root: PathBuf,

    /// Worktree label the scan would use (matches the server's default)
    #[arg(long, default_value = "develop")]
    worktree: String,

    /// Keep every entry in each list instead of the first 200
    #[arg(long)]
    all: bool,

    /// Include a 120-character preview of each stored value. By default
    /// values are reported as kind, length and hash only.
    #[arg(long)]
    show_values: bool,

    /// Write the JSON report to this new file instead of stdout. It must not
    /// exist yet and must be outside the scan root, the database's directory
    /// and every Git directory.
    #[arg(short, long)]
    out: Option<PathBuf>,
}

fn main() -> anyhow::Result<()> {
    // The scanner's own Git calls must not take optional locks or refresh
    // the index. Set before any other thread exists.
    std::env::set_var("GIT_OPTIONAL_LOCKS", "0");

    let args = Args::parse();
    let config = ScanConfig {
        rust_roots: vec!["crates".to_string(), "src".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: args.worktree,
    };
    let options = AuditOptions {
        max_items: if args.all { None } else { Some(200) },
        show_values: args.show_values,
    };
    if let Some(out) = &args.out {
        check_output_path(out, &args.db, &args.root)?;
    }
    let report = audit_scan(&args.db, &args.root, &config, &options)?;
    let json = serde_json::to_string_pretty(&report)?;
    match &args.out {
        Some(path) => write_new_report(path, &json)?,
        None => println!("{json}"),
    }
    let c = &report.counts;
    eprintln!(
        "[scan-audit] zero_write={} db_unchanged={} inputs_unchanged={} snapshot_attempts={} \
         changes={} (snippet {}) dropped={} removed={} (missing {}, unreadable {}, present {}, \
         outside root {}, not file-backed {}) older-source={} values_redacted={} scan_error={}",
        report.zero_write,
        report.db_unchanged,
        report.input_boundary.unchanged,
        report.snapshot.attempts,
        c.field_changes,
        c.snippet_field_changes,
        c.dropped_values,
        c.nodes_removed + c.edges_removed + c.snippets_removed,
        c.removed_source_missing,
        c.removed_source_unreadable,
        c.removed_source_present,
        c.removed_source_outside_root,
        c.removed_not_file_backed,
        c.older_source_overwrites,
        report.values_redacted,
        report.scan_error.is_some(),
    );
    if !report.zero_write {
        anyhow::bail!(
            "an input changed during the audit (see db_before, db_after and input_boundary); \
             the audit itself never opens an input for writing, so another process may be \
             writing to it"
        );
    }
    Ok(())
}
