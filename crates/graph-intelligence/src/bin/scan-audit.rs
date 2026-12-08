//! Write-free scanner audit: report what a full scan would change in a graph
//! database without writing to it. See `graph_intelligence::scanner::audit`.

use std::path::PathBuf;

use clap::Parser;
use graph_intelligence::scanner::audit::{audit_scan, AuditOptions};
use graph_intelligence::scanner::ScanConfig;

#[derive(Parser)]
#[command(name = "scan-audit")]
#[command(about = "Report what a graph scan would change, without writing to the graph")]
struct Args {
    /// Graph database to audit. Opened read-only; never written.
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

    /// Write the JSON report here instead of stdout
    #[arg(short, long)]
    out: Option<PathBuf>,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let config = ScanConfig {
        rust_roots: vec!["crates".to_string(), "src".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: args.worktree,
    };
    let options = AuditOptions {
        max_items: if args.all { None } else { Some(200) },
    };
    if let Some(out) = &args.out {
        let same = |p: &std::path::Path| p.canonicalize().ok();
        if out.exists() && same(out) == same(&args.db) {
            anyhow::bail!("--out must not be the database being audited");
        }
    }
    let report = audit_scan(&args.db, &args.root, &config, &options)?;
    let json = serde_json::to_string_pretty(&report)?;
    match &args.out {
        Some(path) => std::fs::write(path, json)?,
        None => println!("{json}"),
    }
    let c = &report.counts;
    eprintln!(
        "[scan-audit] zero_write={} changes={} (snippet {}) dropped={} removed={} \
         (missing {}, unreadable {}, present {}, not file-backed {}) older-source={} scan_error={}",
        report.zero_write,
        c.field_changes,
        c.snippet_field_changes,
        c.dropped_values,
        c.nodes_removed + c.edges_removed + c.snippets_removed,
        c.removed_source_missing,
        c.removed_source_unreadable,
        c.removed_source_present,
        c.removed_not_file_backed,
        c.older_source_overwrites,
        report.scan_error.is_some(),
    );
    if !report.zero_write {
        anyhow::bail!("database fingerprint changed during the audit; see db_before and db_after");
    }
    Ok(())
}
