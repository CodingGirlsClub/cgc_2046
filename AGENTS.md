# cgc_2046

通用工程与测试原则以全局 `AGENTS.md` 为准；本文件只保留自动化检查无法事前拦截的项目红线。

## 子目录规则

修改 `backend/`、`web/`、`miniprogram/`、`desktop/`、`openclacky-ext/` 前，先读对应目录的 `AGENTS.md`。

## 工作区与合并红线

- 主 checkout 保持在 `develop`，所有改动在独立 git worktree 内完成。
- 合并一律用 merge commit（CI 去重依赖双亲 merge commit 与 tree 等值，禁 squash/rebase）。
- 人工合并范围（改动触及以下任一路径必须由人合并，且不得自行合入 `main`、发布或操作生产数据/凭证）：
  - `AGENTS.md`、`docs/agents/**`
  - `.github/**`
  - `backend/priv/repo/migrations/**`
  - `backend/mix.lock`、`web/pnpm-lock.yaml`、`miniprogram/pnpm-lock.yaml`、`desktop/Cargo.lock`

## 安全红线

- `.env`、密钥、证书、token 文件只做存在性检查，不输出值到对话、日志或截图。
- 公开 Issue 与文档不放内部模板 ID、批次号、`person_id` 或内部 URL（用占位符替代）。
- 任何凭证意外暴露即立即要求轮换。

## 协作、测试与发布顺序

- GitHub Issue / PR 一律通过 `gh-axi` 操作（见 `docs/agents/issue-tracker.md`）；领域术语以 `GLOSSARY.md` 为准，架构决策见 `docs/adr/`。
- 新增守卫或断言必须做变异验证（临时改坏确认红 → 还原确认绿）。
- 后端 API 收紧且客户端需过审才能带上新参数时，客户端先行过审或同窗口发布；小程序依赖后端新字段时，后端先部署，上传与全量发布前跑 `pnpm check:release-schema`。
- 涉及 `backend/mix.lock`、`backend/Dockerfile.deps`、`backend/config/config.exs`、`backend/config/prod.exs` 的改动，等 `develop` 上 CI 的 `deps-image` 绿后再合 `main`。
- 发布前刷新 `CHANGELOG.md` 的 `[Unreleased]` 段；桌面内测发布走 `desktop-v<version>` tag（见 `desktop/README.md`）。
