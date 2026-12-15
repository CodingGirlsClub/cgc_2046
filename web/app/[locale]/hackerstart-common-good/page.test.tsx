import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, screen } from "@testing-library/react";
import { render } from "@/test-utils";
import CommonGoodCampaignPage from "@/components/hackerstart-common-good/campaign-page";
import zhCN from "@/messages/zh-CN.json";
import en from "@/messages/en.json";
import { generateMetadata } from "./page";

const CAMPAIGN_PATH = "/hackerstart-common-good";
const SITE_ORIGIN = "https://codingirlsclub.com";

vi.mock("next/navigation", () => ({
	usePathname: () => CAMPAIGN_PATH,
	useRouter: () => ({ push: vi.fn(), replace: vi.fn(), prefetch: vi.fn() }),
	useParams: () => ({}),
	redirect: vi.fn(),
	permanentRedirect: vi.fn(),
}));

vi.mock("next-intl/server", () => ({
	getTranslations: async ({
		locale,
		namespace,
	}: {
		locale: string;
		namespace?: string;
	}) => {
		const messages = (
			locale === "en"
				? await import("@/messages/en.json")
				: await import("@/messages/zh-CN.json")
		).default as Record<string, unknown>;
		const scope = (namespace ?? "")
			.split(".")
			.filter(Boolean)
			.reduce<unknown>(
				(node, key) => (node as Record<string, unknown> | undefined)?.[key],
				messages,
			);
		return (key: string) => (scope as Record<string, string> | undefined)?.[key];
	},
}));

const ZH = zhCN.commonGood;
const EN = en.commonGood;

function plain(message: string): string {
	return message.replace(/<\/?em>/g, "");
}

afterEach(() => {
	cleanup();
	vi.unstubAllEnvs();
});

describe("/hackerstart-common-good 公益赋能计划专题页", () => {
	it("渲染完整九段 IA 与核心 CTA（公益组织需求、全国大学生报名、导师共建）", () => {
		render(<CommonGoodCampaignPage />);

		const titles: Array<[string, string, "H1" | "H2"]> = [
			["#cg-hero-title", ZH.hero.title, "H1"],
			["#cg-why-title", ZH.why.title, "H2"],
			["#cg-ngos-title", ZH.ngos.title, "H2"],
			["#cg-students-title", ZH.students.title, "H2"],
			["#cg-timeline-title", ZH.timeline.title, "H2"],
			["#cg-faq-title", ZH.faq.title, "H2"],
			["#cg-who-title", ZH.who.title, "H2"],
			["#cg-partners-title", ZH.partners.title, "H2"],
		];
		for (const [selector, message, tag] of titles) {
			const node = document.querySelector(selector);
			expect(node?.tagName, selector).toBe(tag);
			expect(node?.textContent, selector).toBe(plain(message));
		}
		expect(document.querySelectorAll("h1")).toHaveLength(1);
		expect(document.querySelectorAll(".hs24-section")).toHaveLength(8);

		expect(
			screen.getByRole("link", { name: ZH.students.cta }),
		).toHaveAttribute("href", "/initiatives/hackerstart-common-good");
		expect(screen.getByRole("link", { name: ZH.ngos.cta })).toHaveAttribute(
			"href",
			"mailto:partners@codingirlsclub.com",
		);
		expect(
			screen.getByRole("link", { name: ZH.partners.cta }),
		).toHaveAttribute("href", "mailto:partners@codingirlsclub.com");
	});

	it("en locale：全文无中文残留且数组与 zh-CN 等长", () => {
		expect(EN.hero.pillars).toHaveLength(ZH.hero.pillars.length);
		expect(EN.ngos.services).toHaveLength(ZH.ngos.services.length);
		expect(EN.students.stages).toHaveLength(ZH.students.stages.length);
		expect(EN.students.tracks).toHaveLength(ZH.students.tracks.length);
		expect(EN.students.support).toHaveLength(ZH.students.support.length);
		expect(EN.faq.items).toHaveLength(ZH.faq.items.length);
		expect(EN.partners.ways).toHaveLength(ZH.partners.ways.length);

		render(<CommonGoodCampaignPage />, { locale: "en" });
		const campaignText = Array.from(
			document.querySelectorAll(
				".hs24-hero-wrap, .hs24-section, .hs24-footer",
			),
		)
			.map((el) => el.textContent ?? "")
			.join("\n");
		expect(campaignText).not.toMatch(/[\u4e00-\u9fff]/);
	});

	it("generateMetadata：输出双语 canonical / hreflang 与 OpenGraph", async () => {
		vi.stubEnv("NEXT_PUBLIC_WEB_BASE_URL", SITE_ORIGIN);

		const zhMeta = await generateMetadata({
			params: Promise.resolve({ locale: "zh-CN" }),
		});
		expect(zhMeta.title).toBe(ZH.meta.title);
		expect(zhMeta.description).toBe(ZH.meta.description);
		expect(zhMeta.alternates).toEqual({
			canonical: `${SITE_ORIGIN}${CAMPAIGN_PATH}`,
			languages: {
				"zh-CN": `${SITE_ORIGIN}${CAMPAIGN_PATH}`,
				en: `${SITE_ORIGIN}/en${CAMPAIGN_PATH}`,
			},
		});

		const enMeta = await generateMetadata({
			params: Promise.resolve({ locale: "en" }),
		});
		expect(enMeta.title).toBe(EN.meta.title);
		expect(enMeta.openGraph?.url).toBe(`${SITE_ORIGIN}/en${CAMPAIGN_PATH}`);
	});
});
