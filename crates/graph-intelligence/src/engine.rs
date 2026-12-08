use anyhow::{Context, Result};
use rusqlite::{params, Connection, Transaction};
use tracing::warn;

use crate::schema::*;
use chrono::{DateTime, Utc};

/// Ledger node kinds: graph-owned work state (who owns what, its status, the
/// decisions behind it). No scan deletes any node, of these kinds or any
/// other; a node whose source is gone is flagged `source_missing` instead.
pub const LEDGER_KINDS: &[NodeKind] = &[
    NodeKind::Proposal,
    NodeKind::Seam,
    NodeKind::Task,
    NodeKind::Decision,
    NodeKind::Session,
    NodeKind::Workstream,
    NodeKind::Agent,
];

/// Every node kind the doc scan writes. None of them is ever deleted by a
/// scan; see [`GraphEngine::mark_ledger_sources`].
pub const DOC_SCAN_KINDS_SQL: &str = "'proposal','seam','task','document','domain','skill','sver'";

/// `origin` property the doc scanner puts on the edges it derives from
/// frontmatter, so a rescan can tell them from edges agents wrote.
pub const SCAN_EDGE_ORIGIN: &str = "scan";

/// One stored embedding, snapshotted before a destructive rescan.
pub struct EmbeddingSnapshotRow {
    pub id: String,
    pub embedding: Vec<u8>,
    pub embedding_model: Option<String>,
    pub embedding_dims: Option<i64>,
    pub embedding_updated: Option<String>,
    pub embedding_hash: Option<String>,
}

pub struct GraphEngine {
    conn: Connection,
    /// What the current scan wrote, so the scan can flag what it no longer
    /// sees instead of deleting it. `None` outside a scan.
    scan: std::cell::RefCell<Option<ScanTracker>>,
}

/// Everything one scan wrote: nodes, scanner edges and the fields it left
/// alone because they were changed in the graph.
#[derive(Debug, Default)]
pub struct ScanTracker {
    pub nodes: std::collections::HashSet<String>,
    pub edges: std::collections::HashSet<(String, String, String)>,
    pub field_conflicts: Vec<String>,
}

/// Property on a scanned node holding a short hash of each value the scan
/// last wrote (`@name`, `@kind`, `@file_path`, `@worktree` for the columns),
/// so the next scan can tell a value the source still owns from one written
/// in the graph since.
pub const SCAN_BASELINE_KEY: &str = "scan_baseline";

fn value_hash(value: &serde_json::Value) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(value.to_string().as_bytes()))[..16].to_string()
}

