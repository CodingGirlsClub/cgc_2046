"use client";

/**
 * 缴费闭环 U11/KTD10：订单页 /orders/[id]。
 *
 * - 凭据分派（R13）：wechat_native → 二维码渲染（qrcode dataURL）；alipay
 *   page/wap → 支付宝跳转链接（web 端不用 window 自动跳转——弹转按钮，防
 *   弹窗拦截与误触）；jsapi → 引导小程序。
 * - 轮询（R14）：orderStatus 2s×30s（lib/payment.nextPollTick 决策），paid →
 *   成功态 + 回跳入口；超窗转手动刷新态。
 * - 倒计时（R6）：expire_at 每 500ms 刷新；过期态提示。
 * - 换渠道（R11）：replaceProvider（旧单 cancelled + 新单新凭据，本页就地刷新）。
 *
 * 组件测试面：倒计时渲染/过期态与轮询编排断言（见 page.test.tsx）。
 */

import { Link } from "@/i18n/navigation";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslations } from "next-intl";
import { useParams, usePathname, useRouter } from "next/navigation";
import { client } from "@/lib/apollo-client";
import {
  ORDER_STATUS,
  REPLACE_PROVIDER,
  type Order,
  type PaymentProvider,
} from "@/lib/graphql/orders";
import { useAuthed } from "@/lib/use-authed";
import {
  CREDENTIAL_REASON_LABEL,
  PROVIDER_LABEL,
  WEB_ENABLED_PROVIDERS,
  countdownText,
  dispatchCredential,
  httpsRedirectOrFallback,
  formatAmount,
  formatAmountShort,
  positiveAmountOrNull,
  tierSnapshotName,
  type CredentialDispatch,
  type OrderPollStatus,
} from "@/lib/payment";
import { usePaymentErrorTranslator } from "@/lib/payment-errors";
import {
  discardOrderCredential,
  readOrderCredential,
} from "@/lib/order-credential";
import { readOrderContext } from "@/lib/order-context";
import { useOrderPolling } from "@/lib/use-order-polling";
import OrderPaidDetails from "@/components/order-paid-details";
import SitePage from "@/components/site-page";

const COUNTDOWN_TICK_MS = 500;

/** 换渠道候选：WEB_ENABLED_PROVIDERS 单源派生（与下单页灰置口径一致），
 *  排除当前渠道；当前渠道不在签约集（旧单）时返回全量签约候选 */
function switchCandidates(current: string): PaymentProvider[] {
  return WEB_ENABLED_PROVIDERS.filter((p) => p !== current);
}

