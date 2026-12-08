use graph_intelligence::{full_scan, Edge, EdgeRelation, GraphEngine, Node, NodeKind, ScanConfig};
use std::path::PathBuf;

/// Find the workspace root by walking up from the current crate's manifest dir.
fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // crates/graph-intelligence -> go up two levels to workspace root
    manifest
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .expect("Could not find workspace root")
}

#[test]
fn test_full_workspace_scan() {
    let root = workspace_root();
    println!("Workspace root: {}", root.display());

    let mut engine = GraphEngine::open(":memory:").expect("Failed to create in-memory engine");

    let config = ScanConfig {
        rust_roots: vec!["crates".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: "develop".to_string(),
    };

    let result = full_scan(&root, &config, &mut engine).expect("Full scan failed");

    println!("\n=== Scan Results ===");
    println!("Crates:    {}", result.crates);
    println!("Modules:   {}", result.modules);
    println!("Types:     {}", result.types);
    println!("Functions: {}", result.functions);
    println!("Tests:     {}", result.tests);
    println!("Snippets:  {}", result.snippets);
    println!("Docs:      {}", result.docs);
    println!("Commits:   {}", result.commits);
    println!("Branches:  {}", result.branches);
    println!("Duration:  {}ms", result.duration_ms);

    // Assertions: we should find real data from the philotic-stack workspace
    assert!(result.crates > 0, "Expected > 0 crate nodes");
    assert!(result.modules > 0, "Expected > 0 module nodes");
    assert!(result.types > 0, "Expected > 0 type nodes");
    assert!(result.docs > 0, "Expected > 0 doc nodes from docs/");

    // Verify we can query specific node kinds
    let crate_nodes = engine
        .query_nodes(Some(NodeKind::Crate), None)
        .expect("Failed to query crate nodes");
    println!("\nCrate nodes found:");
    for node in &crate_nodes {
        println!("  - {} ({})", node.name, node.id);
    }
    assert!(!crate_nodes.is_empty());

    let proposal_nodes = engine
        .query_nodes(Some(NodeKind::Proposal), None)
        .expect("Failed to query proposal nodes");
    println!("\nProposal nodes found: {}", proposal_nodes.len());
    for node in proposal_nodes.iter().take(5) {
        println!("  - {} ({})", node.name, node.id);
    }
    assert!(
        !proposal_nodes.is_empty(),
        "Expected proposal nodes from docs"
    );

    // Verify seam nodes exist from SEAM_REGISTRY
    let seam_nodes = engine
        .query_nodes(Some(NodeKind::Seam), None)
        .expect("Failed to query seam nodes");
    println!("\nSeam nodes found: {}", seam_nodes.len());
    for node in seam_nodes.iter().take(5) {
        println!("  - {} ({})", node.name, node.id);
    }

    // Verify we have edges
    let edge_count = engine.count_edges().expect("Failed to count edges");
    println!("\nTotal edges: {}", edge_count);
    assert!(edge_count > 0, "Expected > 0 edges");

    // Verify snippets
    let snippet_count = engine.count_snippets().expect("Failed to count snippets");
    println!("Total snippets: {}", snippet_count);
    assert!(snippet_count > 0, "Expected > 0 snippets");

    println!("\n=== Scan test passed ===");
}

#[test]
fn test_engine_in_memory() {
    let engine = GraphEngine::open(":memory:").expect("Failed to open in-memory DB");

    let now = chrono::Utc::now();
    let node = graph_intelligence::Node {
        id: "test:1".into(),
        kind: NodeKind::Crate,
        name: "test-crate".into(),
        properties: serde_json::json!({}),
        file_path: None,
        worktree: "test".into(),
        created_at: now,
        updated_at: now,
        embedding: None,
        embedding_model: None,
        embedding_dims: None,
        embedding_updated: None,
        embedding_hash: None,
    };

    engine.upsert_node(&node).unwrap();
    let fetched = engine.get_node("test:1").unwrap().unwrap();
    assert_eq!(fetched.name, "test-crate");
    assert_eq!(fetched.kind, NodeKind::Crate);

    // Test upsert overwrites
    let updated = graph_intelligence::Node {
        id: "test:1".into(),
        kind: NodeKind::Crate,
        name: "updated-name".into(),
        properties: serde_json::json!({"updated": true}),
        file_path: None,
        worktree: "test".into(),
        created_at: now,
        updated_at: now,
        embedding: None,
        embedding_model: None,
        embedding_dims: None,
        embedding_updated: None,
        embedding_hash: None,
    };
    engine.upsert_node(&updated).unwrap();
    let fetched2 = engine.get_node("test:1").unwrap().unwrap();
    assert_eq!(fetched2.name, "updated-name");

    // Test delete
    engine.delete_node("test:1").unwrap();
    assert!(engine.get_node("test:1").unwrap().is_none());
}

#[test]
fn test_plantuml_generation() {
    let root = workspace_root();
    let mut engine = GraphEngine::open(":memory:").expect("Failed to create engine");

    let config = ScanConfig {
        rust_roots: vec!["crates".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: "develop".to_string(),
    };

    full_scan(&root, &config, &mut engine).expect("Scan failed");

    // Try to generate a diagram for any crate that was found
    let crate_nodes = engine
        .query_nodes(Some(NodeKind::Crate), None)
        .expect("Failed to query");

    if let Some(crate_node) = crate_nodes.first() {
        let diagram =
            graph_intelligence::plantuml::generate_crate_diagram(&engine, &crate_node.name)
                .expect("Failed to generate diagram");

        println!(
            "PlantUML for {}:\n{}",
            crate_node.name,
            &diagram[..diagram.len().min(500)]
        );
        assert!(diagram.contains("@startuml"));
        assert!(diagram.contains("@enduml"));
    }
}

#[test]
fn test_graph_authored_doc_content_survives_rescan() {
    let root = workspace_root();
    let mut engine = GraphEngine::open(":memory:").expect("Failed to create engine");

    let config = ScanConfig {
        rust_roots: vec!["crates".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: "develop".to_string(),
    };

    full_scan(&root, &config, &mut engine).expect("Initial scan failed");

    let proposal = engine
        .query_nodes(Some(NodeKind::Proposal), None)
        .expect("Failed to query proposals")
        .into_iter()
        .next()
        .expect("Expected at least one proposal");

    let mut updated = proposal.clone();
    let mut props = updated.properties.as_object().cloned().unwrap_or_default();
    props.insert(
        "content".to_string(),
        serde_json::json!("# Graph-owned content\n\nThis should survive rescan."),
    );
    props.insert("content_format".to_string(), serde_json::json!("markdown"));
    props.insert("content_source".to_string(), serde_json::json!("graph"));
    updated.properties = serde_json::Value::Object(props);
    updated.updated_at = chrono::Utc::now();
    engine
        .upsert_node(&updated)
        .expect("Failed to store graph content");

    full_scan(&root, &config, &mut engine).expect("Rescan failed");

    let rescanned = engine
        .get_node(&proposal.id)
        .expect("Failed to fetch rescanned proposal")
        .expect("Proposal should still exist after rescan");

    assert_eq!(
        rescanned.properties["content_source"],
        serde_json::json!("graph")
    );
    assert!(rescanned.properties["content"]
        .as_str()
        .unwrap_or_default()
        .contains("Graph-owned content"));
}

/// A doc-kind node authored directly in the graph (via `graph_create_node`) has
/// no backing file, so the scanner's on-disk rebuild loop can never recreate it.
/// A scan must therefore leave it — and its edges — alone.
/// Regression: before the `file_path IS NOT NULL` guard, such nodes were deleted
/// permanently and silently by the next scan (including the 6h freshness run).
#[test]
fn test_graph_authored_fileless_proposal_survives_rescan() {
    let root = workspace_root();
    let mut engine = GraphEngine::open(":memory:").expect("Failed to create engine");

    let config = ScanConfig {
        rust_roots: vec!["crates".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: "develop".to_string(),
    };

    full_scan(&root, &config, &mut engine).expect("Initial scan failed");

    // Mirror exactly what the `graph_create_node` MCP tool builds:
    // file_path: None, worktree: "".
    let authored = Node {
        id: "proposal:graph-native-authoring-test".to_string(),
        kind: NodeKind::Proposal,
        name: "Graph Native Authoring Test".to_string(),
        properties: serde_json::json!({
            "status": "proposed",
            "domain": "workflow-docs",
            "content": "# Authored in the graph\n\nNo markdown file backs this node.",
            "content_source": "graph",
        }),
        file_path: None,
        worktree: String::new(),
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
        embedding: None,
        embedding_model: None,
        embedding_dims: None,
        embedding_updated: None,
        embedding_hash: None,
    };
    engine
        .upsert_node(&authored)
        .expect("Failed to author file-less proposal");

    // An edge from the authored node to a scanned node must also survive.
    let scanned_proposal = engine
        .query_nodes(Some(NodeKind::Proposal), None)
        .expect("Failed to query proposals")
        .into_iter()
        .find(|n| n.file_path.is_some())
        .expect("Expected at least one file-backed proposal");
    engine
        .upsert_edge(&Edge {
            source_id: authored.id.clone(),
            target_id: scanned_proposal.id.clone(),
            relation: EdgeRelation::References,
            properties: serde_json::json!({}),
            worktree: String::new(),
        })
        .expect("Failed to create edge from authored node");

    let mut decision = authored.clone();
    decision.id = "decision:graph-native-authoring-test".to_string();
    decision.kind = NodeKind::Decision;
    engine
        .upsert_node(&decision)
        .expect("Failed to create decision");
    engine
        .upsert_edge(&Edge {
            source_id: decision.id.clone(),
            target_id: scanned_proposal.id.clone(),
            relation: EdgeRelation::References,
            properties: serde_json::json!({}),
            worktree: String::new(),
        })
        .expect("Failed to create decision reference");

    full_scan(&root, &config, &mut engine).expect("Rescan failed");
    assert!(
        engine
            .get_edges_from(&decision.id)
            .unwrap()
            .iter()
            .any(|e| e.target_id == scanned_proposal.id),
        "Graph-authored decision reference to scanned document must survive"
    );

    let survived = engine
        .get_node(&authored.id)
        .expect("Failed to fetch authored proposal")
        .expect("File-less graph-authored proposal must survive rescan");
    assert_eq!(survived.name, "Graph Native Authoring Test");
    assert_eq!(
        survived.properties["content_source"],
        serde_json::json!("graph")
    );
    assert!(survived.properties["content"]
        .as_str()
        .unwrap_or_default()
        .contains("Authored in the graph"));

    let edges = engine
        .get_edges_from(&authored.id)
        .expect("Failed to fetch edges for authored proposal");
    assert!(
        edges.iter().any(|e| e.target_id == scanned_proposal.id),
        "Edge from the graph-authored node must survive rescan"
    );
}

#[test]
fn test_reference_placeholders_preserve_existing_graph_properties() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("docs")).unwrap();
    std::fs::write(root.path().join("docs/proposal.md"),
        "---\ntitle: Placeholder fixture\ndoc_type: proposal\nactive_seams:\n- retained-seam\nimplemented_by:\n- retained-slice\n---\n# Fixture\n").unwrap();
    let engine = GraphEngine::open(":memory:").unwrap();
    graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
    for id in ["seam:retained-seam", "slice:retained-slice"] {
        let mut node = engine.get_node(id).unwrap().unwrap();
        node.properties = serde_json::json!({"status":"completed", "summary":"Keep the verified outcome", "owner":"Priti"});
        engine.upsert_node(&node).unwrap();
    }
    for _ in 0..2 {
        graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
        for id in ["seam:retained-seam", "slice:retained-slice"] {
            let node = engine.get_node(id).unwrap().unwrap();
            assert_eq!(
                node.properties["status"], "completed",
                "{id} status was overwritten by a reference placeholder"
            );
            assert_eq!(node.properties["summary"], "Keep the verified outcome");
            assert_eq!(node.properties["owner"], "Priti");
        }
    }
}

// ── Ledger nodes survive scans (upsert-only) ──

fn write_task_doc(root: &std::path::Path, name: &str, status: &str, related: Option<&str>) {
    let related = related
        .map(|r| format!("related_docs:\n- {r}\n"))
        .unwrap_or_default();
    std::fs::write(
        root.join(format!("docs/{name}.md")),
        format!("---\ntitle: {name}\ndoc_type: task\nstatus: {status}\n{related}---\n# {name}\n"),
    )
    .unwrap();
}

fn ledger_fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("docs")).unwrap();
    write_task_doc(root.path(), "alpha-task", "open", Some("reference-note.md"));
    write_task_doc(root.path(), "beta-task", "open", None);
    std::fs::write(
        root.path().join("docs/reference-note.md"),
        "---\ntitle: Reference note\ndoc_type: reference\n---\n# Note\n",
    )
    .unwrap();
    root
}

