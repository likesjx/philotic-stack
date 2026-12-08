#!/usr/bin/env python3
"""Hermetic tests for scripts/claude_graph_runner.py.

A stub graph REST server, a throwaway git origin, and a fake `claude` binary
stand in for the real Mac setup, so these run anywhere (and in CI):

    python3 -m unittest discover -s scripts/tests -p test_claude_graph_runner.py -v
"""

from __future__ import annotations

import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote, urlparse, parse_qs

ROOT = Path(__file__).resolve().parents[2]
RUNNER = ROOT / "scripts" / "claude_graph_runner.py"


def load_runner():
    spec = importlib.util.spec_from_file_location("claude_graph_runner", RUNNER)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = mod
    spec.loader.exec_module(mod)
    return mod


class StubGraph:
    def __init__(self):
        self.nodes: dict[str, dict] = {}
        self.edges: list[dict] = []
        self.posts: list[tuple[str, dict]] = []
        self.rev = 0
        # test hooks: move a node's revision the next time it is read on its
        # own (the runner's re-read), or refuse the next fenced update
        self.bump_on_get: set[str] = set()
        self.conflict_next_update = False

    def tick(self) -> str:
        self.rev += 1
        return f"2026-12-08T00:00:{self.rev:02d}.000000Z"

    def add(self, node_id, kind, **props):
        self.nodes[node_id] = {"id": node_id, "kind": kind, "name": node_id, "properties": props,
                               "updated_at": "2026-11-21T00:00:00Z"}

    def handler(self):
        graph = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def _send(self, obj, code=200):
                body = json.dumps(obj).encode()
                self.send_response(code)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                u = urlparse(self.path)
                parts = [unquote(p) for p in u.path.split("/") if p]
                if parts == ["api", "status"]:
                    return self._send({"node_count": len(graph.nodes)})
                if parts == ["api", "nodes"]:
                    kind = parse_qs(u.query).get("kind", [None])[0]
                    return self._send([n for n in graph.nodes.values() if kind in (None, n["kind"])])
                if len(parts) == 3 and parts[:2] == ["api", "nodes"]:
                    n = graph.nodes.get(parts[2])
                    if n and parts[2] in graph.bump_on_get:
                        graph.bump_on_get.discard(parts[2])
                        n["properties"]["note"] = "edited by someone else"
                        n["updated_at"] = graph.tick()
                    return self._send({"node": n, "edges": {}} if n else {"error": "nf"}, 200 if n else 404)
                if len(parts) == 4 and parts[3] == "edges":
                    nid = parts[2]
                    return self._send({"incoming": [e for e in graph.edges if e["target_id"] == nid],
                                       "outgoing": [e for e in graph.edges if e["source_id"] == nid]})
                self._send({"error": "nf"}, 404)

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])) or b"{}")
                parts = [unquote(p) for p in urlparse(self.path).path.split("/") if p]
                graph.posts.append(("/".join(parts), body))
                if len(parts) == 4 and parts[3] == "update":
                    node = graph.nodes[parts[2]]
                    fence = body.get("expected_updated_at")
                    if fence is not None and (graph.conflict_next_update or fence != node["updated_at"]):
                        graph.conflict_next_update = False
                        return self._send({"error": "revision conflict"}, 409)
                    node["properties"].update(body["properties"])
                    node["updated_at"] = graph.tick()
                elif parts == ["api", "session", "start"]:
                    graph.add(body["session_id"], "session", status="active", task_id=body.get("task_id"))
                elif parts == ["api", "session", "close"]:
                    graph.nodes[body["session_id"]]["properties"]["status"] = "completed"
                self._send({"ok": True})

        return H


FAKE_CLAUDE = """#!/usr/bin/env bash
set -e
echo "$CLAUDE_GRAPH_RUNNER $IG_SESSION_ID $IG_TASK_ID" > runner-env.txt
echo "work" > work.txt
git add work.txt runner-env.txt
git commit -qm "feat: do the task"
cat <<'JSON'
{"type": "result", "result": "Done.\\n```json\\n{\\"outcome\\": \\"done\\", \\"summary\\": \\"added work.txt\\", \\"blocker\\": \\"\\"}\\n```", "total_cost_usd": 0.12, "num_turns": 3, "session_id": "cc-1"}
JSON
"""


