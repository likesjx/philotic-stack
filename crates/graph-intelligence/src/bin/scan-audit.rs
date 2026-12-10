//! Write-free scanner audit: report what a full scan would change in a graph
//! database without writing to it, its sidecars, the source tree or Git
//! metadata. See `graph_intelligence::scanner::audit`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use graph_intelligence::scanner::audit::{
    audit_scan, audit_scan_to_file, AuditFailure, AuditOptions,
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
    /// values are reported as kind, length and a salted hash only.
    #[arg(long)]
    show_values: bool,

    /// Show record ids, property names, paths, agent names and full error
    /// text. By default they are salted tokens, so the report can be shared.
    #[arg(long)]
    show_identifiers: bool,

    /// Write the JSON report to this new file instead of stdout. It must not
    /// exist yet and must be outside the scan root, the database's directory
    /// and every Git directory.
    #[arg(short, long)]
    out: Option<PathBuf>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            // Library failures are AuditFailures, whose text is already
            // redacted unless --show-identifiers was given. Nothing else
            // here carries input text.
            match err.downcast_ref::<AuditFailure>() {
                Some(failure) => eprintln!("[scan-audit] {failure}"),
                None => eprintln!("[scan-audit] could not print the report"),
            }
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> anyhow::Result<()> {
    let config = ScanConfig {
        rust_roots: vec!["crates".to_string(), "src".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: args.worktree,
    };
    let options = AuditOptions {
        max_items: if args.all { None } else { Some(200) },
        show_values: args.show_values,
        show_identifiers: args.show_identifiers,
    };
    // Every input check, the read-only Git settings and the final unchanged
    // check are enforced inside the library; a report only comes back when
    // nothing changed.
    let report = match &args.out {
        Some(out) => audit_scan_to_file(&args.db, &args.root, &config, &options, out)?,
        None => {
            let report = audit_scan(&args.db, &args.root, &config, &options)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            report
        }
    };
    let c = &report.counts;
    eprintln!(
        "[scan-audit] zero_write={} db_unchanged={} inputs_unchanged={} snapshot_attempts={} \
         changes={} (snippet {}) dropped={} removed={} (missing {}, unreadable {}, present {}, \
         outside root {}, not file-backed {}) older-source={} identifiers_redacted={} \
         values_redacted={} scan_error={} scanner_warnings_withheld={}",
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
        report.redaction.identifiers,
        report.redaction.values,
        report.scan_error.is_some(),
        report.scanner_warnings_withheld,
    );
    Ok(())
}
