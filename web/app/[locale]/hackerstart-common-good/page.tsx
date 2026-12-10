import type { Metadata } from "next";
import { getTranslations } from "next-intl/server";
import { localizedUrl, pageAlternates } from "@/lib/seo";
import CommonGoodCampaignPage from "@/components/hackerstart-common-good/campaign-page";

/**
 * /hackerstart-common-good 路由（公开可索引）：
 * CGC 公益赋能计划 · Design & FDE 倡导专题页。
 *
 * server wrapper 负责导出 generateMetadata（canonical/hreflang 走 pageAlternates）。
 */
type PageProps = {
	params: Promise<{ locale: string }>;
};

export async function generateMetadata({
	params,
}: PageProps): Promise<Metadata> {
	const { locale } = await params;
	const t = await getTranslations({ locale, namespace: "commonGood.meta" });
	const title = t("title");
	const description = t("description");

	return {
		title,
		description,
		alternates: pageAlternates("/hackerstart-common-good", locale),
		openGraph: {
			title,
			description,
			type: "website",
			url: localizedUrl("/hackerstart-common-good", locale),
		},
	};
}

export default function Page() {
	return <CommonGoodCampaignPage />;
}