class RunnerUnitTest(unittest.TestCase):
    def setUp(self):
        self.r = load_runner()

    def task(self, **props):
        base = {"owner": "claude-local", "status": "open", "autorun": True, "acceptance_cmd": "just test",
                "description": "Do the thing."}
        base.update(props)
        return {"id": "task:t", "properties": base}

    def test_eligible_task(self):
        self.assertTrue(self.r.evaluate(self.task(), set(), []).eligible)

    def test_owner_by_stable_agent_id(self):
        # Owners point at stable agent ids; claude-local is Rowan's runner alias.
        self.assertTrue(self.r.evaluate(self.task(owner="agent:rowan"), set(), []).eligible)
        self.assertFalse(self.r.evaluate(self.task(owner="agent:theo"), set(), []).eligible)

    def test_gates(self):
        cases = {
            "owner": self.task(owner="codex"),
            "status": self.task(status="in_progress"),
            "autorun": self.task(autorun="yes"),
            "acceptance_cmd": self.task(acceptance_cmd=None),
        }
        for why, t in cases.items():
            with self.subTest(why):
                c = self.r.evaluate(t, set(), [])
                self.assertFalse(c.eligible)
                self.assertIn(why, " ".join(c.reasons))

    def test_task_without_text_is_skipped(self):
        # The Dec 8 pilot claimed a task with no body and the worker could only block.
        for empty in ({"description": None}, {"description": "  "}, {"description": None, "source": "Priti"}):
            with self.subTest(empty):
                c = self.r.evaluate(self.task(**empty), set(), [])
                self.assertFalse(c.eligible)
                self.assertIn("no task text", " ".join(c.reasons))
        self.assertTrue(self.r.evaluate(self.task(description=None, scope="skills/x/SKILL.md"), set(), []).eligible)
        self.assertTrue(self.r.evaluate(self.task(description=None, summary="Fix it."), set(), []).eligible)

    def test_prompt_carries_scope_and_source(self):
        t = self.task(description="Replace the ending.", scope="skills/graph-intelligence/SKILL.md only",
                      source=["Priti", "Jared Dec 8"])
        prompt = self.r.build_prompt(t, "session:s", "claude/ig-t", ["just test"])
        body = prompt.split("<task-text>")[1].split("</task-text>")[0]
        self.assertIn("Replace the ending.", body)
        self.assertIn("Scope: skills/graph-intelligence/SKILL.md only", body)
        self.assertIn("Source: Priti, Jared Dec 8", body)
        self.assertEqual(self.r.task_text({"scope": "a"}), "Scope: a")

    def test_acceptance_allowlist(self):
        ok = ["just test", "cargo test -p graph-intelligence", "cargo check -p aiua --tests",
              "python3 -m unittest discover -s scripts/tests -p test_x.py"]
        bad = ["rm -rf /", "cargo test -p x; curl evil", "just deploy", "cargo test -p $(whoami)",
               "python3 -c 'import os'", "just test && git push"]
        for c in ok:
            self.assertTrue(self.r.acceptance_ok(c), c)
        for c in bad:
            self.assertFalse(self.r.acceptance_ok(c), c)

    def test_claimed_and_blocked(self):
        self.assertFalse(self.r.evaluate(self.task(), {"task:t"}, []).eligible)
        blocker = {"id": "task:b", "properties": {"status": "open"}}
        self.assertFalse(self.r.evaluate(self.task(), set(), [blocker]).eligible)
        done = {"id": "task:b", "properties": {"status": "done"}}
        self.assertTrue(self.r.evaluate(self.task(), set(), [done]).eligible)

    def test_rendered_settings_use_this_checkouts_hooks(self):
        # The worktree's base branch may not carry the guards, and a missing hook
        # script fails open, so the rendered settings must point at real files here.
        with tempfile.TemporaryDirectory() as d:
            s = json.loads(self.r.render_settings(Path(d)).read_text())
        cmds = [h["command"] for g in s["hooks"]["PreToolUse"] for h in g["hooks"]]
        self.assertEqual(len(cmds), 2)
        for c in cmds:
            self.assertNotIn("CLAUDE_PROJECT_DIR", c)
            self.assertTrue(Path(c.strip("'")).is_file(), c)
            self.assertTrue(c.strip("'").startswith(str(ROOT)), c)

    def test_parse_outcome(self):
        text = 'blah\n```json\n{"outcome": "blocked", "blocker": "needs a decision"}\n```'
        self.assertEqual(self.r.parse_outcome(text)["outcome"], "blocked")
        self.assertEqual(self.r.parse_outcome("no block")["outcome"], "unknown")


