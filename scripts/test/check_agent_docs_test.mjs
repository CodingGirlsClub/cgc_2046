import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const SCRIPT = fileURLToPath(new URL("../check-agent-docs.mjs", import.meta.url));

function withFixtureRepo(files, fn) {
	const root = mkdtempSync(join(tmpdir(), "cgc-agent-docs-test-"));
	try {
		execFileSync("git", ["init", "-q"], { cwd: root });
		for (const [rel, content] of Object.entries(files)) {
			const abs = join(root, rel);
			mkdirSync(dirname(abs), { recursive: true });
			writeFileSync(abs, content, "utf8");
		}
		if (Object.keys(files).length > 0) {
			execFileSync("git", ["add", "."], { cwd: root });
		}
		return fn(root);
	} finally {
		rmSync(root, { recursive: true, force: true });
	}
}

function runGuard(root) {
	return spawnSync(process.execPath, [SCRIPT, "--root", root], {
		encoding: "utf8",
	});
}

test("passes on clean auto-discovered AGENTS.md and docs/agents/*.md while ignoring docs/handoffs/", () => {
	withFixtureRepo(
		{
			"AGENTS.md": "See `scripts/check.mjs` and `docs/agents/guide.md`.\n",
			"desktop/AGENTS.md": "Entrypoint at `crates/app/src/main.rs`.\n",
			"docs/agents/guide.md": "Workflow in `.github/workflows/ci.yml`.\n",
			"docs/handoffs/archive-2026/AGENTS.md": "Archived broken ref `does/not/exist.rs`.\n",
			"scripts/check.mjs": "// ok\n",
			"desktop/crates/app/src/main.rs": "fn main() {}\n",
			".github/workflows/ci.yml": "name: CI\n",
		},
		(root) => {
			const res = runGuard(root);
			assert.equal(res.status, 0, res.stderr || res.stdout);
			assert.match(res.stdout, /3 个文档/);
		},
	);
});

test("fails with exit code 2 when a broken backtick path reference is introduced", () => {
	withFixtureRepo(
		{
			"AGENTS.md": "See `scripts/check.mjs`.\n",
			"desktop/AGENTS.md": "Broken path `crates/app/src/missing_view.rs`.\n",
			"scripts/check.mjs": "// ok\n",
		},
		(root) => {
			const res = runGuard(root);
			assert.equal(res.status, 2, `expected exit 2, got ${res.status}: ${res.stdout}`);
			assert.match(res.stderr, /desktop\/AGENTS\.md/);
			assert.match(res.stderr, /crates\/app\/src\/missing_view\.rs/);
		},
	);
});

test("fails when a broken path is in an auto-discovered docs/agents/*.md file", () => {
	withFixtureRepo(
		{
			"AGENTS.md": "Root ok.\n",
			"docs/agents/auto-update-prs.md": "Missing workflow `.github/workflows/deleted.yml`.\n",
		},
		(root) => {
			const res = runGuard(root);
			assert.equal(res.status, 2, `expected exit 2, got ${res.status}: ${res.stdout}`);
			assert.match(res.stderr, /docs\/agents\/auto-update-prs\.md/);
			assert.match(res.stderr, /\.github\/workflows\/deleted\.yml/);
		},
	);
});

test("fails closed when no tracked agent docs are discovered", () => {
	withFixtureRepo({}, (root) => {
		const res = runGuard(root);
		assert.equal(res.status, 2, `expected exit 2, got ${res.status}: ${res.stdout}`);
		assert.match(res.stderr, /未发现任何/);
	});
});