fn scan(root: &std::path::Path, engine: &GraphEngine) {
    graph_intelligence::scanner::docs::scan_docs(root, engine).unwrap();
}

/// Agent-written properties on a file-backed task, and its created_at, must
/// survive every rescan; fields the file declares still follow the file.
#[test]
fn test_agent_properties_on_file_backed_task_survive_rescan() {
    let root = ledger_fixture();
    let engine = GraphEngine::open(":memory:").unwrap();
    scan(root.path(), &engine);

    let mut task = engine.get_node("task:alpha-task").unwrap().unwrap();
    let created_at = task.created_at;
    let props = task.properties.as_object_mut().unwrap();
    props.insert("owner".into(), serde_json::json!("agent:rowan"));
    props.insert(
        "notes".into(),
        serde_json::json!("Blocked on the lease answer"),
    );
    props.insert("approver".into(), serde_json::json!("Jared"));
    engine.upsert_node(&task).unwrap();

    std::thread::sleep(std::time::Duration::from_millis(5));
    write_task_doc(
        root.path(),
        "alpha-task",
        "in_review",
        Some("reference-note.md"),
    );
    for _ in 0..2 {
        scan(root.path(), &engine);
    }

    let task = engine.get_node("task:alpha-task").unwrap().unwrap();
    assert_eq!(task.properties["owner"], "agent:rowan");
    assert_eq!(task.properties["notes"], "Blocked on the lease answer");
    assert_eq!(task.properties["approver"], "Jared");
    assert_eq!(
        task.properties["status"], "in_review",
        "a field the file declares still follows the file"
    );
    assert_eq!(
        task.created_at, created_at,
        "rescans must not recreate the node"
    );
    assert!(task.properties.get("source_missing").is_none());
}

