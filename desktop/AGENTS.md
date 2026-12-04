# desktop（CGC Desktop 客户端）

依赖方向（AD-1）、禁直接依赖 `gpui`、`gpui-kit` 精确版本锁与 Windows 子进程 `hide_console_window` 已由 `scripts/check_dependencies.py`、`scripts/check_invariants.py` 与 CI 强制。

## 架构判断边界

- 加功能默认放进已有 domain crate 的 module；仅当出现独立依赖面、≥2 个消费者复用或需并行隔离时才新建 crate。
- UI 优先复用 `gpui_kit` 既有组件（查其源码决定用法）。
- 双轨边界（`docs/adr/0028-desktop-native-agent-dual-track.md`）：native 归 `provider`/`tools`/沙箱/checkpoint，ACP 归 MCP/registry/安装引导，不为“统一”强行合并两套运行时；两套对话 UI 共用 `agent_ui` 下的 `message_flow`、`message_actions`、`markdown_view`、`safe_markdown`、`markdown_text`、`picker`，不另起实现。
- token、对话内容、核销码与手机号不得进日志、遥测或崩溃报告。

## 本地启动与上游索引陷阱

- ACP/MCP 验证须显式指定生产端点并清除 `ALL_PROXY`（`ureq` 未启 `socks-proxy`，`ALL_PROXY=socks5h://...` 会直接失败；需要代理时改用 `HTTP_PROXY`/`HTTPS_PROXY`）：
  ```bash
  env -u ALL_PROXY -u all_proxy CGC_API_URL=https://api.codingirlsclub.com/api/graphql cargo run -p cgc-desktop-app
  ```
- `CGC_AUTH=fake` 仅用于纯 UI 假数据联调，不伪造 MCP server。
- 查上游实现用 `xerj search|def --prefix zed|gpui-kit ...`（必须带 `--prefix`，结论回源码复核）。
