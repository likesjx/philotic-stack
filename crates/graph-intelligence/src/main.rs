use clap::Parser;
use std::path::PathBuf;

use graph_intelligence::scanner::ScanConfig;
use graph_intelligence::server::{serve, ServerConfig};

#[derive(Parser)]
#[command(name = "graph-intelligence")]
#[command(about = "Graph intelligence server for the Philotic Stack")]
struct Args {
    /// Interface to bind (env: PHILOTIC_GRAPH_BIND). Non-loopback binds
    /// require --token/PHILOTIC_GRAPH_TOKEN or --insecure-bind.
    #[arg(long, env = "PHILOTIC_GRAPH_BIND", default_value = "127.0.0.1")]
    bind: String,

    /// HTTP/WebSocket server port
    #[arg(short, long, default_value = "8900")]
    port: u16,

    /// MCP server port
    #[arg(short, long, default_value = "8901")]
    mcp_port: u16,

    /// Path to SQLite database
    #[arg(short, long, default_value = "graph.db")]
    db: String,

    /// Path to repository root
    #[arg(short, long, default_value = ".")]
    worktree: PathBuf,

    /// Bearer token required on mutating REST calls and all MCP calls
    #[arg(long, env = "PHILOTIC_GRAPH_TOKEN")]
    token: Option<String>,

    /// Allow a non-loopback bind without an auth token (env: PHILOTIC_GRAPH_INSECURE)
    #[arg(long, env = "PHILOTIC_GRAPH_INSECURE")]
    insecure_bind: bool,

    /// Serve the existing database without the startup scan
    /// (env: PHILOTIC_GRAPH_SKIP_STARTUP_SCAN)
    /// Accepts 1/0, true/false, yes/no, on/off from the environment.
    #[arg(
        long,
        env = "PHILOTIC_GRAPH_SKIP_STARTUP_SCAN",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    skip_startup_scan: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    let config = ServerConfig {
        bind_addr: args.bind,
        http_port: args.port,
        mcp_port: args.mcp_port,
        db_path: args.db,
        scan_config: ScanConfig {
            rust_roots: vec!["crates".to_string(), "src".to_string()],
            doc_roots: vec!["docs".to_string()],
            git_repo: ".".to_string(),
            worktree: "develop".to_string(),
        },
        repo_root: args.worktree.to_string_lossy().to_string(),
        auth_token: args.token.filter(|t| !t.is_empty()),
        allow_insecure_bind: args.insecure_bind,
        skip_startup_scan: args.skip_startup_scan,
    };

    serve(config).await
}

#[cfg(test)]
mod tests {
    use super::Args;
    use clap::Parser;

    // One test owns PHILOTIC_GRAPH_SKIP_STARTUP_SCAN so parallel tests never race on it.
    #[test]
    fn skip_startup_scan_env_accepts_boolish_values() {
        const VAR: &str = "PHILOTIC_GRAPH_SKIP_STARTUP_SCAN";
        let cases = [
            ("1", true),
            ("true", true),
            ("yes", true),
            ("0", false),
            ("false", false),
            ("no", false),
        ];
        for (value, expected) in cases {
            std::env::set_var(VAR, value);
            let args = Args::try_parse_from(["graph-intelligence"])
                .unwrap_or_else(|e| panic!("{VAR}={value} rejected: {e}"));
            assert_eq!(args.skip_startup_scan, expected, "{VAR}={value}");
        }
        std::env::remove_var(VAR);
        let args = Args::try_parse_from(["graph-intelligence"]).unwrap();
        assert!(!args.skip_startup_scan);
        let args = Args::try_parse_from(["graph-intelligence", "--skip-startup-scan"]).unwrap();
        assert!(args.skip_startup_scan);
    }
}