/// A ledger node whose file is deleted is flagged, not deleted, and the flag
/// clears when the file comes back.
#[test]
fn test_deleted_source_marks_ledger_node_instead_of_deleting() {
    let root = ledger_fixture();
    let engine = GraphEngine::open(":memory:").unwrap();
    scan(root.path(), &engine);

    let mut task = engine.get_node("task:beta-task").unwrap().unwrap();
    task.properties
        .as_object_mut()
        .unwrap()
        .insert("owner".into(), serde_json::json!("priti"));
    engine.upsert_node(&task).unwrap();

    std::fs::remove_file(root.path().join("docs/beta-task.md")).unwrap();
    scan(root.path(), &engine);
    let missing = engine
        .get_node("task:beta-task")
        .unwrap()
        .expect("a ledger node must survive its source file being deleted");
    assert_eq!(missing.properties["source_missing"], true);
    let since = missing.properties["source_missing_since"].clone();
    assert!(since.is_string());
    assert_eq!(missing.properties["owner"], "priti");

    // A second scan keeps the original since-timestamp.
    scan(root.path(), &engine);
    let still = engine.get_node("task:beta-task").unwrap().unwrap();
    assert_eq!(still.properties["source_missing_since"], since);

    // Reference docs are never deleted either: flagged the same way.
    std::fs::remove_file(root.path().join("docs/reference-note.md")).unwrap();
    scan(root.path(), &engine);
    let note = engine
        .get_node("doc:reference-note")
        .unwrap()
        .expect("a scan never deletes a doc node");
    assert_eq!(note.properties["source_missing"], true);

    write_task_doc(root.path(), "beta-task", "open", None);
    scan(root.path(), &engine);
    let back = engine.get_node("task:beta-task").unwrap().unwrap();
    assert!(back.properties.get("source_missing").is_none());
    assert!(back.properties.get("source_missing_since").is_none());
    assert_eq!(back.properties["owner"], "priti");
}

