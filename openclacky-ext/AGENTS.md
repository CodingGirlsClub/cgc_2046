# openclacky-ext（OpenClacky 扩展）

架构全文与安装验收见 `cgc-2046/DEVELOPMENT.md`。

## 发版与打包红线

- 分发内容一变必须同步 bump `cgc-2046/ext.yml` 的 `version` 并归档 `cgc-2046/CHANGELOG.md`（面板升级按钮只认版本号）；发版前跑 `cgc-2046/bin/check-version-bump`（按 zip 条目 sha256 聚合，不拿 zip 文件字节做判据）。
- `bin/` 被 `.gitignore` 排除，新增 `bin/` 脚本须 `git add -f`。
- 全包唯一 URL 配置点是 `cgc-2046/ext.yml` 的 `config.mcp_url` / `config.web_url`。

## 安全红线

- token 只落 `~/.clacky/mcp.json`（0600，原子写），不进响应体、日志、argv、消息或工具参数；脱敏正则共用 `cgc-2046/hooks/credential.rb`。
- 所有路由校验 loopback `Host`，写路由另校验同源 CSRF token；外链过 `CgcKit.safeWebUrl` 且属性做 `escapeHtml`。
- connect 只维护 `~/.clacky/mcp.json` 中 `cgc-2046` 条目，不破坏其他 server 与未知键。
