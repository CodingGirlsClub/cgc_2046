<!-- BEGIN:nextjs-agent-rules -->

# This is NOT the Next.js you know

This version has breaking changes — APIs, conventions, and file structure may all differ from your training data. Read the relevant guide in `node_modules/next/dist/docs/` (resolved from this file's directory; in monorepos the `next` package may not be visible from the repo root) before writing any code. Heed deprecation notices.

This block is written and re-added by `next dev` — verify at `node_modules/next/dist/server/lib/generate-agent-files.js`. Removing it from a diff only re-creates the uncommitted change; committing it with your work keeps the tree clean.

<!-- END:nextjs-agent-rules -->

## 测试执行与时区

- 在 `web/` 目录内跑 `pnpm vitest`（勿在仓库根裸跑 `npx vitest`，否则缓存污染根目录 `node_modules/.vite`）。
- 日期/时间断言不得写死本地时区偏移；改动后在 `TZ=UTC` 与 `TZ=Asia/Shanghai` 下各跑一次确认绿。

## E2E 验证（ego-browser）

UI 改动后启 Dev 服务，按确定性从高到低分层验收：

1. **结构与样式（主）**：`page.evaluate()` 读 `getComputedStyle` 与 `getBoundingClientRect` 断言具体数值与对齐差（<1px）。
2. **交互走通**：覆盖导航、成功分支与错误分支。
3. **视觉复核（兜底）**：仅在前两层全绿后截图复核主观层级与留白。
4. **登录态**：默认复用用户已登录 profile；若临时重置测试库 `users.hashed_password`，验完必须恢复原哈希。