/// Edges an agent writes between file-backed ledger nodes survive rescans,
/// while scanner edges follow the frontmatter that declares them.
#[test]
fn test_authored_edges_survive_and_scan_edges_follow_frontmatter() {
    let root = ledger_fixture();
    let engine = GraphEngine::open(":memory:").unwrap();
    scan(root.path(), &engine);

    let scan_edge = engine
        .get_edges_from("task:alpha-task")
        .unwrap()
        .into_iter()
        .find(|e| e.target_id == "doc:reference-note")
        .expect("frontmatter related_docs edge");
    assert_eq!(scan_edge.properties["origin"], "scan");

    for (target, relation) in [
        ("task:beta-task", EdgeRelation::Blocks),
        ("doc:reference-note", EdgeRelation::DependsOn),
    ] {
        engine
            .upsert_edge(&Edge {
                source_id: "task:alpha-task".into(),
                target_id: target.into(),
                relation,
                properties: serde_json::json!({"by": "agent:theo"}),
                worktree: String::new(),
            })
            .unwrap();
    }

    // Drop the related_docs reference from the file and rescan twice.
    write_task_doc(root.path(), "alpha-task", "open", None);
    scan(root.path(), &engine);
    scan(root.path(), &engine);

    let edges = engine.get_edges_from("task:alpha-task").unwrap();
    assert!(
        edges
            .iter()
            .any(|e| e.target_id == "task:beta-task" && e.relation == EdgeRelation::Blocks),
        "agent edge between two file-backed tasks must survive"
    );
    assert!(
        edges
            .iter()
            .any(|e| e.target_id == "doc:reference-note" && e.relation == EdgeRelation::DependsOn),
        "agent edge from a task to a reference doc must survive"
    );
    let stale = edges
        .iter()
        .find(|e| e.target_id == "doc:reference-note" && e.relation == EdgeRelation::References)
        .expect("a scan never deletes an edge, even its own");
    assert_eq!(
        stale.properties["source_missing"], true,
        "a scanner edge whose frontmatter line was removed is flagged"
    );

    // Putting the line back clears the flag.
    write_task_doc(root.path(), "alpha-task", "open", Some("reference-note.md"));
    scan(root.path(), &engine);
    let back = engine
        .get_edges_from("task:alpha-task")
        .unwrap()
        .into_iter()
        .find(|e| e.target_id == "doc:reference-note" && e.relation == EdgeRelation::References)
        .unwrap();
    assert!(back.properties.get("source_missing").is_none());
}

