//! Uses a real `ssh-keygen` and an `ecdsa-sha2-nistp256` key, the same key
//! type the iPhone's Secure Enclave key is enrolled as. Skips (with a note)
//! where `ssh-keygen` is not installed.

use super::*;
use serde_json::json;

const SUBJECT: &str = "0123456789abcdef0123456789abcdef";
const CLIENT: &str = "philotic_ios_v1";
const NOW: u64 = 1_797_900_000;

fn clock() -> u64 {
    NOW
}

fn have_ssh_keygen() -> bool {
    Command::new("ssh-keygen")
        .arg("-?")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

struct Fixture {
    dir: tempfile::TempDir,
    provider: BuildApprovalProvider,
}

fn fixture() -> Option<Fixture> {
    if !have_ssh_keygen() {
        eprintln!("skipping: ssh-keygen not installed");
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    let incoming = dir.path().join("incoming");
    std::fs::create_dir(&incoming).unwrap();
    std::fs::write(incoming.join("aiua-60fc8ceb"), vec![7u8; 4096]).unwrap();
    std::fs::write(incoming.join("old.approval"), b"ignored").unwrap();
    let key = dir.path().join("phone");
    let ok = Command::new("ssh-keygen")
        .args([
            "-q", "-t", "ecdsa", "-b", "256", "-N", "", "-C", "phone", "-f",
        ])
        .arg(&key)
        .stdin(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let public = std::fs::read_to_string(key.with_extension("pub")).unwrap();
    let mut parts = public.split_whitespace();
    let line = format!(
        "{PRINCIPAL} namespaces=\"{NAMESPACE}\" {} {}\n",
        parts.next().unwrap(),
        parts.next().unwrap()
    );
    std::fs::write(dir.path().join("signers"), line).unwrap();
    std::fs::write(
        dir.path().join("approvers.json"),
        json!({"approvers": [{"subject_ref": SUBJECT, "client_id": CLIENT}]}).to_string(),
    )
    .unwrap();
    let cfg = BuildApprovalConfig {
        incoming,
        signers: dir.path().join("signers"),
        host: "vps-beacon".into(),
        approvers: dir.path().join("approvers.json"),
        db: dir.path().join("approvals.db"),
        ssh_keygen: "ssh-keygen".into(),
    };
    Some(Fixture {
        provider: BuildApprovalProvider::new(cfg).with_clock(clock),
        dir,
    })
}

fn trust(scope: &str) -> Value {
    json!({"scheme": "oauth_resource", "issuer": "https://jaredlikes.com",
        "resource": "https://mcp.jaredlikes.com/intelligraph/mcp", "scope": scope,
        "client_id": CLIENT, "subject_ref": SUBJECT, "expires_at": NOW + 60})
}

fn call(tool: &str, arguments: Value, trust: Option<Value>) -> DatasourceTask {
    let mut payload = json!({"action": "execute_tool", "tool_name": tool, "arguments": arguments});
    if let Some(trust) = trust {
        payload["trust"] = trust;
    }
    DatasourceTask::from_value(&payload).unwrap()
}

fn list(f: &Fixture) -> Value {
    f.provider
        .answer(&call(LIST_TOOL, json!({}), Some(trust(BUILD_SCOPE))))
        .unwrap()
}

/// Payload lines for the first listed build, with optional overrides.
fn payload(build: &Value, overrides: &[(&str, String)]) -> String {
    let mut fields = vec![
        ("host", "vps-beacon".to_owned()),
        ("name", build["name"].as_str().unwrap().to_owned()),
        ("sha256", build["sha256"].as_str().unwrap().to_owned()),
        ("size", build["size"].to_string()),
        ("uploader", build["uploader"].as_str().unwrap().to_owned()),
        ("nonce", build["nonce"].as_str().unwrap().to_owned()),
        ("issued", NOW.to_string()),
        ("expires", (NOW + 600).to_string()),
    ];
    for (key, value) in overrides {
        fields.iter_mut().find(|(k, _)| k == key).unwrap().1 = value.clone();
    }
    let mut text = format!("{PAYLOAD_VERSION}\n");
    for (key, value) in fields {
        text.push_str(&format!("{key}={value}\n"));
    }
    text
}

fn sign(f: &Fixture, payload: &str, namespace: &str) -> String {
    let file = f.dir.path().join("payload");
    std::fs::write(&file, payload).unwrap();
    let ok = Command::new("ssh-keygen")
        .args(["-q", "-Y", "sign", "-n", namespace, "-f"])
        .arg(f.dir.path().join("phone"))
        .arg(&file)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let sig = std::fs::read_to_string(file.with_extension("sig")).unwrap();
    std::fs::remove_file(file.with_extension("sig")).unwrap();
    format!("{BEGIN}\n{payload}{sig}{END}\n")
}

fn submit(f: &Fixture, bundle: &str) -> Value {
    f.provider
        .answer(&call(
            SUBMIT_TOOL,
            json!({"approval": bundle}),
            Some(trust(BUILD_SCOPE)),
        ))
        .unwrap()
}

#[test]
fn descriptors_are_valid_advertisements() {
    philotic_client::RunnerToolAdvertisement {
        protocol_version: 1,
        revision: 1,
        tools: vec![list_descriptor(), submit_descriptor()],
    }
    .validate()
    .unwrap();
    assert!(list_descriptor().validate_arguments(&json!({})).is_ok());
    assert!(
        list_descriptor()
            .validate_arguments(&json!({"x": 1}))
            .is_err()
    );
    assert!(
        submit_descriptor()
            .validate_arguments(&json!({"approval": "x"}))
            .is_ok()
    );
    assert!(
        submit_descriptor()
            .validate_arguments(&json!({"approval": ""}))
            .is_err()
    );
    assert!(!submit_descriptor().read_only);
}

#[test]
fn lists_builds_with_host_computed_hash_and_stable_nonce() {
    let Some(f) = fixture() else { return };
    let first = list(&f);
    assert_eq!(first["host"], "vps-beacon");
    let builds = first["builds"].as_array().unwrap();
    assert_eq!(builds.len(), 1, "approval files are not builds: {first}");
    let build = &builds[0];
    assert_eq!(build["name"], "aiua-60fc8ceb");
    assert_eq!(build["size"], 4096);
    assert_eq!(build["status"], "pending");
    let expected: String = Sha256::digest(vec![7u8; 4096])
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(build["sha256"], expected);
    assert_eq!(
        list(&f)["builds"][0]["nonce"],
        build["nonce"],
        "nonce is stable"
    );
}

#[test]
fn good_approval_is_recorded_handed_over_and_single_use() {
    let Some(f) = fixture() else { return };
    let build = list(&f)["builds"][0].clone();
    let bundle = sign(&f, &payload(&build, &[]), NAMESPACE);
    let answer = submit(&f, &bundle);
    assert_eq!(answer["status"], "approved", "{answer}");
    let handed =
        std::fs::read_to_string(f.dir.path().join("incoming/aiua-60fc8ceb.approval")).unwrap();
    assert_eq!(handed, bundle);
    assert_eq!(list(&f)["builds"][0]["status"], "approved");
    assert_eq!(
        submit(&f, &bundle)["reason"],
        "that request was already approved"
    );
}

#[test]
fn refuses_what_the_root_verifier_refuses() {
    let Some(f) = fixture() else { return };
    let build = list(&f)["builds"][0].clone();
    let cases: Vec<(String, &str)> = vec![
        (
            sign(&f, &payload(&build, &[]), "philotic-owner-approval"),
            "signature does not verify against an enrolled approver key",
        ),
        (
            sign(
                &f,
                &payload(&build, &[("host", "mbp-jane".into())]),
                NAMESPACE,
            ),
            "approval is for another host",
        ),
        (
            sign(
                &f,
                &payload(&build, &[("nonce", "0".repeat(32))]),
                NAMESPACE,
            ),
            "no pending request with that name and nonce",
        ),
        (
            sign(
                &f,
                &payload(&build, &[("sha256", "a".repeat(64))]),
                NAMESPACE,
            ),
            "approval does not match the requested build",
        ),
        (
            sign(
                &f,
                &payload(
                    &build,
                    &[
                        ("issued", (NOW - 700).to_string()),
                        ("expires", (NOW - 100).to_string()),
                    ],
                ),
                NAMESPACE,
            ),
            "approval expired",
        ),
        (
            sign(
                &f,
                &payload(&build, &[("expires", (NOW + 3600).to_string())]),
                NAMESPACE,
            ),
            "approval window is too long",
        ),
        (
            sign(
                &f,
                &payload(
                    &build,
                    &[
                        ("issued", (NOW + 600).to_string()),
                        ("expires", (NOW + 900).to_string()),
                    ],
                ),
                NAMESPACE,
            ),
            "approval was issued in the future",
        ),
        (
            sign(
                &f,
                &payload(&build, &[("uploader", "de;ploy".into())]),
                NAMESPACE,
            ),
            "bad characters",
        ),
        ("garbage".into(), "approval block is malformed"),
    ];
    for (bundle, reason) in cases {
        let answer = submit(&f, &bundle);
        assert_eq!(answer["error"], "refused");
        assert_eq!(answer["reason"], reason, "{bundle}");
    }
    // An edited payload under a valid signature.
    let bundle = sign(&f, &payload(&build, &[]), NAMESPACE)
        .replace(&format!("issued={NOW}"), &format!("issued={}", NOW - 1));
    assert_eq!(
        submit(&f, &bundle)["reason"],
        "signature does not verify against an enrolled approver key"
    );
    // The build changed on disk after it was listed.
    std::fs::write(f.dir.path().join("incoming/aiua-60fc8ceb"), vec![8u8; 4096]).unwrap();
    let bundle = sign(&f, &payload(&build, &[]), NAMESPACE);
    assert_eq!(
        submit(&f, &bundle)["reason"],
        "build hash does not match the approval"
    );
    assert!(
        !f.dir
            .path()
            .join("incoming/aiua-60fc8ceb.approval")
            .exists()
    );
}

#[test]
fn crlf_and_indented_paste_still_verifies() {
    let Some(f) = fixture() else { return };
    let build = list(&f)["builds"][0].clone();
    let bundle = sign(&f, &payload(&build, &[]), NAMESPACE);
    let pasted: String = bundle.lines().map(|l| format!("  {l}\r\n")).collect();
    assert_eq!(submit(&f, &pasted)["status"], "approved");
}

#[test]
fn callers_need_the_scope_and_the_allowlist() {
    let Some(f) = fixture() else { return };
    let refused = |task: DatasourceTask| f.provider.answer(&task).unwrap()["error"].clone();
    assert_eq!(refused(call(LIST_TOOL, json!({}), None)), "not_allowed");
    assert_eq!(
        refused(call(LIST_TOOL, json!({}), Some(trust("ig:task.read")))),
        "not_allowed"
    );
    let mut stranger = trust(BUILD_SCOPE);
    stranger["subject_ref"] = json!("f".repeat(32));
    assert_eq!(
        refused(call(LIST_TOOL, json!({}), Some(stranger))),
        "not_allowed"
    );
    let mut expired = trust(BUILD_SCOPE);
    expired["expires_at"] = json!(NOW);
    assert_eq!(
        refused(call(SUBMIT_TOOL, json!({"approval": "x"}), Some(expired))),
        "not_allowed"
    );
    std::fs::write(f.dir.path().join("approvers.json"), "{}").unwrap();
    assert_eq!(
        refused(call(LIST_TOOL, json!({}), Some(trust(BUILD_SCOPE)))),
        "not_allowed"
    );
}

#[test]
fn bad_arguments_are_contract_errors() {
    let Some(f) = fixture() else { return };
    let err = f
        .provider
        .answer(&call(
            SUBMIT_TOOL,
            json!({"approval": "x", "extra": 1}),
            Some(trust(BUILD_SCOPE)),
        ))
        .unwrap_err();
    assert!(err.to_string().contains(CONTRACT_ERROR_MARKER));
    let err = f
        .provider
        .answer(&call(LIST_TOOL, json!({"x": 1}), Some(trust(BUILD_SCOPE))))
        .unwrap_err();
    assert!(err.to_string().contains(CONTRACT_ERROR_MARKER));
}