fn is_missing_value(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => true,
        serde_json::Value::String(s) => s.trim().is_empty(),
        serde_json::Value::Array(items) => items.is_empty(),
        serde_json::Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// Turn free text into a literal FTS5 MATCH query (DEF-198).
///
/// `graph_search` documents `query` as plain search text, but FTS5's query
/// grammar treats `-` as its column-filter/NOT operator, `:` as a column
/// prefix, `*` as a prefix wildcard, and unbalanced `"` as a syntax error — so
/// a caller searching "model-oracle" got `no such column: oracle` instead of
/// results, and the same trap waits for any other punctuation-bearing term
/// (`check-engine`, `DEF-197`, `agent:jane`, ...). Every whitespace-separated
/// token becomes its own quoted phrase (embedded `"` doubled, FTS5's escape
/// for a literal quote), so punctuation inside a token is just text and
/// tokens combine with FTS5's default implicit AND — the same effective
/// semantics plain barewords had before, minus the parser trap. `None` for an
/// all-whitespace query; querying FTS5 with nothing meaningful to match is
/// the caller's job to skip, not this function's job to fake an answer for.
fn fts5_literal_query(text: &str) -> Option<String> {
    let mut tokens = text.split_whitespace().peekable();
    tokens.peek()?;
    Some(
        tokens
            .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

#[derive(Debug, Clone)]
pub struct ManageProposalRequest {
    pub proposal_id: String,
    pub agent: String,
    pub session: Option<String>,
    pub status: Option<String>,
    pub disposition: Option<String>,
    pub current_goal: Option<String>,
    pub observation: Option<String>,
    pub assumption: Option<String>,
    pub open_question: Option<String>,
    pub pending_writeback_item: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ManageProposalResult {
    pub proposal: Node,
    pub agent_node: Node,
    pub work_focus: Node,
    pub mutation: Mutation,
}

#[derive(Debug, Clone)]
pub struct MemoryTrueUpFindingRequest {
    pub finding_id: Option<String>,
    pub finding_type: String,
    pub scope: Option<String>,
    pub summary: String,
    pub muninn_ids: Vec<String>,
    pub graph_ids: Vec<String>,
    pub evidence_refs: Vec<String>,
    pub resolution: Option<String>,
    pub recommended_action: Option<String>,
    pub requires_operator: bool,
    pub agent: Option<String>,
    pub session: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct MemoryTrueUpFindingResult {
    pub finding: Node,
    pub mutation: Mutation,
}

impl GraphEngine {
    /// Open or create a SQLite database at the given path.
    /// Use ":memory:" for an in-memory database.
    pub fn open(path: &str) -> Result<Self> {
        let conn = Connection::open(path).context("Failed to open graph database")?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
        let engine = Self {
            conn,
            scan: std::cell::RefCell::new(None),
        };
        engine.init_schema()?;
        Ok(engine)
    }

    pub fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS nodes (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                properties TEXT NOT NULL DEFAULT '{}',
                file_path TEXT,
                worktree TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                embedding BLOB,              -- Serialized f32 array
                embedding_model TEXT,        -- Model name, e.g. nomic_embed
                embedding_dims INTEGER,      -- Dimensionality
                embedding_updated TEXT,    -- ISO timestamp
                embedding_hash TEXT          -- Hash of source text
            );

            CREATE TABLE IF NOT EXISTS edges (
                source_id TEXT NOT NULL,
                target_id TEXT NOT NULL,
                relation TEXT NOT NULL,
                properties TEXT NOT NULL DEFAULT '{}',
                worktree TEXT NOT NULL DEFAULT '',
                PRIMARY KEY (source_id, target_id, relation)
            );

            CREATE TABLE IF NOT EXISTS snippets (
                id TEXT PRIMARY KEY,
                node_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                signature TEXT NOT NULL,
                doc_comment TEXT,
                body TEXT,
                body_hash TEXT NOT NULL,
                file_path TEXT NOT NULL,
                line_start INTEGER NOT NULL,
                line_end INTEGER NOT NULL,
                language TEXT NOT NULL DEFAULT 'rust'
            );

            CREATE TABLE IF NOT EXISTS mutations (
                id TEXT PRIMARY KEY,
                timestamp TEXT NOT NULL,
                agent TEXT,
                session TEXT,
                action TEXT NOT NULL,
                target_node TEXT,
                from_value TEXT,
                to_value TEXT,
                reason TEXT,
                details TEXT NOT NULL DEFAULT '{}'
            );

            CREATE TABLE IF NOT EXISTS snapshots (
                id TEXT PRIMARY KEY,
                scan_time TEXT NOT NULL,
                commit_sha TEXT,
                worktree TEXT,
                metrics TEXT NOT NULL DEFAULT '{}'
            );

            CREATE INDEX IF NOT EXISTS idx_nodes_kind ON nodes(kind);
            CREATE INDEX IF NOT EXISTS idx_nodes_worktree ON nodes(worktree);
            CREATE INDEX IF NOT EXISTS idx_edges_source ON edges(source_id);
            CREATE INDEX IF NOT EXISTS idx_edges_target ON edges(target_id);
            CREATE INDEX IF NOT EXISTS idx_snippets_node ON snippets(node_id);
            CREATE INDEX IF NOT EXISTS idx_mutations_target ON mutations(target_node);

            CREATE VIRTUAL TABLE IF NOT EXISTS snippets_fts USING fts5(
                signature, doc_comment, body, content=snippets, content_rowid=rowid
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS nodes_fts USING fts5(
                name, content=nodes, content_rowid=rowid
            );
            ",
        )?;
        self.migrate_legacy_schema()?;
        Ok(())
    }

    fn migrate_legacy_schema(&self) -> Result<()> {
        self.ensure_column("nodes", "embedding", "BLOB")?;
        self.ensure_column("nodes", "embedding_model", "TEXT")?;
        self.ensure_column("nodes", "embedding_dims", "INTEGER")?;
        self.ensure_column("nodes", "embedding_updated", "TEXT")?;
        self.ensure_column("nodes", "embedding_hash", "TEXT")?;
        Ok(())
    }

    fn ensure_column(&self, table: &str, column: &str, decl: &str) -> Result<()> {
        let found: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
                params![table, column],
                |row| row.get(0),
            )
            .with_context(|| format!("Failed to inspect schema for table {table}"))?;
        if found == 0 {
            self.conn
                .execute(
                    &format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"),
                    [],
                )
                .with_context(|| format!("Failed to add column {column} to table {table}"))?;
        }
        Ok(())
    }

    // ── Node CRUD ──

    /// Keep `nodes_fts` (an external-content index, `content=nodes`) in sync
    /// with one row of `nodes` by its `id`.
    ///
    /// FTS5 does not implement the `ON CONFLICT ... DO ...` UPSERT syntax on a
    /// virtual table (`UPSERT not implemented for virtual table`); every write
    /// site here used to ask for it anyway and threw the error away with
    /// `.ok()` ("best-effort"), so the index was NEVER populated by any write
    /// path — `search_nodes` and `graph_search` silently returned nothing for
    /// every query, not only the hyphenated ones DEF-198 first reported.
    /// `INSERT OR IGNORE` is the supported conflict resolution for a virtual
    /// table and fixes that: a node is indexed the first time it is written.
    ///
    /// Known remaining gap (filed as DEF-199, deliberately NOT attempted
    /// here): a rowid already in the index is left as-is, so a renamed node's
    /// old text stays searchable (scans no longer delete `nodes` rows, so
    /// nothing prunes it). A delete-then-reinsert sync (SQLite's documented pattern for
    /// external-content fts5 tables) reproducibly raised "database disk image
    /// is malformed" against this crate's bundled SQLite even in the
    /// simplest single-row case — a deeper, separate problem than the one
    /// this slice set out to fix. Still best-effort: a search-index hiccup
    /// must never fail the graph write, but it now warns instead of vanishing.
    fn sync_node_fts(&self, node_id: &str) {
        let synced = self.conn.execute(
            "INSERT OR IGNORE INTO nodes_fts(rowid, name) SELECT rowid, name FROM nodes WHERE id = ?1",
            params![node_id],
        );
        if let Err(e) = synced {
            warn!(node_id, error = %e, "search index out of sync: nodes_fts resync failed");
        }
    }

    /// The `snippets_fts` counterpart of [`Self::sync_node_fts`]. Unlike the
    /// node path, no write site ever synced this index at all — `snippets`
    /// had a search table with nothing in it, so `search_snippets` always
    /// returned zero results. Same `INSERT OR IGNORE` treatment and the same
    /// DEF-199 staleness-on-update gap.
    fn sync_snippet_fts(&self, snippet_id: &str) {
        let synced = self.conn.execute(
            "INSERT OR IGNORE INTO snippets_fts(rowid, signature, doc_comment, body)
             SELECT rowid, signature, doc_comment, body FROM snippets WHERE id = ?1",
            params![snippet_id],
        );
        if let Err(e) = synced {
            warn!(snippet_id, error = %e, "search index out of sync: snippets_fts resync failed");
        }
    }

    pub fn upsert_node(&self, node: &Node) -> Result<()> {
        let embedding_blob = node
            .embedding
            .as_ref()
            .map(|v| crate::schema::serialize_embedding(v));
        self.conn.execute(
            "INSERT INTO nodes (id, kind, name, properties, file_path, worktree, created_at, updated_at,
                              embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO UPDATE SET
                kind=excluded.kind,
                name=excluded.name,
                properties=excluded.properties,
                file_path=excluded.file_path,
                worktree=excluded.worktree,
                updated_at=excluded.updated_at,
                embedding=COALESCE(excluded.embedding, nodes.embedding),
                embedding_model=COALESCE(excluded.embedding_model, nodes.embedding_model),
                embedding_dims=COALESCE(excluded.embedding_dims, nodes.embedding_dims),
                embedding_updated=COALESCE(excluded.embedding_updated, nodes.embedding_updated),
                embedding_hash=COALESCE(excluded.embedding_hash, nodes.embedding_hash)",
            params![
                node.id,
                node.kind.as_str(),
                node.name,
                node.properties.to_string(),
                node.file_path,
                node.worktree,
                node.created_at.to_rfc3339(),
                node.updated_at.to_rfc3339(),
                embedding_blob,
                node.embedding_model,
                node.embedding_dims,
                node.embedding_updated.map(|dt| dt.to_rfc3339()),
                node.embedding_hash,
            ],
        )?;
        self.sync_node_fts(&node.id);
        Ok(())
    }

    pub fn insert_node_if_absent(&self, node: &Node) -> Result<bool> {
        let embedding_blob = node
            .embedding
            .as_ref()
            .map(|v| crate::schema::serialize_embedding(v));
        let changed = self.conn.execute(
            "INSERT INTO nodes (id, kind, name, properties, file_path, worktree, created_at, updated_at,
                              embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO NOTHING",
            params![
                node.id,
                node.kind.as_str(),
                node.name,
                node.properties.to_string(),
                node.file_path,
                node.worktree,
                node.created_at.to_rfc3339(),
                node.updated_at.to_rfc3339(),
                embedding_blob,
                node.embedding_model,
                node.embedding_dims,
                node.embedding_updated.map(|dt| dt.to_rfc3339()),
                node.embedding_hash,
            ],
        )? > 0;
        if changed {
            self.sync_node_fts(&node.id);
        }
        Ok(changed)
    }

    pub fn compare_and_swap_node(
        &self,
        node: &Node,
        expected_updated_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<bool> {
        let embedding_blob = node
            .embedding
            .as_ref()
            .map(|v| crate::schema::serialize_embedding(v));
        let changed = self.conn.execute(
            "UPDATE nodes
             SET kind = ?2,
                 name = ?3,
                 properties = ?4,
                 file_path = ?5,
                 worktree = ?6,
                 updated_at = ?7,
                 embedding = COALESCE(?8, embedding),
                 embedding_model = COALESCE(?9, embedding_model),
                 embedding_dims = COALESCE(?10, embedding_dims),
                 embedding_updated = COALESCE(?11, embedding_updated),
                 embedding_hash = COALESCE(?12, embedding_hash)
             WHERE id = ?1 AND updated_at = ?13",
            params![
                node.id,
                node.kind.as_str(),
                node.name,
                node.properties.to_string(),
                node.file_path,
                node.worktree,
                node.updated_at.to_rfc3339(),
                embedding_blob,
                node.embedding_model,
                node.embedding_dims,
                node.embedding_updated.map(|dt| dt.to_rfc3339()),
                node.embedding_hash,
                expected_updated_at.to_rfc3339(),
            ],
        )? > 0;
        if changed {
            self.sync_node_fts(&node.id);
        }
        Ok(changed)
    }

    pub fn get_node(&self, id: &str) -> Result<Option<Node>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, name, properties, file_path, worktree, created_at, updated_at,
                    embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash
             FROM nodes WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![id], |row| Ok(row_to_node(row)))?;
        match rows.next() {
            Some(Ok(node)) => Ok(Some(node?)),
            Some(Err(e)) => Err(e.into()),
            None => Ok(None),
        }
    }

    pub fn query_nodes(&self, kind: Option<NodeKind>, worktree: Option<&str>) -> Result<Vec<Node>> {
        let (sql, params_vec) = match (kind, worktree) {
            (Some(k), Some(w)) => (
                "SELECT id, kind, name, properties, file_path, worktree, created_at, updated_at,
                        embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash
                 FROM nodes WHERE kind = ?1 AND worktree = ?2",
                vec![k.as_str().to_string(), w.to_string()],
            ),
            (Some(k), None) => (
                "SELECT id, kind, name, properties, file_path, worktree, created_at, updated_at,
                        embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash
                 FROM nodes WHERE kind = ?1",
                vec![k.as_str().to_string()],
            ),
            (None, Some(w)) => (
                "SELECT id, kind, name, properties, file_path, worktree, created_at, updated_at,
                        embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash
                 FROM nodes WHERE worktree = ?1",
                vec![w.to_string()],
            ),
            (None, None) => (
                "SELECT id, kind, name, properties, file_path, worktree, created_at, updated_at,
                        embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash
                 FROM nodes",
                vec![],
            ),
        };
        let mut stmt = self.conn.prepare(sql)?;
        let params_refs: Vec<&dyn rusqlite::types::ToSql> = params_vec
            .iter()
            .map(|s| s as &dyn rusqlite::types::ToSql)
            .collect();
        let rows = stmt.query_map(params_refs.as_slice(), |row| Ok(row_to_node(row)))?;
        let mut nodes = Vec::new();
        for row in rows {
            nodes.push(row??);
        }
        Ok(nodes)
    }

    pub fn delete_node(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM nodes WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ── Edge CRUD ──

    pub fn upsert_edge(&self, edge: &Edge) -> Result<()> {
        self.conn.execute(
            "INSERT INTO edges (source_id, target_id, relation, properties, worktree)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(source_id, target_id, relation) DO UPDATE SET
                properties=excluded.properties,
                worktree=excluded.worktree",
            params![
                edge.source_id,
                edge.target_id,
                edge.relation.as_str(),
                edge.properties.to_string(),
                edge.worktree,
            ],
        )?;
        Ok(())
    }

    /// Upsert an edge a scanner derived from source files.
    ///
    /// The edge is tagged `origin = "scan"`. If an edge with the same source,
    /// target and relation already exists without that tag, it was authored in
    /// the graph (or predates tagging) and is left exactly as it is: a scan
    /// never rewrites or claims an authored link. On a tagged edge the scanner
    /// replaces only the keys it wrote last time (listed in `scan_keys`), so
    /// keys added in the graph survive, and the `source_missing` flag clears.
    pub fn upsert_scan_edge(&self, edge: &Edge) -> Result<()> {
        let relation = edge.relation.as_str();
        if let Some(tracker) = self.scan.borrow_mut().as_mut() {
            tracker.edges.insert((
                edge.source_id.clone(),
                edge.target_id.clone(),
                relation.to_string(),
            ));
        }
        let scanned = match &edge.properties {
            serde_json::Value::Object(map) => map.clone(),
            _ => serde_json::Map::new(),
        };
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT properties FROM edges \
                 WHERE source_id = ?1 AND target_id = ?2 AND relation = ?3",
                params![edge.source_id, edge.target_id, relation],
                |row| row.get(0),
            )
            .ok();
        let mut props = match &existing {
            None => serde_json::Map::new(),
            Some(raw) => {
                let props: serde_json::Map<String, serde_json::Value> =
                    serde_json::from_str(raw).unwrap_or_default();
                if props.get("origin").and_then(|v| v.as_str()) != Some(SCAN_EDGE_ORIGIN) {
                    return Ok(());
                }
                props
            }
        };
        let old_keys: Vec<String> = props
            .get("scan_keys")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|k| k.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        for key in old_keys {
            props.remove(&key);
        }
        props.remove("source_missing");
        props.remove("source_missing_since");
        let mut keys: Vec<serde_json::Value> = Vec::new();
        for (key, value) in scanned {
            if matches!(key.as_str(), "origin" | "scan_keys") {
                continue;
            }
            keys.push(key.clone().into());
            props.insert(key, value);
        }
        props.insert("origin".into(), SCAN_EDGE_ORIGIN.into());
        props.insert("scan_keys".into(), keys.into());
        let props = serde_json::Value::Object(props).to_string();
        if existing.is_some() {
            self.conn.execute(
                "UPDATE edges SET properties = ?4, worktree = ?5 \
                 WHERE source_id = ?1 AND target_id = ?2 AND relation = ?3",
                params![
                    edge.source_id,
                    edge.target_id,
                    relation,
                    props,
                    edge.worktree
                ],
            )?;
        } else {
            self.conn.execute(
                "INSERT INTO edges (source_id, target_id, relation, properties, worktree) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    edge.source_id,
                    edge.target_id,
                    relation,
                    props,
                    edge.worktree
                ],
            )?;
        }
        Ok(())
    }

    /// Edges a scan will never clear because they lack the scan tag: links
    /// authored in the graph plus scanner edges written before tagging.
    pub fn count_untagged_edges(&self) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM edges WHERE json_extract(properties, '$.origin') IS NULL \
                 OR json_extract(properties, '$.origin') != '{SCAN_EDGE_ORIGIN}'"
            ),
            [],
            |row| row.get(0),
        )?;
        Ok(n as usize)
    }

    pub fn get_edges_from(&self, node_id: &str) -> Result<Vec<Edge>> {
        let mut stmt = self.conn.prepare(
            "SELECT source_id, target_id, relation, properties, worktree
             FROM edges WHERE source_id = ?1",
        )?;
        let rows = stmt.query_map(params![node_id], |row| Ok(row_to_edge(row)))?;
        let mut edges = Vec::new();
        for row in rows {
            edges.push(row??);
        }
        Ok(edges)
    }

    pub fn get_edges_to(&self, node_id: &str) -> Result<Vec<Edge>> {
        let mut stmt = self.conn.prepare(
            "SELECT source_id, target_id, relation, properties, worktree
             FROM edges WHERE target_id = ?1",
        )?;
        let rows = stmt.query_map(params![node_id], |row| Ok(row_to_edge(row)))?;
        let mut edges = Vec::new();
        for row in rows {
            edges.push(row??);
        }
        Ok(edges)
    }

    pub fn delete_edges_for_node(&self, node_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM edges WHERE source_id = ?1 OR target_id = ?1",
            params![node_id],
        )?;
        Ok(())
    }

    // ── Snippet CRUD ──

    pub fn upsert_snippet(&self, snippet: &Snippet) -> Result<()> {
        self.conn.execute(
            "INSERT INTO snippets (id, node_id, kind, signature, doc_comment, body, body_hash, file_path, line_start, line_end, language)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
                node_id=excluded.node_id,
                kind=excluded.kind,
                signature=excluded.signature,
                doc_comment=excluded.doc_comment,
                body=excluded.body,
                body_hash=excluded.body_hash,
                file_path=excluded.file_path,
                line_start=excluded.line_start,
                line_end=excluded.line_end,
                language=excluded.language",
            params![
                snippet.id,
                snippet.node_id,
                snippet.kind.as_str(),
                snippet.signature,
                snippet.doc_comment,
                snippet.body,
                snippet.body_hash,
                snippet.file_path,
                snippet.line_start,
                snippet.line_end,
                snippet.language,
            ],
        )?;
        self.sync_snippet_fts(&snippet.id);
        Ok(())
    }

    pub fn get_snippets_for_node(&self, node_id: &str) -> Result<Vec<Snippet>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, node_id, kind, signature, doc_comment, body, body_hash, file_path, line_start, line_end, language
             FROM snippets WHERE node_id = ?1",
        )?;
        let rows = stmt.query_map(params![node_id], |row| Ok(row_to_snippet(row)))?;
        let mut snippets = Vec::new();
        for row in rows {
            snippets.push(row??);
        }
        Ok(snippets)
    }

    pub fn search_snippets(&self, query: &str) -> Result<Vec<Snippet>> {
        let Some(fts_query) = fts5_literal_query(query) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT s.id, s.node_id, s.kind, s.signature, s.doc_comment, s.body, s.body_hash, s.file_path, s.line_start, s.line_end, s.language
             FROM snippets s
             JOIN snippets_fts fts ON s.rowid = fts.rowid
             WHERE snippets_fts MATCH ?1
             LIMIT 100",
        )?;
        let rows = stmt.query_map(params![fts_query], |row| Ok(row_to_snippet(row)))?;
        let mut snippets = Vec::new();
        for row in rows {
            snippets.push(row??);
        }
        Ok(snippets)
    }

    // ── Mutations ──

    pub fn record_mutation(&self, mutation: &Mutation) -> Result<()> {
        self.conn.execute(
            "INSERT INTO mutations (id, timestamp, agent, session, action, target_node, from_value, to_value, reason, details)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                mutation.id,
                mutation.timestamp.to_rfc3339(),
                mutation.agent,
                mutation.session,
                mutation.action,
                mutation.target_node,
                mutation.from_value,
                mutation.to_value,
                mutation.reason,
                mutation.details.to_string(),
            ],
        )?;
        Ok(())
    }

    pub fn get_mutations(&self, target_node: Option<&str>, limit: usize) -> Result<Vec<Mutation>> {
        let (sql, params_vec): (&str, Vec<String>) = match target_node {
            Some(t) => (
                "SELECT id, timestamp, agent, session, action, target_node, from_value, to_value, reason, details
                 FROM mutations WHERE target_node = ?1 ORDER BY timestamp DESC LIMIT ?2",
                vec![t.to_string(), limit.to_string()],
            ),
            None => (
                "SELECT id, timestamp, agent, session, action, target_node, from_value, to_value, reason, details
                 FROM mutations ORDER BY timestamp DESC LIMIT ?1",
                vec![limit.to_string()],
            ),
        };
        let mut stmt = self.conn.prepare(sql)?;
        let params_refs: Vec<&dyn rusqlite::types::ToSql> = params_vec
            .iter()
            .map(|s| s as &dyn rusqlite::types::ToSql)
            .collect();
        let rows = stmt.query_map(params_refs.as_slice(), |row| Ok(row_to_mutation(row)))?;
        let mut mutations = Vec::new();
        for row in rows {
            mutations.push(row??);
        }
        Ok(mutations)
    }

    pub fn record_memory_true_up_finding(
        &self,
        request: MemoryTrueUpFindingRequest,
    ) -> Result<MemoryTrueUpFindingResult> {
        let finding_id = request
            .finding_id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let node_id = if finding_id.starts_with("memory_true_up:") {
            finding_id
        } else {
            format!("memory_true_up:{finding_id}")
        };
        let now = chrono::Utc::now();
        let finding = Node {
            id: node_id.clone(),
            kind: NodeKind::Task,
            name: format!("Memory true-up: {}", request.finding_type),
            properties: serde_json::json!({
                "kind": "memory_true_up_finding",
                "finding_type": request.finding_type,
                "scope": request.scope,
                "summary": request.summary,
                "muninn_ids": request.muninn_ids,
                "graph_ids": request.graph_ids,
                "evidence_refs": request.evidence_refs,
                "resolution": request.resolution,
                "recommended_action": request.recommended_action,
                "requires_operator": request.requires_operator,
                "status": if request.requires_operator { "needs_operator" } else { "recorded" },
            }),
            file_path: None,
            worktree: String::new(),
            created_at: now,
            updated_at: now,
            embedding: None,
            embedding_model: None,
            embedding_dims: None,
            embedding_updated: None,
            embedding_hash: None,
        };
        self.upsert_node(&finding)?;

        for graph_id in finding
            .properties
            .get("graph_ids")
            .and_then(|value| value.as_array())
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str())
            .filter(|value| !value.trim().is_empty())
        {
            self.upsert_edge(&Edge {
                source_id: node_id.clone(),
                target_id: graph_id.to_string(),
                relation: EdgeRelation::References,
                properties: serde_json::json!({
                    "source": "memory_true_up",
                }),
                worktree: String::new(),
            })?;
        }

        let mutation = Mutation {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: now,
            agent: request.agent,
            session: request.session,
            action: "memory_true_up".to_string(),
            target_node: Some(node_id),
            from_value: None,
            to_value: Some(
                finding
                    .properties
                    .get("status")
                    .and_then(|value| value.as_str())
                    .unwrap_or("recorded")
                    .to_string(),
            ),
            reason: Some("Recorded memory/graph true-up finding".to_string()),
            details: finding.properties.clone(),
        };
        self.record_mutation(&mutation)?;

        Ok(MemoryTrueUpFindingResult { finding, mutation })
    }

    // ── Snapshots ──

    pub fn record_snapshot(&self, snapshot: &ScanSnapshot) -> Result<()> {
        self.conn.execute(
            "INSERT INTO snapshots (id, scan_time, commit_sha, worktree, metrics)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                snapshot.id,
                snapshot.scan_time.to_rfc3339(),
                snapshot.commit_sha,
                snapshot.worktree,
                snapshot.metrics.to_string(),
            ],
        )?;
        Ok(())
    }

    // ── Bulk operations ──

    /// Snapshot every stored embedding (id → columns) so a destructive rescan
    /// can restore them. Scans delete+reinsert nodes, and the upsert COALESCE
    /// only preserves embeddings when the old row still exists — without this,
    /// every scan silently wiped all semantic-search state (DEF-066).
    pub fn snapshot_embeddings(&self) -> Result<Vec<EmbeddingSnapshotRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash
             FROM nodes WHERE embedding IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(EmbeddingSnapshotRow {
                id: row.get(0)?,
                embedding: row.get(1)?,
                embedding_model: row.get(2)?,
                embedding_dims: row.get(3)?,
                embedding_updated: row.get(4)?,
                embedding_hash: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Restore snapshotted embeddings into nodes that survived the rescan and
    /// came back without one. Returns how many rows were restored.
    pub fn restore_embeddings(&self, snapshot: &[EmbeddingSnapshotRow]) -> Result<usize> {
        let mut restored = 0;
        for row in snapshot {
            restored += self.conn.execute(
                "UPDATE nodes SET embedding=?2, embedding_model=?3, embedding_dims=?4,
                        embedding_updated=?5, embedding_hash=?6
                 WHERE id=?1 AND embedding IS NULL",
                params![
                    row.id,
                    row.embedding,
                    row.embedding_model,
                    row.embedding_dims,
                    row.embedding_updated,
                    row.embedding_hash,
                ],
            )?;
        }
        Ok(restored)
    }

    /// Start recording what a scan writes. Returns false when a scan is
    /// already being recorded (a nested scanner), in which case the outer
    /// caller finishes it.
    pub fn begin_scan(&self) -> bool {
        let mut scan = self.scan.borrow_mut();
        if scan.is_some() {
            return false;
        }
        *scan = Some(ScanTracker::default());
        true
    }

    /// Stop recording and hand back what the scan wrote.
    pub fn end_scan(&self) -> ScanTracker {
        self.scan.borrow_mut().take().unwrap_or_default()
    }

    /// Ids of nodes written so far in the current scan.
    pub fn scan_seen_nodes(&self) -> std::collections::HashSet<String> {
        self.scan
            .borrow()
            .as_ref()
            .map(|t| t.nodes.clone())
            .unwrap_or_default()
    }

    /// Write a node a scanner derived from a source, without overwriting
    /// anything the source does not own.
    ///
    /// Each column (`name`, `kind`, `file_path`, `worktree`) and each scanned
    /// property is written only when the stored value is absent, already
    /// equal, or still the value the scan last wrote (tracked in
    /// [`SCAN_BASELINE_KEY`]). A value changed in the graph since is kept and
    /// returned as a conflict (`id.field`). Properties the scanner does not
    /// emit, `created_at` and embeddings are never touched, and an empty
    /// scanned value never blanks a stored one. Nothing is ever removed.
    pub fn upsert_scanned_node(&self, node: &Node) -> Result<Vec<String>> {
        let existing = self.get_node(&node.id)?;
        let mut props = existing
            .as_ref()
            .and_then(|n| n.properties.as_object().cloned())
            .unwrap_or_default();
        let mut baseline = props
            .get(SCAN_BASELINE_KEY)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let mut conflicts = Vec::new();

        let mut decide = |key: &str,
                          stored: Option<serde_json::Value>,
                          scanned: &serde_json::Value|
         -> Option<serde_json::Value> {
            let stored = stored.filter(|v| !v.is_null());
            if is_missing_value(scanned) {
                return stored.is_none().then(|| scanned.clone());
            }
            let new_hash = value_hash(scanned);
            let outcome = match &stored {
                None => Some(scanned.clone()),
                Some(current) if value_hash(current) == new_hash => None,
                Some(current)
                    if baseline.get(key).and_then(|h| h.as_str())
                        == Some(value_hash(current).as_str()) =>
                {
                    Some(scanned.clone())
                }
                Some(_) => {
                    conflicts.push(format!("{}.{}", node.id, key));
                    return None;
                }
            };
            baseline.insert(key.to_string(), new_hash.into());
            outcome
        };

        let stored_col = |f: fn(&Node) -> Option<serde_json::Value>| existing.as_ref().and_then(f);
        let name = match decide(
            "@name",
            stored_col(|n| Some(n.name.clone().into())),
            &node.name.clone().into(),
        ) {
            Some(_) => node.name.clone(),
            None => existing
                .as_ref()
                .map(|n| n.name.clone())
                .unwrap_or_else(|| node.name.clone()),
        };
        let kind = match decide(
            "@kind",
            stored_col(|n| Some(n.kind.as_str().into())),
            &node.kind.as_str().into(),
        ) {
            Some(_) => node.kind,
            None => existing.as_ref().map(|n| n.kind).unwrap_or(node.kind),
        };
        let scanned_path = node
            .file_path
            .clone()
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null);
        let file_path = match decide(
            "@file_path",
            stored_col(|n| n.file_path.clone().map(Into::into)),
            &scanned_path,
        ) {
            Some(_) => node.file_path.clone(),
            None => existing
                .as_ref()
                .and_then(|n| n.file_path.clone())
                .or_else(|| node.file_path.clone()),
        };
        let worktree = match decide(
            "@worktree",
            stored_col(|n| Some(n.worktree.clone().into())),
            &node.worktree.clone().into(),
        ) {
            Some(_) => node.worktree.clone(),
            None => existing
                .as_ref()
                .map(|n| n.worktree.clone())
                .unwrap_or_else(|| node.worktree.clone()),
        };
        let empty = serde_json::Map::new();
        let scanned = node.properties.as_object().unwrap_or(&empty);
        for (key, value) in scanned {
            if key == SCAN_BASELINE_KEY {
                continue;
            }
            if let Some(v) = decide(key, props.get(key).cloned(), value) {
                props.insert(key.clone(), v);
            }
        }
        // A key the scanner wrote before and no longer emits: drop it only if
        // it still holds exactly what the scan wrote; otherwise it now belongs
        // to the graph and stays.
        let dropped: Vec<String> = baseline
            .keys()
            .filter(|k| !k.starts_with('@') && !scanned.contains_key(*k))
            .cloned()
            .collect();
        for key in dropped {
            let owned = baseline
                .remove(&key)
                .and_then(|h| h.as_str().map(String::from));
            if props.get(&key).map(value_hash) == owned {
                props.remove(&key);
            }
        }
        props.insert(
            SCAN_BASELINE_KEY.into(),
            serde_json::Value::Object(baseline),
        );

        self.upsert_node(&Node {
            id: node.id.clone(),
            kind,
            name,
            properties: serde_json::Value::Object(props),
            file_path,
            worktree,
            created_at: existing
                .as_ref()
                .map(|n| n.created_at)
                .unwrap_or(node.created_at),
            embedding: node.embedding.clone(),
            embedding_model: node.embedding_model.clone(),
            embedding_dims: node.embedding_dims,
            embedding_updated: node.embedding_updated,
            embedding_hash: node.embedding_hash.clone(),
            updated_at: node.updated_at,
        })?;
        if let Some(tracker) = self.scan.borrow_mut().as_mut() {
            tracker.nodes.insert(node.id.clone());
            tracker.field_conflicts.extend(conflicts.iter().cloned());
        }
        Ok(conflicts)
    }

    /// Flag nodes matching `filter` (SQL over `nodes`, with `?1` bound to
    /// `param`) that the scan did not see: `source_missing = true` and
    /// `source_missing_since` (kept from the first time). Seen nodes lose the
    /// flag. Ids in `hold` are left exactly as they are. Only those two keys
    /// and `updated_at` are written; nothing is deleted.
    /// Returns (newly marked, cleared).
    pub fn mark_unseen_nodes(
        &self,
        filter: &str,
        param: &str,
        seen: &std::collections::HashSet<String>,
        hold: &std::collections::HashSet<String>,
        now: DateTime<Utc>,
    ) -> Result<(usize, usize)> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT id, properties FROM nodes WHERE {filter}"))?;
        let rows: Vec<(String, String)> = stmt
            .query_map(params![param], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        drop(stmt);

        let (mut marked, mut cleared) = (0, 0);
        for (id, raw) in rows {
            if hold.contains(&id) {
                continue;
            }
            let mut props: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(&raw).unwrap_or_default();
            let flagged = props
                .get("source_missing")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let changed = if seen.contains(&id) {
                let had = props.remove("source_missing").is_some();
                let had_since = props.remove("source_missing_since").is_some();
                if had || had_since {
                    cleared += 1;
                }
                had || had_since
            } else if !flagged {
                props.insert("source_missing".into(), serde_json::Value::Bool(true));
                props
                    .entry("source_missing_since")
                    .or_insert_with(|| serde_json::Value::String(now.to_rfc3339()));
                marked += 1;
                true
            } else {
                false
            };
            if changed {
                self.conn.execute(
                    "UPDATE nodes SET properties = ?2, updated_at = ?3 WHERE id = ?1",
                    params![
                        id,
                        serde_json::Value::Object(props).to_string(),
                        now.to_rfc3339()
                    ],
                )?;
                self.sync_node_fts(&id);
            }
        }
        Ok((marked, cleared))
    }

    /// After a doc scan: flag file-backed doc-scan nodes the scan did not see.
    /// See [`Self::mark_unseen_nodes`].
    pub fn mark_ledger_sources(
        &self,
        seen: &std::collections::HashSet<String>,
        hold: &std::collections::HashSet<String>,
        now: DateTime<Utc>,
    ) -> Result<(usize, usize)> {
        self.mark_unseen_nodes(
            &format!(
                "worktree = ?1 AND kind IN ({DOC_SCAN_KINDS_SQL}) \
                 AND file_path IS NOT NULL AND file_path != ''"
            ),
            "",
            seen,
            hold,
            now,
        )
    }

    /// Flag scanner edges (origin=scan) matching `filter` (SQL over `edges`,
    /// `?1` bound to `param`) that the scan did not write again:
    /// `source_missing = true` and `source_missing_since`. Nothing is deleted;
    /// an edge written again loses the flag in [`Self::upsert_scan_edge`].
    /// Returns how many were newly flagged.
    pub fn mark_unseen_scan_edges(
        &self,
        filter: &str,
        param: &str,
        seen: &std::collections::HashSet<(String, String, String)>,
        now: DateTime<Utc>,
    ) -> Result<usize> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT source_id, target_id, relation FROM edges \
             WHERE json_extract(properties, '$.origin') = '{SCAN_EDGE_ORIGIN}' \
             AND json_extract(properties, '$.source_missing') IS NULL AND ({filter})"
        ))?;
        let rows: Vec<(String, String, String)> = stmt
            .query_map(params![param], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect::<std::result::Result<_, _>>()?;
        drop(stmt);
        let mut marked = 0;
        for key in rows {
            if seen.contains(&key) {
                continue;
            }
            self.conn.execute(
                "UPDATE edges SET properties = json_set(properties, \
                 '$.source_missing', json('true'), '$.source_missing_since', ?4) \
                 WHERE source_id = ?1 AND target_id = ?2 AND relation = ?3",
                params![key.0, key.1, key.2, now.to_rfc3339()],
            )?;
            marked += 1;
        }
        Ok(marked)
    }

    /// Edges without the scan tag, for the report: links authored in the
    /// graph plus scanner edges written before tagging, which can't be told
    /// apart. Scans never change or remove them.
    pub fn list_untagged_edges(&self, limit: usize) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT source_id, relation, target_id FROM edges \
             WHERE json_extract(properties, '$.origin') IS NULL \
             OR json_extract(properties, '$.origin') != '{SCAN_EDGE_ORIGIN}' \
             ORDER BY source_id, relation, target_id LIMIT ?1"
        ))?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(format!(
                    "{} -{}-> {}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?
                ))
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    pub fn transaction<F, T>(&mut self, f: F) -> Result<T>
    where
        F: FnOnce(&Transaction) -> Result<T>,
    {
        let tx = self.conn.transaction()?;
        let result = f(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    /// Count nodes of a given kind.
    pub fn count_nodes(&self, kind: Option<NodeKind>) -> Result<usize> {
        let count: i64 = match kind {
            Some(k) => self.conn.query_row(
                "SELECT COUNT(*) FROM nodes WHERE kind = ?1",
                params![k.as_str()],
                |row| row.get(0),
            )?,
            None => self
                .conn
                .query_row("SELECT COUNT(*) FROM nodes", [], |row| row.get(0))?,
        };
        Ok(count as usize)
    }

    /// Count all edges.
    pub fn count_edges(&self) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM edges", [], |row| row.get(0))?;
        Ok(count as usize)
    }

    /// Full-text search over nodes by name.
    pub fn search_nodes(&self, query: &str) -> Result<Vec<Node>> {
        let Some(fts_query) = fts5_literal_query(query) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT n.id, n.kind, n.name, n.properties, n.file_path, n.worktree, n.created_at, n.updated_at,
                    n.embedding, n.embedding_model, n.embedding_dims, n.embedding_updated, n.embedding_hash
             FROM nodes n
             JOIN nodes_fts fts ON n.rowid = fts.rowid
             WHERE nodes_fts MATCH ?1
             LIMIT 100",
        )?;
        let rows = stmt.query_map(params![fts_query], |row| Ok(row_to_node(row)))?;
        let mut nodes = Vec::new();
        for row in rows {
            nodes.push(row??);
        }
        Ok(nodes)
    }

    /// Count all snippets.
    pub fn count_snippets(&self) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM snippets", [], |row| row.get(0))?;
        Ok(count as usize)
    }

    /// Find active sessions older than `max_age` and close them as timed-out.
    /// Returns the list of session IDs that were cleaned up.
    pub fn cleanup_stale_sessions(&self, max_age: chrono::Duration) -> Result<Vec<String>> {
        let cutoff = (chrono::Utc::now() - max_age).to_rfc3339();
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, name, properties, file_path, worktree, created_at, updated_at,
                    embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash
             FROM nodes
             WHERE kind = 'session'
               AND json_extract(properties, '$.status') = 'active'
               AND updated_at < ?1",
        )?;
        let rows = stmt.query_map(params![cutoff], |row| Ok(row_to_node(row)))?;
        let mut cleaned = Vec::new();
        let mut stale_sessions = Vec::new();
        for row in rows {
            stale_sessions.push(row??);
        }
        for mut session in stale_sessions {
            let mut props = session.properties.as_object().cloned().unwrap_or_default();
            props.insert("status".to_string(), serde_json::json!("timed_out"));
            props.insert(
                "end_time".to_string(),
                serde_json::json!(chrono::Utc::now().to_rfc3339()),
            );
            props.insert(
                "close_reason".to_string(),
                serde_json::json!("auto_cleanup: exceeded max session age"),
            );
            session.properties = serde_json::Value::Object(props);
            session.updated_at = chrono::Utc::now();
            self.upsert_node(&session)?;
            self.close_linked_workstreams(
                &session,
                "timed_out",
                Some("auto_cleanup: exceeded max session age"),
            )?;
            cleaned.push(session.id.clone());
        }
        Ok(cleaned)
    }

    /// Find workstreams associated with a session via explicit edges or seam fallback.
    pub fn linked_workstream_ids(&self, session: &Node) -> Result<Vec<String>> {
        let mut workstream_ids: Vec<String> = self
            .get_edges_from(&session.id)?
            .into_iter()
            .filter(|edge| edge.relation == EdgeRelation::WorkingOn)
            .map(|edge| edge.target_id)
            .collect();

        if workstream_ids.is_empty() {
            if let Some(seam_id) = session
                .properties
                .get("seam_id")
                .and_then(|value| value.as_str())
            {
                workstream_ids.push(format!("workstream:{}", seam_id.replace("seam:", "")));
            }
        }

        workstream_ids.sort();
        workstream_ids.dedup();
        Ok(workstream_ids)
    }

    /// Close linked workstreams when the owning session leaves the active state.
    pub fn close_linked_workstreams(
        &self,
        session: &Node,
        status: &str,
        summary: Option<&str>,
    ) -> Result<Vec<String>> {
        let now = chrono::Utc::now();
        let mut updated_ids = Vec::new();

        for workstream_id in self.linked_workstream_ids(session)? {
            let Some(mut workstream) = self.get_node(&workstream_id)? else {
                continue;
            };

            let mut props = workstream
                .properties
                .as_object()
                .cloned()
                .unwrap_or_default();
            props.insert("status".to_string(), serde_json::json!(status));
            props.insert("end_time".to_string(), serde_json::json!(now.to_rfc3339()));
            props.insert(
                "closed_by_session".to_string(),
                serde_json::json!(session.id.clone()),
            );
            if let Some(phase) = session
                .properties
                .get("phase")
                .and_then(|value| value.as_str())
            {
                props.insert("phase".to_string(), serde_json::json!(phase));
            }
            if let Some(summary) = summary.filter(|value| !value.is_empty()) {
                props.insert("summary".to_string(), serde_json::json!(summary));
            }

            workstream.properties = serde_json::Value::Object(props);
            workstream.updated_at = now;
            self.upsert_node(&workstream)?;
            updated_ids.push(workstream_id);
        }

        Ok(updated_ids)
    }

    /// Reconcile active workstreams that no longer have an active backing session.
    pub fn cleanup_orphaned_workstreams(&self) -> Result<Vec<String>> {
        let active_session_seam_ids: std::collections::HashSet<String> = self
            .query_nodes(Some(NodeKind::Session), None)?
            .into_iter()
            .filter(|session| {
                session
                    .properties
                    .get("status")
                    .and_then(|value| value.as_str())
                    == Some("active")
            })
            .filter_map(|session| {
                session
                    .properties
                    .get("seam_id")
                    .and_then(|value| value.as_str())
                    .map(|value| value.to_string())
            })
            .collect();

        let now = chrono::Utc::now();
        let mut cleaned = Vec::new();
        for mut workstream in self.query_nodes(Some(NodeKind::Workstream), None)? {
            let status = workstream
                .properties
                .get("status")
                .and_then(|value| value.as_str())
                .unwrap_or("unknown");
            let seam_id = workstream
                .properties
                .get("seam_id")
                .and_then(|value| value.as_str())
                .unwrap_or("");

            if status != "active" || active_session_seam_ids.contains(seam_id) {
                continue;
            }

            let mut props = workstream
                .properties
                .as_object()
                .cloned()
                .unwrap_or_default();
            props.insert("status".to_string(), serde_json::json!("orphaned"));
            props.insert("end_time".to_string(), serde_json::json!(now.to_rfc3339()));
            props.insert(
                "close_reason".to_string(),
                serde_json::json!("auto_cleanup: no active session"),
            );

            workstream.properties = serde_json::Value::Object(props);
            workstream.updated_at = now;
            self.upsert_node(&workstream)?;
            cleaned.push(workstream.id);
        }

        Ok(cleaned)
    }

    /// Query all nodes of a given kind with a specific property value.
    pub fn query_nodes_by_property(
        &self,
        kind: NodeKind,
        property_key: &str,
        property_value: &str,
    ) -> Result<Vec<Node>> {
        let json_path = format!("$.{}", property_key);
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, name, properties, file_path, worktree, created_at, updated_at,
                    embedding, embedding_model, embedding_dims, embedding_updated, embedding_hash
             FROM nodes
             WHERE kind = ?1
               AND json_extract(properties, ?2) = ?3",
        )?;
        let rows = stmt.query_map(params![kind.as_str(), json_path, property_value], |row| {
            Ok(row_to_node(row))
        })?;
        let mut nodes = Vec::new();
        for row in rows {
            nodes.push(row??);
        }
        Ok(nodes)
    }

    /// Update shared proposal state and the agent's graph-visible focus on that proposal.
    pub fn manage_proposal(&self, req: ManageProposalRequest) -> Result<ManageProposalResult> {
        let now = chrono::Utc::now();
        let mut proposal = self
            .resolve_proposal_node(&req.proposal_id)?
            .with_context(|| format!("Proposal not found: {}", req.proposal_id))?;
        let previous_status = proposal
            .properties
            .get("status")
            .and_then(|value| value.as_str())
            .map(str::to_string);
        let previous_disposition = proposal
            .properties
            .get("disposition")
            .and_then(|value| value.as_str())
            .map(str::to_string);

        let mut proposal_props = proposal.properties.as_object().cloned().unwrap_or_default();
        if let Some(status) = req.status.as_deref().filter(|value| !value.is_empty()) {
            proposal_props.insert("status".to_string(), serde_json::json!(status));
        }
        if let Some(disposition) = req.disposition.as_deref().filter(|value| !value.is_empty()) {
            proposal_props.insert("disposition".to_string(), serde_json::json!(disposition));
        }
        proposal_props.insert(
            "last_graph_managed_at".to_string(),
            serde_json::json!(now.to_rfc3339()),
        );
        proposal_props.insert(
            "last_graph_managed_by".to_string(),
            serde_json::json!(req.agent.clone()),
        );
        if let Some(session) = req.session.as_deref().filter(|value| !value.is_empty()) {
            proposal_props.insert(
                "last_graph_managed_session".to_string(),
                serde_json::json!(session),
            );
        }
        proposal.properties = serde_json::Value::Object(proposal_props);
        proposal.updated_at = now;
        self.upsert_node(&proposal)?;

        let agent_id = format!("agent:{}", graph_id_slug(&req.agent));
        let agent_node = Node {
            id: agent_id.clone(),
            kind: NodeKind::Agent,
            name: req.agent.clone(),
            properties: serde_json::json!({
                "agent": req.agent,
                "last_active_at": now.to_rfc3339(),
            }),
            file_path: None,
            worktree: String::new(),
            created_at: now,
            updated_at: now,
            embedding: None,
            embedding_model: None,
            embedding_dims: None,
            embedding_updated: None,
            embedding_hash: None,
        };
        self.upsert_node(&agent_node)?;

        let focus_id = format!(
            "agent_work_focus:{}:{}",
            graph_id_slug(&req.agent),
            proposal.id
        );
        let mut focus = self.get_node(&focus_id)?.unwrap_or_else(|| Node {
            id: focus_id.clone(),
            kind: NodeKind::AgentWorkFocus,
            name: format!("{} focus on {}", req.agent, proposal.name),
            properties: serde_json::json!({
                "agent": req.agent,
                "proposal_id": proposal.id,
                "status": "active",
                "observations": [],
                "active_assumptions": [],
                "open_questions": [],
                "pending_writeback_items": [],
                "created_at": now.to_rfc3339(),
            }),
            file_path: None,
            worktree: String::new(),
            created_at: now,
            updated_at: now,
            embedding: None,
            embedding_model: None,
            embedding_dims: None,
            embedding_updated: None,
            embedding_hash: None,
        });

        let mut focus_props = focus.properties.as_object().cloned().unwrap_or_default();
        focus_props.insert("agent".to_string(), serde_json::json!(req.agent.clone()));
        focus_props.insert(
            "proposal_id".to_string(),
            serde_json::json!(proposal.id.clone()),
        );
        focus_props.insert("status".to_string(), serde_json::json!("active"));
        focus_props.insert(
            "last_synced_at".to_string(),
            serde_json::json!(now.to_rfc3339()),
        );
        if let Some(session) = req.session.as_deref().filter(|value| !value.is_empty()) {
            focus_props.insert("session".to_string(), serde_json::json!(session));
        }
        if let Some(goal) = req
            .current_goal
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            focus_props.insert("current_goal".to_string(), serde_json::json!(goal));
        }
        append_string_property(&mut focus_props, "observations", req.observation.as_deref());
        append_string_property(
            &mut focus_props,
            "active_assumptions",
            req.assumption.as_deref(),
        );
        append_string_property(
            &mut focus_props,
            "open_questions",
            req.open_question.as_deref(),
        );
        append_string_property(
            &mut focus_props,
            "pending_writeback_items",
            req.pending_writeback_item.as_deref(),
        );
        focus.properties = serde_json::Value::Object(focus_props);
        focus.updated_at = now;
        self.upsert_node(&focus)?;

        self.upsert_edge(&Edge {
            source_id: agent_id.clone(),
            target_id: focus_id.clone(),
            relation: EdgeRelation::WorkingOn,
            properties: serde_json::json!({"role": "agent_focus"}),
            worktree: String::new(),
        })?;
        self.upsert_edge(&Edge {
            source_id: focus_id.clone(),
            target_id: proposal.id.clone(),
            relation: EdgeRelation::WorkingOn,
            properties: serde_json::json!({"role": "proposal_focus"}),
            worktree: String::new(),
        })?;

        let mutation = Mutation {
            id: format!("mut:{}", uuid::Uuid::new_v4()),
            timestamp: now,
            agent: Some(req.agent.clone()),
            session: req.session.clone(),
            action: "manage_proposal".to_string(),
            target_node: Some(proposal.id.clone()),
            from_value: serde_json::to_string(&serde_json::json!({
                "status": previous_status,
                "disposition": previous_disposition,
            }))
            .ok(),
            to_value: serde_json::to_string(&serde_json::json!({
                "status": req.status,
                "disposition": req.disposition,
                "work_focus": focus_id,
            }))
            .ok(),
            reason: Some(req.reason.clone()),
            details: serde_json::json!({
                "agent_work_focus_id": focus.id,
                "current_goal": req.current_goal,
                "observation": req.observation,
                "assumption": req.assumption,
                "open_question": req.open_question,
                "pending_writeback_item": req.pending_writeback_item,
            }),
        };
        self.record_mutation(&mutation)?;

        Ok(ManageProposalResult {
            proposal,
            agent_node,
            work_focus: focus,
            mutation,
        })
    }

    fn resolve_proposal_node(&self, proposal_id: &str) -> Result<Option<Node>> {
        let mut candidates = vec![proposal_id.to_string()];
        if !proposal_id.contains(':') {
            candidates.push(format!("doc:{proposal_id}"));
            candidates.push(format!("proposal:{proposal_id}"));
        }
        if let Some(stripped) = proposal_id.strip_prefix("proposal:") {
            candidates.push(format!("doc:{stripped}"));
        }
        if let Some(stripped) = proposal_id.strip_prefix("doc:") {
            candidates.push(format!("proposal:{stripped}"));
        }

        candidates.sort();
        candidates.dedup();
        for candidate in candidates {
            if let Some(node) = self.get_node(&candidate)? {
                if node.kind == NodeKind::Proposal {
                    return Ok(Some(node));
                }
            }
        }
        Ok(None)
    }
}