/// task.md and SEAM_REGISTRY rows keep agent-written properties too.
#[test]
fn test_parsed_task_and_seam_rows_keep_agent_properties() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("docs/architecture")).unwrap();
    std::fs::write(
        root.path().join("docs/task.md"),
        "# Now\n- [ ] Ship the fix\n",
    )
    .unwrap();
    std::fs::write(
        root.path().join("docs/architecture/SEAM_REGISTRY.md"),
        "| Seam | Domain | Proposal | Task |\n| --- | --- | --- | --- |\n| `ledger-seam` | graph | X.md | t |\n",
    )
    .unwrap();
    let engine = GraphEngine::open(":memory:").unwrap();
    scan(root.path(), &engine);
    let task_id = task_id_named(&engine, "Ship the fix");

    for id in [task_id.as_str(), "seam:ledger-seam"] {
        let mut node = engine.get_node(id).unwrap().unwrap();
        node.properties
            .as_object_mut()
            .unwrap()
            .insert("owner".into(), serde_json::json!("agent:felix"));
        engine.upsert_node(&node).unwrap();
    }
    std::fs::write(
        root.path().join("docs/task.md"),
        "# Now\n- [x] Ship the fix\n",
    )
    .unwrap();
    scan(root.path(), &engine);

    let task = engine.get_node(&task_id).unwrap().unwrap();
    assert_eq!(task.properties["owner"], "agent:felix");
    assert_eq!(
        task.properties["done"], true,
        "parsed fields still follow the file"
    );
    let seam = engine.get_node("seam:ledger-seam").unwrap().unwrap();
    assert_eq!(seam.properties["owner"], "agent:felix");
    assert_eq!(seam.properties["domain"], "graph");
}

/// A full scan deletes nothing. Code that left the source is kept and
/// flagged, the scanner's edge to it is kept and flagged, authored
/// properties and links on code nodes survive, and code that comes back
/// loses the flag.
#[test]
fn test_full_scan_flags_removed_code_instead_of_deleting() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("crates/demo/src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        root.path().join("crates/demo/Cargo.toml"),
        "[package]\nname = \"demo\"\n",
    )
    .unwrap();
    let write_lib = |with_gone: bool| {
        let gone = if with_gone { "pub fn gone() {}\n" } else { "" };
        std::fs::write(src.join("lib.rs"), format!("pub fn kept() {{}}\n{gone}")).unwrap();
    };
    write_lib(true);
    let config = ScanConfig {
        rust_roots: vec!["crates".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: "develop".to_string(),
    };
    let mut engine = GraphEngine::open(":memory:").unwrap();
    full_scan(root.path(), &config, &mut engine).unwrap();

    let fn_id = |name: &str| {
        engine
            .query_nodes(Some(NodeKind::Function), None)
            .unwrap()
            .into_iter()
            .find(|n| n.name == name)
            .unwrap_or_else(|| panic!("no function node named {name}"))
            .id
    };
    let gone = fn_id("gone");
    let kept = fn_id("kept");
    let created = engine.get_node(&kept).unwrap().unwrap().created_at;
    let scan_edges_to_gone: Vec<Edge> = engine
        .get_edges_to(&gone)
        .unwrap()
        .into_iter()
        .filter(|e| e.properties["origin"] == "scan")
        .collect();
    assert!(
        !scan_edges_to_gone.is_empty(),
        "the scanner links the function"
    );

    // An agent annotates a code node and links two code nodes.
    let mut node = engine.get_node(&kept).unwrap().unwrap();
    node.properties
        .as_object_mut()
        .unwrap()
        .insert("owner".into(), serde_json::json!("agent:theo"));
    engine.upsert_node(&node).unwrap();
    engine
        .upsert_edge(&Edge {
            source_id: kept.clone(),
            target_id: gone.clone(),
            relation: EdgeRelation::DependsOn,
            properties: serde_json::json!({"note": "agent wrote this"}),
            worktree: "develop".into(),
        })
        .unwrap();

    write_lib(false);
    let result = full_scan(root.path(), &config, &mut engine).unwrap();
    assert_eq!(result.code_nodes_marked_missing, 1);
    assert!(result.scan_edges_marked_missing >= 1);
    assert!(result
        .untagged_edges
        .iter()
        .any(|e| e.starts_with(&kept) && e.ends_with(&gone)));

    let gone_node = engine
        .get_node(&gone)
        .unwrap()
        .expect("a scan never deletes a code node");
    assert_eq!(gone_node.properties["source_missing"], true);
    for edge in engine
        .get_edges_to(&gone)
        .unwrap()
        .into_iter()
        .filter(|e| e.properties["origin"] == "scan")
    {
        assert_eq!(edge.properties["source_missing"], true);
    }
    let kept_node = engine.get_node(&kept).unwrap().unwrap();
    assert_eq!(kept_node.properties["owner"], "agent:theo");
    assert_eq!(kept_node.created_at, created);
    assert!(kept_node.properties.get("source_missing").is_none());
    let authored = engine.get_edges_from(&kept).unwrap();
    assert!(authored
        .iter()
        .any(|e| e.target_id == gone && e.properties["note"] == "agent wrote this"));

    write_lib(true);
    full_scan(root.path(), &config, &mut engine).unwrap();
    let back = engine.get_node(&gone).unwrap().unwrap();
    assert!(back.properties.get("source_missing").is_none());
    for edge in engine
        .get_edges_to(&gone)
        .unwrap()
        .into_iter()
        .filter(|e| e.properties["origin"] == "scan")
    {
        assert!(edge.properties.get("source_missing").is_none());
    }
}

// ── Stable task ids, legacy ids, authored links (Priti's review of PR 718) ──

