# backend（Phoenix + Ash）

## 验证与隔离库

- 改完后跑 `mix precommit`；全仓静态约定（禁用非接缝 `Tesla` / `:httpoison` / `:httpc`、禁 `unsafe_to_atom?` 与 `String.to_atom/1`、测试 `Process.sleep` 棘轮、单文件单模块、非 guard `is_*`、活表索引并发）已由 `test/cgc_2046/code_conventions_guard_test.exs` 与 CI 门禁自动强制。
- 测试在独立 git worktree 里跑：`config/worktree_suffix.exs` 自动隔离 `cgc_2046_dev_<slug>` 与 `cgc_2046_test_<slug>`，避免在主 checkout 并发写库导致 `DBConnection` 超时、死锁或 `StaleRecord`。

## 契约同步

- **错误码契约**：需要前端文案的业务错误必须写为显式 `domain_error_code` 子句（不依赖兜底动态拼接），改动后运行 `mix cgc2046.gen_error_codes_contract` 更新 `priv/error_codes_contract.json`，用户可见 code 同步补 `web/messages/` 与 `miniprogram/src/domain/error-copy.ts`。
- **教研内容四层同步**：改 `lib/cgc_2046/curriculum/content.ex` 形状契约时，同 PR 同步四层：① `lib/cgc_2046/mcp/playbooks.ex` ② MCP 工具 description ③ 入库校验 ④ 发布门禁。教学面必须明示嵌套位置与完整形状，校验错误必须透出具体违规项。

## 不可静态化的安全与迁移纪律

- 业务数据层统一走 Ash resource（不用裸 Ecto schema/changeset）；服务端设定字段（actor、归属等）绝不放进 action `accept`，在 change 内显式赋值以防伪造。
- 改 resource attribute 后同步跑 `mix ash_postgres.generate_migrations --snapshots-only`；增改 FK 时同步 migration、`references` 与 snapshot，纯追平不写 migration。
- 活表加 CHECK 约束走三段式：先只读普查并回填违规存量 → `NOT VALID` 上线 → 独立迁移执行 `VALIDATE CONSTRAINT`。