fn append_string_property(
    props: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: Option<&str>,
) {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return;
    };
    let entry = props
        .entry(key.to_string())
        .or_insert_with(|| serde_json::json!([]));
    if !entry.is_array() {
        *entry = serde_json::json!([]);
    }
    let Some(items) = entry.as_array_mut() else {
        return;
    };
    if !items.iter().any(|item| item.as_str() == Some(value)) {
        items.push(serde_json::json!(value));
    }
}

fn graph_id_slug(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

// ── Row mappers ──

fn row_to_node(row: &rusqlite::Row) -> Result<Node> {
    let kind_str: String = row.get(1)?;
    let props_str: String = row.get(3)?;
    let created_str: String = row.get(6)?;
    let updated_str: String = row.get(7)?;
    let embedding_blob: Option<Vec<u8>> = row.get(8)?;
    let embedding_updated: Option<String> = row.get(11)?;

    Ok(Node {
        id: row.get(0)?,
        kind: NodeKind::from_str(&kind_str).unwrap_or(NodeKind::Component),
        name: row.get(2)?,
        properties: serde_json::from_str(&props_str).unwrap_or_default(),
        file_path: row.get(4)?,
        worktree: row.get(5)?,
        created_at: chrono::DateTime::parse_from_rfc3339(&created_str)
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .unwrap_or_else(|_| chrono::Utc::now()),
        updated_at: chrono::DateTime::parse_from_rfc3339(&updated_str)
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .unwrap_or_else(|_| chrono::Utc::now()),
        embedding: embedding_blob.map(|b| crate::schema::deserialize_embedding(&b)),
        embedding_model: row.get(9)?,
        embedding_dims: row.get(10)?,
        embedding_updated: embedding_updated.and_then(|s| {
            chrono::DateTime::parse_from_rfc3339(&s)
                .ok()
                .map(|dt| dt.with_timezone(&chrono::Utc))
        }),
        embedding_hash: row.get(12)?,
    })
}

fn row_to_edge(row: &rusqlite::Row) -> Result<Edge> {
    let rel_str: String = row.get(2)?;
    let props_str: String = row.get(3)?;
    Ok(Edge {
        source_id: row.get(0)?,
        target_id: row.get(1)?,
        relation: EdgeRelation::from_str(&rel_str).unwrap_or(EdgeRelation::References),
        properties: serde_json::from_str(&props_str).unwrap_or_default(),
        worktree: row.get(4)?,
    })
}

fn row_to_snippet(row: &rusqlite::Row) -> Result<Snippet> {
    let kind_str: String = row.get(2)?;
    Ok(Snippet {
        id: row.get(0)?,
        node_id: row.get(1)?,
        kind: SnippetKind::from_str(&kind_str).unwrap_or(SnippetKind::Function),
        signature: row.get(3)?,
        doc_comment: row.get(4)?,
        body: row.get(5)?,
        body_hash: row.get(6)?,
        file_path: row.get(7)?,
        line_start: row.get(8)?,
        line_end: row.get(9)?,
        language: row.get(10)?,
    })
}

fn row_to_mutation(row: &rusqlite::Row) -> Result<Mutation> {
    let ts_str: String = row.get(1)?;
    let details_str: String = row.get(9)?;
    Ok(Mutation {
        id: row.get(0)?,
        timestamp: chrono::DateTime::parse_from_rfc3339(&ts_str)
            .map(|dt| dt.with_timezone(&chrono::Utc))
            .unwrap_or_else(|_| chrono::Utc::now()),
        agent: row.get(2)?,
        session: row.get(3)?,
        action: row.get(4)?,
        target_node: row.get(5)?,
        from_value: row.get(6)?,
        to_value: row.get(7)?,
        reason: row.get(8)?,
        details: serde_json::from_str(&details_str).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts5_literal_query_quotes_every_token() {
        assert_eq!(
            fts5_literal_query("model-oracle"),
            Some("\"model-oracle\"".to_string())
        );
        assert_eq!(
            fts5_literal_query("session turn repair"),
            Some("\"session\" \"turn\" \"repair\"".to_string())
        );
        // Embedded double quotes are FTS5's own escape for a literal quote.
        assert_eq!(
            fts5_literal_query("say \"hi\""),
            Some("\"say\" \"\"\"hi\"\"\"".to_string())
        );
        // Other MATCH-grammar punctuation (`:`, `*`) is just text once quoted.
        assert_eq!(
            fts5_literal_query("agent:jane*"),
            Some("\"agent:jane*\"".to_string())
        );
        assert_eq!(fts5_literal_query(""), None);
        assert_eq!(fts5_literal_query("   "), None);
    }

    /// DEF-198: a hyphenated node name (`model-oracle`) used to raise
    /// `no such column: oracle` because raw text hit FTS5's MATCH grammar,
    /// where `-` is the column-filter/NOT operator. It must now be found by
    /// its exact name and by any of its words, without erroring.
    #[test]
    fn search_nodes_handles_hyphenated_terms() {
        let engine = GraphEngine::open(":memory:").unwrap();
        let now = chrono::Utc::now();
        engine
            .upsert_node(&Node {
                id: "crate:model-oracle".into(),
                kind: NodeKind::Crate,
                name: "model-oracle".into(),
                properties: serde_json::json!({}),
                file_path: None,
                worktree: "develop".into(),
                created_at: now,
                updated_at: now,
                embedding: None,
                embedding_model: None,
                embedding_dims: None,
                embedding_updated: None,
                embedding_hash: None,
            })
            .unwrap();

        let by_full_name = engine.search_nodes("model-oracle").unwrap();
        assert_eq!(by_full_name.len(), 1, "exact hyphenated name must match");
        assert_eq!(by_full_name[0].id, "crate:model-oracle");

        let by_bare_word = engine.search_nodes("oracle").unwrap();
        assert_eq!(by_bare_word.len(), 1, "a word inside the name must match");

        assert!(
            engine
                .search_nodes("no-such-crate-anywhere")
                .unwrap()
                .is_empty(),
            "a clean miss must return no results, not an error"
        );
        assert!(engine.search_nodes("   ").unwrap().is_empty());
    }

    /// The three write paths that call `sync_node_fts` (`upsert_node`,
    /// `insert_node_if_absent`, `compare_and_swap_node`) all used the same
    /// broken `ON CONFLICT DO NOTHING` on a virtual table before this fix —
    /// silently swallowed by `.ok()`, so `nodes_fts` was NEVER populated by
    /// any of them. Exercise all three.
    #[test]
    fn every_node_write_path_keeps_the_search_index_current() {
        let engine = GraphEngine::open(":memory:").unwrap();
        let now = chrono::Utc::now();
        let mk = |id: &str, name: &str| Node {
            id: id.into(),
            kind: NodeKind::Crate,
            name: name.into(),
            properties: serde_json::json!({}),
            file_path: None,
            worktree: "develop".into(),
            created_at: now,
            updated_at: now,
            embedding: None,
            embedding_model: None,
            embedding_dims: None,
            embedding_updated: None,
            embedding_hash: None,
        };

        engine
            .insert_node_if_absent(&mk("crate:a", "aiua"))
            .unwrap();
        assert_eq!(engine.search_nodes("aiua").unwrap().len(), 1);

        engine
            .upsert_node(&mk("crate:b", "ansible-mesh-core"))
            .unwrap();
        assert_eq!(engine.search_nodes("ansible-mesh-core").unwrap().len(), 1);

        let c = mk("crate:c", "philote");
        engine.upsert_node(&c).unwrap();
        engine.compare_and_swap_node(&c, now).unwrap();
        assert_eq!(engine.search_nodes("philote").unwrap().len(), 1);

        // DEF-199 (known, separate gap — not this slice's fix): a rename
        // does not currently resync the index, so the OLD name is still
        // findable. Documented here so a future fix flips this assertion,
        // not just discovers the behavior by surprise.
        let mut renamed = mk("crate:d", "before-rename");
        engine.upsert_node(&renamed).unwrap();
        renamed.name = "after-rename".into();
        engine.upsert_node(&renamed).unwrap();
        assert_eq!(
            engine.search_nodes("before-rename").unwrap().len(),
            1,
            "DEF-199: a rename does not resync nodes_fts yet"
        );
    }

    /// `upsert_snippet` never synced `snippets_fts` at all — `search_snippets`
    /// returned zero results for everything, unconditionally.
    #[test]
    fn search_snippets_finds_an_upserted_snippet() {
        let engine = GraphEngine::open(":memory:").unwrap();
        engine
            .upsert_snippet(&Snippet {
                id: "snip:fetch-agent-command-manifest".into(),
                node_id: "fn:fetch_agent_command_manifest".into(),
                kind: SnippetKind::Function,
                signature: "fn fetch_agent_command_manifest(agent_id: &str)".into(),
                doc_comment: Some("Read the seat's command menu.".into()),
                body: Some("graph.get_apartment(agent_id, \"command_manifest\")".into()),
                body_hash: "abc123".into(),
                file_path: "crates/aiua/src/service/command_manifest.rs".into(),
                line_start: 1,
                line_end: 5,
                language: "rust".into(),
            })
            .unwrap();

        assert_eq!(engine.search_snippets("command_manifest").unwrap().len(), 1);
        assert_eq!(
            engine
                .search_snippets("fetch_agent_command_manifest")
                .unwrap()
                .len(),
            1,
            "a hyphen-free but underscore-bearing identifier must also match"
        );
        assert!(engine
            .search_snippets("nothing-in-this-body")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn embeddings_survive_a_scanned_upsert() {
        let engine = GraphEngine::open(":memory:").unwrap();
        let now = chrono::Utc::now();
        let mk = |embedding: Option<Vec<f32>>| Node {
            id: "doc:proposal-a".into(),
            kind: NodeKind::Document,
            name: "Proposal A".into(),
            properties: serde_json::json!({}),
            file_path: None,
            worktree: "develop".into(),
            created_at: now,
            updated_at: now,
            embedding,
            embedding_model: embedding_model_for_test(),
            embedding_dims: Some(384),
            embedding_updated: Some(now),
            embedding_hash: Some("abc".into()),
        };

        engine.upsert_node(&mk(Some(vec![0.1, 0.2, 0.3]))).unwrap();
        // A rescan writes the node again without an embedding; scans no
        // longer delete nodes, so the stored embedding is kept.
        engine.upsert_scanned_node(&mk(None)).unwrap();
        let node = engine.get_node("doc:proposal-a").unwrap().unwrap();
        assert_eq!(node.embedding.unwrap().len(), 3);
    }

    fn embedding_model_for_test() -> Option<String> {
        Some("test-model".into())
    }

    #[test]
    fn test_engine_basic_crud() {
        let mut engine = GraphEngine::open(":memory:").unwrap();
        let now = chrono::Utc::now();

        let node = Node {
            id: "test-node-1".into(),
            kind: NodeKind::Crate,
            name: "test-crate".into(),
            properties: serde_json::json!({"version": "0.1.0"}),
            file_path: Some("Cargo.toml".into()),
            worktree: "main".into(),
            created_at: now,
            updated_at: now,
            embedding: None,
            embedding_model: None,
            embedding_dims: None,
            embedding_updated: None,
            embedding_hash: None,
        };

        engine.upsert_node(&node).unwrap();
        let fetched = engine.get_node("test-node-1").unwrap().unwrap();
        assert_eq!(fetched.name, "test-crate");
        assert_eq!(fetched.kind, NodeKind::Crate);

        let edge = Edge {
            source_id: "test-node-1".into(),
            target_id: "test-node-2".into(),
            relation: EdgeRelation::Contains,
            properties: serde_json::json!({}),
            worktree: "main".into(),
        };
        engine.upsert_edge(&edge).unwrap();
        let edges = engine.get_edges_from("test-node-1").unwrap();
        assert_eq!(edges.len(), 1);

        // Test transaction
        engine.transaction(|tx| {
            tx.execute(
                "INSERT INTO nodes (id, kind, name, properties, worktree, created_at, updated_at)
                 VALUES ('tx-node', 'module', 'tx-mod', '{}', 'main', '2024-01-01T00:00:00Z', '2024-01-01T00:00:00Z')",
                [],
            )?;
            Ok(())
        }).unwrap();

        let tx_node = engine.get_node("tx-node").unwrap();
        assert!(tx_node.is_some());
    }

    #[test]
    fn test_manage_proposal_updates_shared_state_and_agent_focus() {
        let engine = GraphEngine::open(":memory:").unwrap();
        let now = chrono::Utc::now();

        engine
            .upsert_node(&Node {
                id: "doc:graph-intelligence".into(),
                kind: NodeKind::Proposal,
                name: "Graph Intelligence".into(),
                properties: serde_json::json!({
                    "status": "proposed",
                    "disposition": "proposed",
                }),
                file_path: Some("docs/architecture/GRAPH_INTELLIGENCE_PROPOSAL.md".into()),
                worktree: String::new(),
                created_at: now,
                updated_at: now,
                embedding: None,
                embedding_model: None,
                embedding_dims: None,
                embedding_updated: None,
                embedding_hash: None,
            })
            .unwrap();

        let result = engine
            .manage_proposal(ManageProposalRequest {
                proposal_id: "graph-intelligence".into(),
                agent: "codex".into(),
                session: Some("session:test".into()),
                status: Some("accepted-current-slice".into()),
                disposition: Some("accepted for current slice".into()),
                current_goal: Some("Make proposals graph-managed".into()),
                observation: Some("Proposal state needs a structured agent focus.".into()),
                assumption: Some("Markdown remains an export projection.".into()),
                open_question: Some("Which fields should write back automatically?".into()),
                pending_writeback_item: Some("Update Graph Intelligence proposal text.".into()),
                reason: "prove proposal management in intel-graph".into(),
            })
            .unwrap();

        assert_eq!(result.proposal.id, "doc:graph-intelligence");
        assert_eq!(
            result.proposal.properties["status"],
            "accepted-current-slice"
        );
        assert_eq!(result.work_focus.kind, NodeKind::AgentWorkFocus);
        assert_eq!(
            result.work_focus.properties["current_goal"],
            "Make proposals graph-managed"
        );
        assert_eq!(
            result.work_focus.properties["active_assumptions"][0],
            "Markdown remains an export projection."
        );

        let focus_edges = engine.get_edges_from(&result.work_focus.id).unwrap();
        assert!(focus_edges.iter().any(|edge| {
            edge.relation == EdgeRelation::WorkingOn && edge.target_id == "doc:graph-intelligence"
        }));

        let mutations = engine
            .get_mutations(Some("doc:graph-intelligence"), 10)
            .unwrap();
        assert!(mutations
            .iter()
            .any(|mutation| mutation.action == "manage_proposal"));
    }

    #[test]
    fn record_memory_true_up_finding_creates_audited_task() {
        let engine = GraphEngine::open(":memory:").unwrap();
        let now = chrono::Utc::now();
        engine
            .upsert_node(&Node {
                id: "doc:memory-cultivation-true-up".into(),
                kind: NodeKind::Proposal,
                name: "Memory Cultivation True-Up".into(),
                properties: serde_json::json!({}),
                file_path: Some("docs/architecture/MEMORY_CULTIVATION_TRUE_UP_PROPOSAL.md".into()),
                worktree: String::new(),
                created_at: now,
                updated_at: now,
                embedding: None,
                embedding_model: None,
                embedding_dims: None,
                embedding_updated: None,
                embedding_hash: None,
            })
            .unwrap();

        let result = engine
            .record_memory_true_up_finding(MemoryTrueUpFindingRequest {
                finding_id: Some("test-finding".into()),
                finding_type: "contradicted".into(),
                scope: Some("session".into()),
                summary: "Memory says rollout is complete; observed runtime is still old.".into(),
                muninn_ids: vec!["01TEST".into()],
                graph_ids: vec!["doc:memory-cultivation-true-up".into()],
                evidence_refs: vec!["cargo check -p philote".into()],
                resolution: Some("deploy updated binaries before claiming live-green".into()),
                recommended_action: Some("true_up_required".into()),
                requires_operator: true,
                agent: Some("codex".into()),
                session: Some("session:test".into()),
            })
            .unwrap();

        assert_eq!(result.finding.id, "memory_true_up:test-finding");
        assert_eq!(result.finding.properties["kind"], "memory_true_up_finding");
        assert_eq!(result.mutation.action, "memory_true_up");

        let edges = engine
            .get_edges_from("memory_true_up:test-finding")
            .unwrap();
        assert!(edges.iter().any(|edge| {
            edge.relation == EdgeRelation::References
                && edge.target_id == "doc:memory-cultivation-true-up"
        }));
    }
}