fn task_id_named(engine: &GraphEngine, name: &str) -> String {
    let matches: Vec<Node> = engine
        .query_nodes(Some(NodeKind::Task), None)
        .unwrap()
        .into_iter()
        .filter(|n| {
            n.name == name
                && n.properties.get("source_missing").is_none()
                && n.properties.get("superseded_by").is_none()
        })
        .collect();
    assert_eq!(matches.len(), 1, "expected one live task named {name:?}");
    matches[0].id.clone()
}

fn write_task_md(root: &std::path::Path, body: &str) {
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/task.md"), body).unwrap();
}

/// Inserting, removing or reordering task.md rows never moves an id onto a
/// different task, so an owner set on one task stays with that task.
#[test]
fn test_task_md_ids_stay_with_their_task_when_rows_move() {
    let root = tempfile::tempdir().unwrap();
    write_task_md(
        root.path(),
        "# Now\n- [ ] Ship the fix\n- [ ] Write the docs\n",
    );
    let engine = GraphEngine::open(":memory:").unwrap();
    scan(root.path(), &engine);

    let docs_id = task_id_named(&engine, "Write the docs");
    let mut node = engine.get_node(&docs_id).unwrap().unwrap();
    node.properties
        .as_object_mut()
        .unwrap()
        .insert("owner".into(), serde_json::json!("agent:theo"));
    engine.upsert_node(&node).unwrap();

    // A new row lands on top and the other two swap.
    write_task_md(
        root.path(),
        "# Now\n- [ ] Urgent new thing\n- [x] Write the docs\n- [ ] Ship the fix\n",
    );
    scan(root.path(), &engine);

    assert_eq!(task_id_named(&engine, "Write the docs"), docs_id);
    let node = engine.get_node(&docs_id).unwrap().unwrap();
    assert_eq!(node.properties["owner"], "agent:theo");
    assert_eq!(node.properties["done"], true);
    for other in ["Urgent new thing", "Ship the fix"] {
        let id = task_id_named(&engine, other);
        assert_ne!(id, docs_id);
        let n = engine.get_node(&id).unwrap().unwrap();
        assert!(
            n.properties.get("owner").is_none(),
            "{other} must not inherit another task's owner"
        );
    }

    // A row whose text now repeats has an ambiguous identity: neither row is
    // written, and the node that held that text is left exactly as it was.
    let ship_id = task_id_named(&engine, "Ship the fix");
    let ship_before = engine.get_node(&ship_id).unwrap().unwrap();
    write_task_md(
        root.path(),
        "# Now\n- [ ] Ship the fix\n- [ ] Ship the fix\n- [ ] Urgent new thing\n",
    );
    let report = graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
    assert_eq!(report.ambiguous_task_rows.len(), 2);
    let ship_after = engine.get_node(&ship_id).unwrap().unwrap();
    assert_eq!(ship_after.properties, ship_before.properties);
    assert_eq!(ship_after.updated_at, ship_before.updated_at);
    let same = engine
        .query_nodes(Some(NodeKind::Task), None)
        .unwrap()
        .into_iter()
        .filter(|n| n.name == "Ship the fix")
        .count();
    assert_eq!(same, 1, "no new node for an ambiguous row");

    // A removed row is kept and flagged, not deleted.
    let removed = engine.get_node(&docs_id).unwrap().unwrap();
    assert_eq!(removed.properties["source_missing"], true);
    assert_eq!(removed.properties["owner"], "agent:theo");
}

/// An explicit id in the row (`<!-- id: ... -->`) is the task's identity: it
/// survives any edit to the row text, and it settles repeated text.
#[test]
fn test_explicit_task_ids_survive_text_edits() {
    let root = tempfile::tempdir().unwrap();
    write_task_md(
        root.path(),
        "# Now\n- [ ] Ship the fix <!-- id: ship-fix -->\n- [ ] Same text <!-- id: same-a -->\n- [ ] Same text <!-- id: same-b -->\n",
    );
    let engine = GraphEngine::open(":memory:").unwrap();
    let report = graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
    assert!(report.ambiguous_task_rows.is_empty());

    let node = engine.get_node("task:ship-fix").unwrap().unwrap();
    assert_eq!(
        node.name, "Ship the fix",
        "the id comment is not part of the name"
    );
    assert_eq!(node.properties["id_source"], "explicit");
    assert!(engine.get_node("task:same-a").unwrap().is_some());
    assert!(engine.get_node("task:same-b").unwrap().is_some());

    let mut owned = node.clone();
    owned
        .properties
        .as_object_mut()
        .unwrap()
        .insert("owner".into(), serde_json::json!("agent:theo"));
    engine.upsert_node(&owned).unwrap();

    write_task_md(
        root.path(),
        "# Later\n- [x] Ship the fix for scans <!-- id: ship-fix -->\n",
    );
    scan(root.path(), &engine);
    let edited = engine.get_node("task:ship-fix").unwrap().unwrap();
    assert_eq!(edited.name, "Ship the fix for scans");
    assert_eq!(edited.properties["done"], true);
    assert_eq!(edited.properties["owner"], "agent:theo");
    assert!(edited.properties.get("source_missing").is_none());

    // A repeated explicit id is ambiguous: reported, and the node untouched.
    write_task_md(
        root.path(),
        "# Later\n- [ ] One <!-- id: ship-fix -->\n- [ ] Two <!-- id: ship-fix -->\n",
    );
    let report = graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
    assert_eq!(report.ambiguous_task_rows.len(), 2);
    let held = engine.get_node("task:ship-fix").unwrap().unwrap();
    assert_eq!(held.name, "Ship the fix for scans");
    assert!(held.properties.get("source_missing").is_none());
}

