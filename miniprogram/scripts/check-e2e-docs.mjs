#!/usr/bin/env node
/**
 * e2e 脚本结构守卫：package.json 的 e2e* 入口与 e2e/ 验收脚本分类校验。
 * 纯文本核对，不执行任何 e2e。
 *
 * 两条核对（fail-closed）：
 * 1. package.json 中 e2e* 脚本引用的每个 e2e/ 文件必须存在
 * 2. 每个验收脚本必须显式归类：含 127.0.0.1: / real backend / 真实后端 → real；
 *    含 CGC_E2E_MOCK → mock；无法归类 → exit 2
 */
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../", import.meta.url));
const E2E = join(ROOT, "e2e");
const PKG = JSON.parse(readFileSync(join(ROOT, "package.json"), "utf8"));

const HELPERS = new Set(["anchors.mjs", "run.mjs"]);

const problems = [];

for (const [name, cmd] of Object.entries(PKG.scripts ?? {})) {
	if (!name.startsWith("e2e")) continue;
	for (const m of cmd.matchAll(/e2e\/([\w./-]+)/g)) {
		if (!existsSync(join(E2E, m[1]))) {
			problems.push(`package.json 的 ${name} 引用 e2e/${m[1]} 不存在`);
		}
	}
}

const real = [];
const mock = [];
for (const f of readdirSync(E2E).sort()) {
	if (!/\.(e2e\.)?(py|mjs|sh)$/.test(f) || HELPERS.has(f)) continue;
	const text = readFileSync(join(E2E, f), "utf8");
	// 127.0.0.1 直连或显式真实后端声明优先判定为 real，其余要求显式声明 CGC_E2E_MOCK
	const isReal = /127\.0\.0\.1:|real backend|真实后端/.test(text);
	const isMock = !isReal && text.includes("CGC_E2E_MOCK");
	if (!isReal && !isMock) {
		problems.push(`e2e/${f} 归类不了（无 CGC_E2E_MOCK 也无真实后端线索）——头注释标明其一`);
	} else if (isReal) {
		real.push(f);
	} else {
		mock.push(f);
	}
}

if (problems.length > 0) {
	console.error("✗ e2e 脚本守卫失败：");
	for (const p of problems) console.error(`  - ${p}`);
	process.exit(2);
}
console.log(
	`✓ e2e 脚本守卫通过（mock: ${mock.length}，real: ${real.length} [${real.join("、") || "无"}]）`,
);