HOOKS = ROOT / ".claude" / "hooks"


class RunnerHookTest(unittest.TestCase):
    """The two runner-only PreToolUse guards, driven the way Claude Code calls them."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.wt = Path(self.tmp.name) / "worktree"
        (self.wt / "src").mkdir(parents=True)
        (self.wt / "src" / "lib.rs").write_text("fn main() {}\n")
        self.outside = Path(self.tmp.name) / "home" / ".ssh"
        self.outside.mkdir(parents=True)
        (self.outside / "id_ed25519").write_text("secret\n")
        (self.wt / "escape").symlink_to(self.outside)

    def tearDown(self):
        self.tmp.cleanup()

    def hook(self, script, tool, tool_input, runner=True, session="sess-1"):
        env = {k: v for k, v in os.environ.items() if k != "CLAUDE_GRAPH_RUNNER"}
        env.update(CLAUDE_PROJECT_DIR=str(self.wt), IG_SESSION_ID=session)
        if runner:
            env["CLAUDE_GRAPH_RUNNER"] = "1"
        payload = json.dumps({"tool_name": tool, "tool_input": tool_input, "cwd": str(self.wt)})
        r = subprocess.run(["bash", str(HOOKS / script)], input=payload, text=True,
                           capture_output=True, env=env, timeout=30)
        return r.returncode

    def paths(self, tool, tool_input, **kw):
        return self.hook("guard-runner-paths.sh", tool, tool_input, **kw)

    def test_file_tools_stay_in_worktree(self):
        allowed = [("Read", {"file_path": str(self.wt / "src" / "lib.rs")}),
                   ("Read", {"file_path": "src/lib.rs"}),
                   ("Grep", {"pattern": "fn main", "path": "src"}),
                   ("Grep", {"pattern": "/etc/passwd"}),
                   ("Glob", {"pattern": "src/**/*.rs"})]
        blocked = [("Read", {"file_path": str(self.outside / "id_ed25519")}),
                   ("Read", {"file_path": "~/.ssh/id_ed25519"}),
                   ("Read", {"file_path": "../home/.ssh/id_ed25519"}),
                   ("Read", {"file_path": "escape/id_ed25519"}),
                   ("Grep", {"pattern": "BEGIN", "path": str(self.outside)}),
                   ("Grep", {"pattern": "x", "glob": "../**"}),
                   ("Glob", {"pattern": "/etc/*"}),
                   ("Glob", {"pattern": "*", "path": "~/.aws"})]
        for tool, args in allowed:
            with self.subTest(allow=(tool, args)):
                self.assertEqual(self.paths(tool, args), 0)
        for tool, args in blocked:
            with self.subTest(block=(tool, args)):
                self.assertEqual(self.paths(tool, args), 2)

    def test_bash_arguments_stay_in_worktree(self):
        allowed = ["cargo test -p graph-intelligence", "just test-suite",
                   "python3 -m unittest discover -s scripts/tests",
                   "git diff --stat", "git log -1 --format=%s", "git add src/lib.rs",
                   "git commit -m 'fix: tighten the parser'", "cargo check -p aiua 2>/dev/null"]
        blocked = ["head -5 ~/.ssh/id_ed25519", f"tail {self.outside}/id_ed25519",
                   "git diff --no-index /etc/hosts /dev/null",
                   "git diff --stat --no-index a b", "git log --output=/tmp/x",
                   "git -C /tmp status", "git -c core.pager=sh log", "git show --git-dir=/x",
                   "cargo test --manifest-path ../other/Cargo.toml",
                   "python3 -m unittest discover -s escape", "cat $HOME/.ssh/id_ed25519",
                   "git log `whoami`", "git commit -m 'unbalanced"]
        for cmd in allowed:
            with self.subTest(allow=cmd):
                self.assertEqual(self.paths("Bash", {"command": cmd}), 0)
        for cmd in blocked:
            with self.subTest(block=cmd):
                self.assertEqual(self.paths("Bash", {"command": cmd}), 2)

    def test_guards_fail_closed_and_are_noops_outside_runner(self):
        for script in ("guard-runner-paths.sh", "guard-graph-writes.sh"):
            env = dict(os.environ, CLAUDE_GRAPH_RUNNER="1", CLAUDE_PROJECT_DIR=str(self.wt))
            r = subprocess.run(["bash", str(HOOKS / script)], input="not json", text=True,
                               capture_output=True, env=env, timeout=30)
            self.assertEqual(r.returncode, 2, script)
        self.assertEqual(self.paths("Read", {"file_path": "~/.ssh/id_ed25519"}, runner=False), 0)

    def test_graph_writes_guard(self):
        g = "guard-graph-writes.sh"
        self.assertEqual(self.hook(g, "mcp__intel-graph__graph_node", {"id": "x"}), 0)
        self.assertEqual(self.hook(g, "mcp__intel-graph__session_activity", {"session_id": "sess-1"}), 0)
        self.assertEqual(self.hook(g, "mcp__intel-graph__session_activity", {"session_id": "other"}), 2)
        self.assertEqual(self.hook(g, "mcp__intel-graph__graph_update_node", {"id": "x"}), 2)
        self.assertEqual(self.hook(g, "mcp__intel-graph__graph_decide", {}), 2)

    def test_runner_settings_wire_both_guards(self):
        s = json.loads((ROOT / ".claude" / "runner" / "settings.json").read_text())
        wired = {h["matcher"]: h["hooks"][0]["command"] for h in s["hooks"]["PreToolUse"]}
        self.assertIn("guard-graph-writes.sh", wired["mcp__intel-graph__.*"])
        self.assertIn("guard-runner-paths.sh", wired["Read|Grep|Glob|Bash"])
        allow, deny = s["permissions"]["allow"], s["permissions"]["deny"]
        self.assertNotIn("Read", allow)
        self.assertIn("Read(./**)", allow)
        self.assertIn("Bash(just test-suite)", allow)
        for reader in ("cat", "head", "tail", "less"):
            self.assertIn(f"Bash({reader}:*)", deny)
            self.assertFalse(any(a.startswith(f"Bash({reader}") for a in allow), reader)


class RunnerEndToEndTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        t = Path(self.tmp.name)
        self.graph = StubGraph()
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), self.graph.handler())
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

        self.env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid",
                        GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.invalid")
        origin, repo = t / "origin.git", t / "repo"
        subprocess.run(["git", "init", "-q", "--bare", "-b", "develop", str(origin)], check=True)
        subprocess.run(["git", "clone", "-q", str(origin), str(repo)], check=True, env=self.env,
                       capture_output=True)
        for sub in ("runner", "hooks"):
            shutil.copytree(ROOT / ".claude" / sub, repo / ".claude" / sub)
        (repo / "tests").mkdir()
        (repo / "tests" / "test_ok.py").write_text(
            "import unittest, pathlib\n"
            "class T(unittest.TestCase):\n"
            "    def test_work(self):\n"
            "        self.assertTrue(pathlib.Path('work.txt').exists())\n")
        for cmd in (["git", "checkout", "-q", "-b", "develop"], ["git", "add", "."],
                    ["git", "commit", "-qm", "init"], ["git", "push", "-q", "origin", "develop"]):
            subprocess.run(cmd, cwd=repo, check=True, env=self.env, capture_output=True)

        bindir = t / "bin"
        bindir.mkdir()
        fake = bindir / "claude"
        fake.write_text(FAKE_CLAUDE)
        fake.chmod(0o755)
        enable = t / "enabled"
        enable.touch()
        self.origin, self.repo, self.state, self.enable = origin, repo, t / "state", enable
        self.env.update({
            "IG_GRAPH_URL": f"http://127.0.0.1:{self.server.server_port}",
            "IG_RUNNER_CLAUDE_BIN": str(fake),
            "IG_RUNNER_STATE_DIR": str(self.state),
            "IG_RUNNER_ENABLE_FILE": str(enable),
            "PHILOTIC_REPO": str(repo),
        })
        self.graph.add("task:demo", "task", owner="claude-local", status="open", autorun=True,
                       acceptance_cmd="python3 -m unittest discover -s tests", proposal_id="proposal:p",
                       description="Add work.txt.")
        self.graph.add("task:other", "task", owner="codex", status="open", autorun=True,
                       acceptance_cmd="just test", description="Not ours.")

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.tmp.cleanup()

    def run_runner(self, *args):
        return subprocess.run([sys.executable, str(RUNNER), *args], cwd=self.repo, env=self.env,
                              text=True, capture_output=True, timeout=120)

    def test_list_claims_nothing(self):
        r = self.run_runner("list")
        self.assertIn("would claim task:demo", r.stdout)
        self.assertEqual(self.graph.posts, [])

    def test_disabled_switch(self):
        self.enable.unlink()
        r = self.run_runner("once")
        self.assertIn("runner disabled", r.stdout)
        self.assertEqual(self.graph.posts, [])

    def test_once_happy_path(self):
        r = self.run_runner("once")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        p = self.graph.nodes["task:demo"]["properties"]
        self.assertEqual(p["status"], "in_review", p.get("blocker"))
        rc = p["receipt"]
        self.assertEqual(rc["branch"], "claude/ig-demo")
        self.assertEqual(rc["commits"], 1)
        self.assertEqual([a["exit_code"] for a in rc["acceptance"]], [0])
        self.assertEqual(rc["claude_outcome"]["outcome"], "done")
        # reservation is fenced on the selected revision, and worker start is
        # recorded separately and after the claim
        claim = next(b for path, b in self.graph.posts
                     if path == "api/nodes/task:demo/update" and b["properties"].get("status") == "in_progress")
        self.assertEqual(claim["expected_updated_at"], "2026-11-21T00:00:00Z")
        self.assertEqual(p["reserved_revision"], "2026-11-21T00:00:00Z")
        self.assertTrue(rc["worker_started"])
        self.assertLessEqual(p["claimed_at"], p["worker_started_at"])
        self.assertIn("worker_started_at", p)

        paths = [path for path, _ in self.graph.posts]
        self.assertIn("api/session/start", paths)
        self.assertIn("api/test-run", paths)
        self.assertIn("api/decide", paths)
        self.assertEqual(paths[-1], "api/session/close")
        for path, body in self.graph.posts:
            if "agent" in body:
                self.assertEqual(body["agent"], "claude-local", path)

        # the session saw its runner identity, and nothing reached the origin
        wt = Path(rc["worktree"])
        # worker commits carry the runner's git identity, not the operator's (here "t")
        author = subprocess.run(["git", "log", "-1", "--format=%an <%ae>|%cn <%ce>"], cwd=wt, text=True,
                                capture_output=True).stdout.strip()
        ident = "claude-local graph runner <claude-local@graph-runner.invalid>"
        self.assertEqual(author, f"{ident}|{ident}")
        self.assertEqual(rc["git_author"], ident)
        env_line = (wt / "runner-env.txt").read_text().split()
        self.assertEqual(env_line[0], "1")
        self.assertEqual(env_line[2], "task:demo")
        heads = subprocess.run(["git", "ls-remote", "--heads", str(self.origin)], text=True,
                               capture_output=True).stdout
        self.assertNotIn("claude/ig-demo", heads)
        self.assertNotEqual(self.graph.nodes["task:other"]["properties"]["status"], "in_progress")

    def test_failing_acceptance_blocks(self):
        self.graph.nodes["task:demo"]["properties"]["acceptance_cmd"] = \
            "python3 -m unittest discover -s tests -p nothing_matches.py"
        # unittest exits 5 when no tests ran, so this acceptance fails
        r = self.run_runner("once")
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        p = self.graph.nodes["task:demo"]["properties"]
        self.assertEqual(p["status"], "blocked")
        self.assertIn("acceptance commands failed", p["blocker"])

    def claude_ran(self) -> bool:
        return any((d / "claude.json").exists() for d in self.state.iterdir() if d.is_dir()) \
            if self.state.exists() else False

    def test_reservation_refused_when_task_moved_after_selection(self):
        self.graph.bump_on_get.add("task:demo")
        r = self.run_runner("once")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("changed since it was selected", r.stdout)
        p = self.graph.nodes["task:demo"]["properties"]
        self.assertEqual(p["status"], "open")
        self.assertNotIn("claimed_by", p)
        self.assertNotIn("api/session/start", [path for path, _ in self.graph.posts])
        self.assertFalse(self.claude_ran())

    def test_fenced_claim_conflict_claims_nothing(self):
        self.graph.conflict_next_update = True
        r = self.run_runner("once")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("lost the revision race", r.stdout)
        self.assertEqual(self.graph.nodes["task:demo"]["properties"]["status"], "open")
        self.assertNotIn("api/session/start", [path for path, _ in self.graph.posts])

    def test_failed_start_blocks_without_starting_worker(self):
        # The worktree path is taken, so the run fails before the worker starts.
        (self.repo.parent / "repo-claude-demo").mkdir()
        r = self.run_runner("once")
        self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
        p = self.graph.nodes["task:demo"]["properties"]
        self.assertEqual(p["status"], "blocked")
        self.assertIn("worker never started", p["blocker"])
        self.assertNotIn("worker_started_at", p)
        self.assertFalse(p["receipt"]["worker_started"])
        self.assertIn("claimed_at", p)
        self.assertFalse(self.claude_ran())

    def test_restart_after_dead_run_reconciles_without_rerunning(self):
        # A run claimed the task, started its worker, then died (no receipt, the
        # lock left behind). The next run must not repeat that work.
        p = self.graph.nodes["task:demo"]["properties"]
        p.update(status="in_progress", claimed_by="claude-local", claim_session="session:dead-run",
                 claimed_at="2026-01-01T00:00:00+00:00", worker_started_at="2026-01-01T00:00:05+00:00")
        self.state.mkdir(parents=True)
        lock = self.state / "lock"
        lock.mkdir()
        os.utime(lock, (0, 0))

        r = self.run_runner("list")
        self.assertIn("would mark task:demo blocked", r.stdout)
        self.assertEqual(self.graph.posts, [])

        r = self.run_runner("once")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        p = self.graph.nodes["task:demo"]["properties"]
        self.assertEqual(p["status"], "blocked")
        self.assertIn("session:dead-run", p["blocker"])
        self.assertIn("worker started", p["blocker"])
        self.assertEqual(p["dead_run_session"], "session:dead-run")
        self.assertNotIn("api/session/start", [path for path, _ in self.graph.posts])
        self.assertFalse(self.claude_ran())
        self.assertFalse(lock.exists())

        # a third run finds nothing to do and changes nothing
        before = len(self.graph.posts)
        r = self.run_runner("once")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(len(self.graph.posts), before)

    def test_recent_in_progress_claim_is_left_alone(self):
        from datetime import datetime, timezone
        p = self.graph.nodes["task:demo"]["properties"]
        p.update(status="in_progress", claimed_by="claude-local", claim_session="session:live",
                 claimed_at=datetime.now(timezone.utc).isoformat(timespec="seconds"))
        r = self.run_runner("once")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.graph.nodes["task:demo"]["properties"]["status"], "in_progress")
        self.assertEqual(self.graph.posts, [])


if __name__ == "__main__":
    unittest.main()