/// Old positional ids (task:task-md-<n>) are linked to their successor when
/// exactly one row matches, reported when not, and never reused or deleted.
#[test]
fn test_legacy_positional_task_ids_are_mapped_or_reported_never_reassigned() {
    let root = tempfile::tempdir().unwrap();
    write_task_md(
        root.path(),
        "# Now\n- [ ] Ship the fix\n- [ ] Brand new row\n",
    );
    let engine = GraphEngine::open(":memory:").unwrap();
    let now = chrono::Utc::now();
    let legacy = |id: &str, name: &str| Node {
        id: id.into(),
        kind: NodeKind::Task,
        name: name.into(),
        properties: serde_json::json!({"section": "Now", "done": false, "owner": "agent:felix"}),
        file_path: Some("docs/task.md".into()),
        worktree: String::new(),
        created_at: now,
        updated_at: now,
        embedding: None,
        embedding_model: None,
        embedding_dims: None,
        embedding_updated: None,
        embedding_hash: None,
    };
    engine
        .upsert_node(&legacy("task:task-md-1", "Ship the fix"))
        .unwrap();
    engine
        .upsert_node(&legacy("task:task-md-2", "A row that was deleted"))
        .unwrap();

    let report = graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
    assert_eq!(report.legacy_task_ids_mapped, 1);
    assert_eq!(
        report.legacy_task_ids_unresolved,
        vec!["task:task-md-2 (no row in docs/task.md has this text)".to_string()]
    );

    let ship = task_id_named(&engine, "Ship the fix");
    assert_ne!(ship, "task:task-md-1", "the new id is not positional");
    let old = engine.get_node("task:task-md-1").unwrap().unwrap();
    assert_eq!(old.properties["superseded_by"], ship.as_str());
    assert_eq!(
        old.properties["owner"], "agent:felix",
        "old node kept as it was"
    );
    assert!(
        old.properties.get("source_missing").is_none(),
        "its row lives on under the new id"
    );
    let successor = engine.get_node(&ship).unwrap().unwrap();
    assert_eq!(
        successor.properties["legacy_ids"],
        serde_json::json!(["task:task-md-1"])
    );

    let orphan = engine.get_node("task:task-md-2").unwrap().unwrap();
    assert_eq!(
        orphan.name, "A row that was deleted",
        "never renamed onto another row"
    );
    assert_eq!(
        orphan.properties,
        serde_json::json!({"section": "Now", "done": false, "owner": "agent:felix"}),
        "an unresolved old id is reported only, never written"
    );
    assert_eq!(orphan.updated_at, now);

    // No scan ever writes a positional id again.
    scan(root.path(), &engine);
    let positional: Vec<_> = engine
        .query_nodes(Some(NodeKind::Task), None)
        .unwrap()
        .into_iter()
        .filter(|n| {
            n.id.strip_prefix("task:task-md-")
                .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit()))
        })
        .collect();
    assert_eq!(positional.len(), 2, "only the two old nodes, untouched");
}

/// When two files claim one id, the first in sorted order keeps it and the
/// other is reported, so the id never flips between sources from scan to scan.
#[test]
fn test_two_files_claiming_one_id_are_reported_not_flipped() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("docs")).unwrap();
    for name in ["a-first", "b-second"] {
        std::fs::write(
            root.path().join(format!("docs/{name}.md")),
            format!(
                "---\ntitle: {name}\ndoc_type: proposal\nproposal_id: shared-id\n---\n# {name}\n"
            ),
        )
        .unwrap();
    }
    let engine = GraphEngine::open(":memory:").unwrap();
    for _ in 0..2 {
        let report = graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
        assert_eq!(
            report.id_collisions,
            vec![
                "doc:shared-id (docs/b-second.md: an earlier source in this scan claimed it)"
                    .to_string()
            ]
        );
        let node = engine.get_node("doc:shared-id").unwrap().unwrap();
        assert_eq!(node.name, "a-first");
        assert_eq!(node.file_path.as_deref(), Some("docs/a-first.md"));
    }
}