export default function OrderDetailPage() {
  const params = useParams<{ id: string }>();
  const router = useRouter();
  const orderId = params?.id ?? "";
  const orderPath = usePathname() ?? `/orders/${encodeURIComponent(orderId)}`;
  const { authed, confirmed } = useAuthed();
  const translatePaymentError = usePaymentErrorTranslator();
  const t = useTranslations("orders");
  // 押金披露文案单源：与 payment-checkout-dialog 同用 checkout ns（#686）
  const tCheckout = useTranslations("checkout");
  const tOfferings = useTranslations("offerings");
  const labelsT = useTranslations();

  const [order, setOrder] = useState<Order | null>(null);
  // 下单页交接凭据（sessionStorage 读后即焚；lazy init 避免 effect 内 setState）
  const [credential, setCredential] = useState<unknown>(() =>
    readOrderCredential(orderId),
  );
  // 下单入口交接的展示上下文（活动名；不读后即焚，仅成功卡明细展示用）
  const [orderContext] = useState(() => readOrderContext(orderId));
  const [generatedQr, setGeneratedQr] = useState<string | null>(null);
  const [loadState, setLoadState] = useState<"loading" | "ok" | "error">(
    "loading",
  );
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [switching, setSwitching] = useState(false);
  const [switchError, setSwitchError] = useState<string | null>(null);

  const status = (order?.status ?? "pending") as OrderPollStatus;

  // 轮询拉取：闭包捕获请求时 orderId，响应迟到时订单已被换渠道替换则丢弃
  // （旧版同款乱序窗口——换渠道后在飞的旧单响应覆盖新单，顺手同口径修复）
  const fetchStatus = useCallback(async () => {
    const { data } = await client.query({
      query: ORDER_STATUS,
      variables: { id: orderId },
      fetchPolicy: "network-only",
    });
    const fresh = data?.orderStatus;
    if (fresh && fresh.id === orderId) setOrder(fresh);
  }, [orderId]);

  // 首拉：orderStatus + createOrder/replaceProvider 途经本页时凭据从
  // sessionStorage 取（new 页 replace 路由后凭据不落 URL/query）
  useEffect(() => {
    if (!orderId || !authed) return;
    let cancelled = false;

    client
      .query({ query: ORDER_STATUS, variables: { id: orderId } })
      .then(({ data }) => {
        if (cancelled) return;
        if (data?.orderStatus) {
          setOrder(data.orderStatus);
          setLoadState("ok");
        } else {
          setLoadState("error");
        }
      })
      .catch(() => {
        if (!cancelled) setLoadState("error");
      });

    return () => {
      cancelled = true;
    };
  }, [orderId, authed]);

  useEffect(() => {
    discardOrderCredential(orderId);
  }, [orderId]);

  // 二维码渲染：qr_code 凭据 → dataURL（qrcode MIT）
  const dispatch: CredentialDispatch = useMemo(
    () => dispatchCredential(credential),
    [credential],
  );

  useEffect(() => {
    if (dispatch.mode !== "qr") return;
    let cancelled = false;
    import("qrcode")
      .then(({ default: QRCode }) => QRCode.toDataURL(dispatch.url, { width: 220, margin: 1 }))
      .then((url) => {
        if (!cancelled) setGeneratedQr(url);
      })
      .catch(() => {
        if (!cancelled) setGeneratedQr(null);
      });
    return () => {
      cancelled = true;
    };
  }, [dispatch]);

  // 二维码展示位（非 qr 凭据时为 null，走占位/其他分派）
  const qrDataUrl = dispatch.mode === "qr" ? generatedQr : null;
  // 渠道化扫码引导（P1 文案）：alipay_qr 与 wechat_native 同走 qr_code 凭据，
  // 文案按 provider 区分，避免支付宝渠道错误引导「使用微信扫码」。
  const isAlipayQr = order?.provider === "alipay_qr";
  // P2 刷新凭据丢失：sessionStorage 读后即焚，刷新后 credential=null；
  // 订单 pending 时提示换渠道恢复（换渠道按钮高亮 primary 引导）。
  const credentialLost =
    dispatch.mode === "unsupported" &&
    credential === null &&
    status === "pending";

  // 轮询（R14 修订）：定时器编排与决策在 useOrderPolling（与收银模态框
  // 共用口径）；pending 降频续轮到终态，无手动态
  const poll = useOrderPolling({
    enabled: loadState === "ok" && authed,
    status,
    onTick: fetchStatus,
  });

  // 支付宝/新标签页支付场景补拉：页面后台时 timer 被节流、切回即补一次
  // 即时拉取收敛（后台停留跨过支付完成点，生产实证 2026-08-24）。先例：
  // 工作台首联等待的 focus/visibilitychange 监听（app/[locale]/w/[slug]/page.tsx）。
  const resyncOnReturn = useCallback(() => {
    if (document.visibilityState !== "visible") return;
    if (status === "paid" || status === "expired") return;
    void fetchStatus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [status, fetchStatus]);

  useEffect(() => {
    const onFocus = () => void resyncOnReturn();
    const onVisible = () => void resyncOnReturn();
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [resyncOnReturn]);

  // 倒计时刷新（R6）
  useEffect(() => {
    if (loadState !== "ok") return;
    const timer = setInterval(() => setNowMs(Date.now()), COUNTDOWN_TICK_MS);
    return () => clearInterval(timer);
  }, [loadState]);

  async function switchProvider(next: PaymentProvider) {
    if (!order) return;
    setSwitching(true);
    setSwitchError(null);
    try {
      const { data } = await client.mutate({
        mutation: REPLACE_PROVIDER,
        variables: { input: { orderId: order.id, provider: next } },
      });
      const payload = data?.replaceProvider;
      if (payload?.result) {
        setOrder(payload.result);
        setCredential(payload.metadata?.credential ?? null);
        poll.reset();
        // 换渠道产生新单：同步 URL 到新单 id——orderId 是轮询查询/凭据读取的
        // 单源，不跟随则轮询固化查旧单（cancelled）直到超窗（advisor R1 基线缺陷）
        if (payload.result.id !== orderId) {
          router.replace(`/orders/${payload.result.id}`, { scroll: false });
        }
      } else {
        // :provider_not_configured（未签约渠道）——经翻译层，不透传原文/裸原子
        setSwitchError(
          translatePaymentError(
            payload?.errors[0]?.code,
            t("switchFailed"),
          ),
        );
      }
    } catch (e) {
      setSwitchError(
        translatePaymentError(
          e instanceof Error ? e.message : null,
          t("switchFailed"),
        ),
      );
    } finally {
      setSwitching(false);
    }
  }

  if (!authed || !confirmed) {
    return (
      <SitePage>
        <div className="mx-auto grid w-full max-w-lg gap-4 px-4 py-10">
          <div className="join-card text-center">
            <h1 className="text-lg font-medium">{t("loginTitle")}</h1>
            <p className="mt-2 text-sm text-ink-3">{t("loginDesc")}</p>
          </div>
        </div>
      </SitePage>
    );
  }

  const remain = countdownText(nowMs, order?.expireAt, t("countdownExpired"));
  const expired = remain === t("countdownExpired");
  const paid = status === "paid";
  // 押金披露行（#696）：判据 = 订单自己的口径快照 orderKind（活动实时配置会改，
  // 这一笔不会），fail-closed——非 "enrollment" 一律披露（未知口径沉默 = 默认普通
  // 报名单，#586 同款病根）；金额 = 订单实付，脏值守卫（#675）→「押金（金额
  // 待定）」，绝不 ¥0。全态渲染（pending/paid/expired：到场退规则付完更需可见）
  const isDepositOrder =
    order?.orderKind != null && order.orderKind !== "enrollment";
  const depositNoteCents = positiveAmountOrNull(order?.amountCents);

  return (
    <SitePage>
      <div
        className="mx-auto grid w-full max-w-lg gap-4 px-4 py-10"
        data-testid="order-detail"
      >
      {loadState === "loading" ? (
        <div className="h-48 animate-pulse rounded-large bg-soft-2 ring-1 ring-line" />
      ) : loadState === "error" || !order ? (
        <div className="join-card text-center">
          <h1 className="text-lg font-medium">{t("notFoundTitle")}</h1>
          <p className="mt-2 text-sm text-ink-3">
            {t("notFoundDesc1")}
            <Link href="/participations" className="underline">
              {t("myEnrollments")}
            </Link>
            {t("notFoundDesc2")}
          </p>
        </div>
      ) : (
        <>
          <div className="join-card" data-testid="order-summary">
            <div className="flex items-start justify-between gap-3">
              <div>
                <h1 className="text-lg font-medium">
                  {paid ? t("statusPaid") : expired ? t("statusExpired") : t("statusPending")}
                </h1>
                <p className="mt-1 text-sm text-ink-3">
                  {PROVIDER_LABEL[order.provider] ? labelsT(PROVIDER_LABEL[order.provider]) : order.provider} · ¥
                  {formatAmount(order.amountCents)}
                </p>
                {isDepositOrder ? (
                  <p
                    className="mt-2 text-[13px] leading-5 text-ink-2"
                    data-testid="order-deposit-note"
                  >
                    {depositNoteCents === null
                      ? tOfferings("paymentSlotDepositUnknown")
                      : tCheckout("depositLine", {
                          amount: formatAmountShort(depositNoteCents),
                        })}
                    <span className="ml-2 text-ink-3">
                      {tCheckout("depositForfeit")}
                    </span>
                  </p>
                ) : null}
              </div>
              <span
                data-testid="order-countdown"
                className={`rounded-full border px-2.5 py-1 text-xs ${
                  expired || paid
                    ? "border-line text-ink-3"
                    : "border-amber-400/40 text-amber-300"
                }`}
              >
                {paid ? t("paidBadge") : remain}
              </span>
            </div>

            {paid ? (
              <div className="mt-4 grid gap-2 text-sm">
                <p role="status" data-testid="order-paid">
                  {t("paidConfirm")}
                </p>
                <OrderPaidDetails
                  eventTitle={orderContext?.title ?? null}
                  tierName={tierSnapshotName(order.tierSnapshot)}
                  outTradeNo={order.outTradeNo ?? null}
                />
                <Link
                  href="/participations"
                  className="justify-self-start rounded-large border border-line-strong bg-card px-4 py-2 text-sm font-medium text-ink hover:border-line"
                >
                  {t("viewEnrollments")}
                </Link>
              </div>
            ) : expired ? (
              <p
                className="mt-4 text-sm text-ink-3"
                data-testid="order-expired-note"
              >
                {t("expiredNote")}
              </p>
            ) : (
              <p
                className="mt-4 text-[13px] text-ink-3"
                data-testid="order-polling"
              >
                {t("checkingPayment")}
              </p>
            )}
          </div>

          {!paid && !expired ? (
            <div className="join-card" data-testid="order-credential">
              {dispatch.mode === "qr" ? (
                <div className="grid justify-items-center gap-3">
                  {qrDataUrl ? (
                    // eslint-disable-next-line @next/next/no-img-element
                    <img
                      src={qrDataUrl}
                      alt={isAlipayQr ? t("alipayQrAlt") : t("wechatQrAlt")}
                      width={220}
                      height={220}
                      data-testid="order-qr"
                      className="rounded-large border border-line bg-white p-2"
                    />
                  ) : (
                    <div className="grid h-[220px] w-[220px] place-items-center rounded-large border border-line bg-soft-2 text-xs text-ink-3">
                      {t("qrGenerating")}
                    </div>
                  )}
                  <p className="text-[13px] text-ink-3">
                    {isAlipayQr
                      ? t("scanAlipay")
                      : t("scanWechat")}
                  </p>
                </div>
              ) : dispatch.mode === "redirect" ? (
                <div className="grid gap-2">
                  <a
                    href={httpsRedirectOrFallback(dispatch.url, orderPath)}
                    target="_blank"
                    rel="noreferrer"
                    className="rounded-large border border-line-strong bg-card px-4 py-2 text-center text-sm font-medium text-ink hover:border-line"
                    data-testid="order-redirect"
                  >
                    {t("goAlipay")}
                  </a>
                  <p className="text-[13px] text-ink-3">
                    {t("newWindowNote")}
                  </p>
                </div>
              ) : (
                <div
                  className="grid gap-2"
                  data-testid="order-credential-unsupported"
                >
                  <p className="text-sm text-ink-3">
                    {credentialLost
                      ? t("credentialLost")
                      : labelsT(CREDENTIAL_REASON_LABEL[dispatch.reason])}
                  </p>
                  {credentialLost ? (
                    <p className="text-[13px] text-ink-3">
                      {t("switchHint")}
                    </p>
                  ) : null}
                </div>
              )}
            </div>
          ) : null}

          {!paid && !expired ? (
            <div className="join-card" data-testid="order-switch">
              <h2 className="text-sm font-medium text-ink">{t("switchTitle")}</h2>
              <div className="mt-3 flex flex-wrap gap-2">
                {switchCandidates(order.provider).map((p) => (
                  <button
                    key={p}
                    type="button"
                    disabled={switching}
                    onClick={() => void switchProvider(p)}
                    className={
                      credentialLost
                        ? "join-button join-button--primary"
                        : "rounded-large border border-line bg-card px-3 py-1.5 text-sm text-ink-2 hover:border-line-strong disabled:opacity-50"
                    }
                    data-testid={`switch-${p}`}
                  >
                    {labelsT(PROVIDER_LABEL[p])}
                  </button>
                ))}
              </div>
              {switchError ? (
                <p role="alert" className="mt-3 text-[13px] text-red-300">
                  {switchError}
                </p>
              ) : null}
            </div>
          ) : null}
        </>
      )}
      </div>
    </SitePage>
  );
}
