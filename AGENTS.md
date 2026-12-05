# cgc_2046

- 改动在独立 git worktree 内完成，不直接改 `develop` / `main`。
- 禁止读取输出 `.env`、密钥、证书或 token 值；公开面不放内部 ID/URL。
- 人工合并范围：`AGENTS.md`、`.github/**`、`backend/priv/repo/migrations/**`、各 lockfile；合并一律 merge commit。
- 本地验证：`backend` 跑 `mix precommit`，`web` 跑 `pnpm typecheck && pnpm lint && pnpm test`，`miniprogram` 跑 `pnpm typecheck && pnpm test:unit`，`desktop` 跑 `cargo test --workspace`。