/// A node stays bound to the file it was first scanned from. Adding a file
/// that sorts earlier and claims the same id can not take the record over.
#[test]
fn test_new_file_can_not_take_over_an_existing_record() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("docs")).unwrap();
    let write = |name: &str| {
        std::fs::write(
            root.path().join(format!("docs/{name}.md")),
            format!(
                "---\ntitle: {name}\ndoc_type: proposal\nproposal_id: shared-id\n---\n# {name}\n"
            ),
        )
        .unwrap();
    };
    write("b-original");
    let engine = GraphEngine::open(":memory:").unwrap();
    scan(root.path(), &engine);

    write("a-newcomer");
    for _ in 0..2 {
        let report = graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
        assert_eq!(
            report.id_collisions,
            vec!["doc:shared-id (docs/a-newcomer.md: bound to docs/b-original.md)".to_string()]
        );
        let node = engine.get_node("doc:shared-id").unwrap().unwrap();
        assert_eq!(node.name, "b-original");
        assert_eq!(node.file_path.as_deref(), Some("docs/b-original.md"));
        assert!(node.properties.get("source_missing").is_none());
    }
}

/// A field changed in the graph is kept even when the file changes later,
/// and the difference is reported. A field nobody edited follows the file.
#[test]
fn test_graph_edited_field_is_kept_and_reported_unedited_field_follows_file() {
    let root = ledger_fixture();
    let write = |status: &str, domain: &str| {
        std::fs::write(
            root.path().join("docs/beta-task.md"),
            format!(
                "---\ntitle: beta-task\ndoc_type: task\nstatus: {status}\ndomain: {domain}\n---\n# beta-task\n"
            ),
        )
        .unwrap();
    };
    write("open", "graph");
    let engine = GraphEngine::open(":memory:").unwrap();
    scan(root.path(), &engine);

    let mut task = engine.get_node("task:beta-task").unwrap().unwrap();
    task.properties
        .as_object_mut()
        .unwrap()
        .insert("status".into(), serde_json::json!("blocked"));
    engine.upsert_node(&task).unwrap();

    write("accepted", "graph-engine");
    let report = graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
    let node = engine.get_node("task:beta-task").unwrap().unwrap();
    assert_eq!(node.properties["status"], "blocked", "graph edit kept");
    assert!(report
        .field_conflicts
        .contains(&"task:beta-task.status".to_string()));
    assert_eq!(
        node.properties["domain"], "graph-engine",
        "a field nobody edited follows the file"
    );

    // Once someone sets the stored value to match the file, the scan owns it
    // again and later file changes apply.
    let mut aligned = node.clone();
    aligned
        .properties
        .as_object_mut()
        .unwrap()
        .insert("status".into(), serde_json::json!("accepted"));
    engine.upsert_node(&aligned).unwrap();
    scan(root.path(), &engine);
    write("done", "graph-engine");
    let report = graph_intelligence::scanner::docs::scan_docs(root.path(), &engine).unwrap();
    assert!(report.field_conflicts.is_empty());
    let node = engine.get_node("task:beta-task").unwrap().unwrap();
    assert_eq!(node.properties["status"], "done");
}

/// An authored link that happens to match a frontmatter reference is not
/// claimed by the scanner, so removing the frontmatter line does not erase it.
/// Authored links between two reference docs survive too.
#[test]
fn test_scan_never_erases_or_claims_authored_links() {
    let root = ledger_fixture();
    std::fs::write(
        root.path().join("docs/other-note.md"),
        "---\ntitle: Other note\ndoc_type: reference\n---\n# Other\n",
    )
    .unwrap();
    let engine = GraphEngine::open(":memory:").unwrap();
    scan(root.path(), &engine);

    // Same source, target and relation as the frontmatter edge, written by an agent.
    let refs = engine.get_edges_from("task:alpha-task").unwrap();
    let scanner_edge = refs
        .iter()
        .find(|e| e.target_id == "doc:reference-note" && e.relation == EdgeRelation::References)
        .expect("scanner edge from frontmatter")
        .clone();
    engine
        .upsert_edge(&Edge {
            properties: serde_json::json!({"note": "agent confirmed this link"}),
            ..scanner_edge
        })
        .unwrap();
    // An agent link between two reference docs.
    engine
        .upsert_edge(&Edge {
            source_id: "doc:reference-note".into(),
            target_id: "doc:other-note".into(),
            relation: EdgeRelation::References,
            properties: serde_json::json!({}),
            worktree: String::new(),
        })
        .unwrap();

    // The scanner sees the same reference again and must not take it over.
    scan(root.path(), &engine);
    // Then the frontmatter line goes away.
    write_task_doc(root.path(), "alpha-task", "open", None);
    scan(root.path(), &engine);

    let edges = engine.get_edges_from("task:alpha-task").unwrap();
    let kept = edges
        .iter()
        .find(|e| e.target_id == "doc:reference-note" && e.relation == EdgeRelation::References)
        .expect("authored link survives losing its frontmatter twin");
    assert_eq!(kept.properties["note"], "agent confirmed this link");
    assert!(kept.properties.get("origin").is_none());
    assert!(
        engine
            .get_edges_from("doc:reference-note")
            .unwrap()
            .iter()
            .any(|e| e.target_id == "doc:other-note"),
        "authored link between two reference docs survives a rescan"
    );
}
