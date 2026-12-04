# 小程序（Taro 4 + React 18）

## 环境与架构边界

- 本机 `pnpm <script>` 撞 `ERR_PNPM_IGNORED_BUILDS` 时直接调 `./node_modules/.bin/*`；`pnpm install` 写入 `pnpm-workspace.yaml` 的 `allowBuilds` 占位行提交前需 `git checkout -- pnpm-workspace.yaml`。
- 小程序无页面渲染测试面：判据、文案与状态机一律下沉 `src/domain/*.ts` 纯函数并用 `node --test` 钉住，页面只做渲染与调起。
- 资金动作调用点白名单、`canRequestPayment` 不读活动实时配置、以及 `mockTransport` 镜像 `order_deposit_consent_required` 已由 `tests/payment-gate-guard.test.ts` 强制。语义边界：创单前取活动现值（`Enrollment.paymentMode`/`depositAmountCents`），创单后一律切订单快照（`Order.orderKind`/`order.amountCents`）。
- 后端门是 fail-closed 权威，绝不为旧版小程序在后端放宽校验。

## E2E 陷阱（微信开发者工具模拟器）

E2E 需 GUI 与人工授权、不进 CI（入口见 `package.json` 的 `e2e*` 脚本与 `e2e/` 文件头注释）。

1. **选择器只用 CSS-module 类名**：`data-testid` 在小程序端是惰性属性；类名哈希随样式变化，运行时解析（`e2e/anchors.mjs` 或 `cls()`/`clsCommon()`），不要写死。
2. **`--wait-for-selector` 是执行前等待**：只用来等本步要操作的元素，不能拿来等导航后的新页面。
3. **mock 与真实后端**：默认走 `CGC_E2E_MOCK=true`（改字段/页面须同步 `src/api/mockTransport.ts`）。打真实后端的例外脚本：`e2e/flashback-guest.e2e.py`、`e2e/flashback-voices.e2e.mjs`、`e2e/voices-cities.mjs`、`e2e/voices-layout.mjs`、`e2e/notification-inbox.e2e.mjs`（前置 seed 见各自头注释）。

## 小红书 2.0 模拟器与发版陷阱

- 逻辑层用 CDP 连 `mp-service`（`wx.switchTab`/`wx.navigateTo` 驱动，合成点击进不了 2.0 原生渲染）；视觉用 orca 截图（`mp-render` DOM 为 1.0 遗留面，不作证据）。每次编译 target id 会变，须从 `/json/list` 现取并校验 `getCurrentPages` 探活（5s 超时）。
- 外部 `taro build` 后先在 IDE 点「编译」确认 dist 同步再上传；版本号在 IDE 表单填写；提审需 ≥1 个生效服务类目；发布后用后台 deeplink 工具验证。
