/**
 * GraphQL 业务错误 code → 中文文案表（i18n Phase 0）。
 *
 * 后端业务错误经 BusinessError 携带稳定 code（`<resource>_<reason>` snake_case，
 * backend/lib/cgc_2046/errors/business_error.ex）。real.ts 的 createOrder /
 * createEnrollment 错误路径按 code 查本表，命中抛中文，未命中走 mutationError
 * 兜底（join 英文 message）。
 *
 * 与 web 同文案互指：web/lib/payment-errors.ts（i18n Phase 1+ 两端各自换
 * locale 消息文件时同步替换）。
 */

export const COPY: Record<string, string> = {
  mini_web_login_invalid: '登录请求无效，请重新发起。',
  mini_web_login_expired: '登录请求已过期，请重新发起。',
  mini_web_login_cancelled: '登录请求已取消。',
  mini_web_login_not_approved: '请先在小程序确认登录。',
  mini_web_login_consumed: '请求已使用，请返回原网页或重新发起。',
  mini_web_login_account_conflict: '账号不一致，请确认当前账号后重新发起。',
  mini_web_login_phone_required: '请先完成手机号授权登录。',
  mini_web_login_unavailable: '快捷登录暂时不可用，请稍后重试。',
  mini_web_login_failed: '登录未完成，请重试。',

  // DB 故障统一 code（六文件共用；#241 F4）
  database_error: '服务暂时不可用，请稍后重试。',
  // 重复活跃报名（唯一约束冲突，含并发）
  enrollment_duplicate_active: '你已有待支付订单，请关闭后重新打开继续支付。',
  // 金句点赞（R36）：IP 窗口限频 / 目标已下墙（R38 下线或授权撤回）
  flashback_like_rate_limited: '点赞太频繁了，歇一会儿再试。',
  // 小程序内找回（#932）：验证码与限流与 web messages errors 同文案
  invalid_or_expired_code: '验证码不对或已过期，请重试。',
  flashback_recover_rate_limited: '找回尝试过于频繁，请一小时后再试。',
  flashback_recover_account_conflict: '这个号码或这张卡已经属于另一个账号——请用那个账号登录查看，或联系我们处理。',
  flashback_quote_not_found: '这句话已经不在墙上了，刷新看看别的。',
  flashback_quote_span_fogged: '选中的句子还带着雾面，先解雾再选。',
  // 许愿年度额度（R20：每年 3 条，含私有与已软删，删除不退还；与 web zh-CN errors 同文案互指）
  flashback_wish_invalid_request_id: '提交标识无效，请重新打开页面。',
  flashback_wish_request_conflict: '这次提交的内容已改变，请重新提交。',
  flashback_wish_quota_exceeded: '今年许愿名额已用完（每年最多 3 条，删除不退还名额）。',
  // #817：无挂树授权证据（listing_consent_at 缺失）——admin 放行被拒（授权不扩大红线）
  flashback_wish_listing_not_authorized: '这条愿望没有有效的挂树授权，不能放行到公开树。',
  // wish2 U6/U9：机审拒绝（fail-closed）——不评判内容，引导换说法
  flashback_content_rejected: '这句话没能挂上树，换种说法试试。',
  // 期望地名单外（fail-closed，带 ≤3 候选城市）
  flashback_wish_city_unknown: '没认出这是哪个城市，换个写法试试（如：上海、成都）。',
  // 期待限频（30/min voter + 60/h IP）
  flashback_expectation_rate_limited: '操作太频繁了，歇一会儿再试。',
  // （flashback_wish_endorsement_requires_claim 已删——FIX-2 KTD9 后后端不再发出；
  // requires_claim 会泄露「可附议但需认领」信号，统一 not_found 不泄露存在性）
  // 附议留言超长
  flashback_wish_endorsement_message_too_long: '附议留言最多 500 字。',
  // 核销码生成失败（同场并发撞码，可重试；U4/KTD5）
  enrollment_check_in_code_exhausted: '核销码生成失败，请重新提交报名。',
  // 报名已离开 payment_pending（已支付/已取消/已过期）
  enrollment_not_payment_pending: '报名状态已变化（已支付或已取消），请重新报名或查看我的报名。',
  // 年龄门槛未确认（#510；与 web zh-CN errors 命名空间同文案互指）
  enrollment_age_confirmation_required: '本活动仅限达到最低年龄要求的人士参加，请勾选年龄确认后重试。',
  // createOrder 对 stale enrollment（已支付/取消/过期，F2）
  order_not_payment_pending: '报名状态已变化（已支付或已取消），请重新报名或查看我的报名。',
  // 已有活跃订单再下单（unique_active_order 部分索引冲突，含并发，F1）
  order_duplicate_active: '你已有待支付订单，请关闭后重新打开继续支付。',
  // 报名不存在 / 他人报名（不泄露存在性）
  order_enrollment_not_found: '报名不存在或已被处理，请查看我的报名。',
  // 已处理过的报名/订单（幂等保护）
  enrollment_already_processed: '该报名已处理完成，请查看我的报名。',
  order_already_processed: '该订单已处理，请刷新查看状态。',
  // 未签约渠道（adapter 密钥缺失）
  order_provider_not_configured: '该支付渠道暂未开通，请选择其他方式。',
  // 渠道下单被拒（非 200，如参数/风控）
  order_channel_create_failed: '支付渠道暂时不可用，请稍后重试或选择其他支付方式。',
  // 名额 / 报名截止
  enrollment_capacity_full_or_registration_closed: '名额已满，报名已截止。',
  enrollment_target_not_open_or_registration_closed: '报名已截止或活动未开放。',
  // 邀请码
  enrollment_invite_code_required: '该报名需要邀请码，请输入后提交。',
  enrollment_invite_quota_unavailable: '邀请名额已用完，请联系组织者。',
  // 收费档位
  enrollment_tier_id_required: '该报名为收费项，请先选择价格档位。',
  enrollment_tier_not_available: '所选档位已过期或不可用，请重新选择。',
  // #687 脏金额档位下单 fail-closed（展示侧「金额待定」禁选，此为后端兜底）
  order_tier_amount_invalid: '所选档位金额异常，请联系组织者。',
  // #727 押金同意门（后端权威闸）：押金单缺显式同意被拒——正常路径不会出现
  // （创单前已勾选），命中即本端预检失败/旧版本；与 web zh-CN 同文案互指
  order_deposit_consent_required: '押金支付需先阅读并同意押金条款（到场核销后原路退回、未到场不退）；若小程序为旧版本，请更新后重试。',
  order_deposit_consent_missing:
    '该订单创建于押金同意留痕上线前，暂不支持直接更换支付方式；请重新发起支付（重新确认押金条款后生成新单）。',
  // 报名 reason 内容安全检查拒绝（plan 009；无平台字样，零导流）
  enrollment_content_rejected: '提交内容未通过安全检查，请修改后重试。',
  // 现场核销（#508-A；与 web zh-CN errors 命名空间同文案互指）
  attendance_invalid_code: '核销码无效或与本场活动不匹配，请让参与者重新出示。',
  attendance_already_checked_in: '该报名已核销，无需重复核销。',
  attendance_rate_limited: '核销尝试过于频繁，请稍后再试。',
  deposit_already_forfeited: '该报名的押金已按未到场结算（不退），无法再核销。',
  // #597 押金场档位残留拒绝：事件编辑面在 web / MCP，小程序无调用方；
  // 本键为 #241 契约两端对齐（与 web messages errors 同文案互指）。
  event_deposit_price_tiers_conflict: '押金场不能保留价格档位：请先清空价格档位，再开启押金。',
  // 入参缺 enrollmentId
  order_enrollment_required: '缺少报名信息，请重新发起报名。',
  // Event/Course slug 锁定/撞 slug（#619，ADR-0014）：
  // - *_taken 可达面 = web 工作台 offering 创建表单撞 slug（offeringErrorText
  //   code 优先分发直接命中本表键，不再走 /already been taken/ 正则兜底）+ MCP；
  // - *_locked 仅 MCP 可达（OfferingUpdateInput 无 slug 字段，web 无编辑面）；
  // - 小程序无 offering 写面，四条此侧不可达；为 #241 契约「两端文案表同步」
  //   义务（与 web messages errors 同文案互指）。
  event_slug_locked: '活动的公开链接已发布，slug 不可再修改（草稿期仍可改）。',
  event_slug_taken: '该 slug 已被占用，请换一个（slug 是公开链接的唯一标识）。',
  course_slug_locked: '课程的公开链接已发布，slug 不可再修改（草稿期仍可改）。',
  course_ends_at_passed: '结课时间已过，请先修改或清空结课时间后再重新开放。',
  course_slug_taken: '该 slug 已被占用，请换一个（slug 是公开链接的唯一标识）。',
  // Initiative slug 发布后锁定（#588）；小程序无 initiative 写面，此条为
  // 「两端文案表同步」义务（与 web zh-CN errors 命名空间同文案互指），
  // 当前不可达，保留以备后台类能力下沉。
  initiative_slug_locked: '倡导活动的公开链接已发布，slug 不可再修改（改 name/描述不受影响）。',
  // Initiative 撞 slug（#604，同 #588 的同步义务：小程序无 initiative 写面，
  // 当前不可达；web admin create/update 与 MCP 是真实消费方）。
  initiative_slug_taken: '该 slug 已被占用，请换一个（slug 是公开链接的唯一标识）。',
  // 重复指派活动主理人（#611）：web 活动主理人卡片是真实消费方；小程序无该管理面，
  // 本键为「两端文案表同步」义务（与 web zh-CN errors 同文案互指）。
  event_moderator_already_assigned: '该用户已是本活动主理人，无需重复指派。',
  // 同 initiative 同 key 重复建规则（#611）：消费方 = AshAdmin / MCP
  // admin_upsert_initiative_rule，小程序无 initiative 写面，同 #588/#604 的同步义务。
  initiative_rule_already_exists: '该项规则已存在，请直接编辑现有规则（同一倡导活动下每项规则唯一）。',
  // #628 生命周期门：挂载场所属倡导活动已收尾/已中止时拒绝发布（写面冻结）。
  // 小程序无场次发布面（消费方 = web admin / MCP launch_event），本表为
  // 「两端文案表同步」义务（与 web zh-CN errors 同文案互指）。
  initiative_not_open: '倡导活动已结束或已中止，无法发布该场次（请先重新开展活动或解除挂载）。',
  // 锁超时/死锁（#621）：用户可动作 = 稍后重试，独立 code、不归 database_error；
  // 小程序无这两条锁路径的调用方（web admin 成员管理 / 邀请码生成为真实消费方），
  // 本表为「两端文案表同步」义务（与 web zh-CN errors 同文案互指）。
  lock_timeout: '工作台操作暂时繁忙，请稍后重试',
  deadlock_detected: '检测到锁冲突，请稍后重试',
  // 志愿者招募（R20/R21；消费方 = 小程序 pages/volunteer-apply 的写面三条）。
  // 管理侧段位流转/批次管理的 code（invalid_transition / rejection_reason_required
  // 等）小程序无入口，不在此表——审核面在 web（R13）。
  volunteer_application_already_submitted: '本批次你已经提交过申请，可在下方查看当前段位。',
  volunteer_application_cohort_closed: '本批次已结束申请，请等下一批开放后再试。',
  volunteer_application_cohort_deadline_passed: '已过报名截止时间，本批次不再接收申请。',
  volunteer_application_cohort_not_open: '该批次尚未开放申请，开放后欢迎再来。',
  volunteer_application_cohort_not_found: '招募批次不可用，请刷新后重试。',
  // U2 上传管道（先建档再上传；文件判据以后端为准）
  resume_profile_not_found: '请先完善简历档案，再上传简历文件。',
  resume_profile_file_type_invalid: '简历仅支持 PDF 或 Word（.pdf / .doc / .docx）文件。',
  resume_profile_file_too_large: '简历文件超过 5MB，请压缩后重试。',
  resume_profile_file_content_invalid: '简历文件内容无法识别，请重新选择文件。',
  // LLM 算力收银台与工作台算力池派发（Phase 3A/3B；与 web messages errors 同文案互指）
  llm_payment_order_invalid_kind: '不支持的算力订单类型，请重新选择。',
  llm_payment_order_invalid_provider: '不支持的支付渠道，请重新选择。',
  llm_payment_order_invalid_amount: '支付金额必须为正整数，请检查后重试。',
  llm_payment_order_invalid_workspace: '工作台参数无效，请刷新后重试。',
  llm_payment_order_invalid_idempotency_key: '请求标识无效，请刷新页面后重试。',
  llm_payment_order_workspace_required: '工作台算力池充值必须指定工作台。',
  llm_payment_order_forbidden: '只有工作台 Owner 或 Admin 可以为该工作台充值。',
  llm_payment_order_provider_failed: '支付渠道下单失败，请稍后重试或更换支付方式。',
  llm_payment_order_idempotency_conflict: '订单创建冲突，请稍后重试。',
  llm_payment_order_not_found: '算力订单不存在或无权查看。',
  llm_payment_order_database_error: '订单写入失败，请稍后重试。',
  insufficient_workspace_pool: '工作台算力池余额不足，请先充值后再派发。',
  no_workspace_members: '工作台当前没有可派发的成员。',
  invalid_target_members: '包含非本工作台成员，无法派发算力。',
  workspace_not_found: '工作台不存在。',
  invalid_wallet_status: '账户状态必须为 active 或 frozen。',
  invalid_concurrency_limit: '并发流上限必须为 1 到 20 之间的整数。'
}

/**
 * 按 code 查中文文案；无 code / 未知 code 返回 null（调用方走兜底）。
 */
export function errorCopy(code: string | null | undefined): string | null {
  if (!code) return null
  return COPY[code] ?? null
}
