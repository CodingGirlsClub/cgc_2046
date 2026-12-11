"use client";

import type { ReactNode } from "react";
import { useTranslations } from "next-intl";
import { Link } from "@/i18n/navigation";
import SiteHeader from "@/components/site-header";
import { rawArray } from "@/components/hackerstart-1024/raw-array";
import "@/components/hackerstart-1024/hackerstart-1024.css";

/**
 * CGC 公益赋能计划 · Design & FDE 专题页（/hackerstart-common-good）。
 *
 * 九段信息架构：
 *   ① Hero（倡导定位 + 三入口）→ ② 为什么发起 → ③ 给公益组织：设计咨询与 FDE 交付
 *   → ④ 面向全国大学生：招募与培养 → ⑤ 运行节奏 → ⑥ 常见问题
 *   → ⑦ 我们是谁（可查证十年）→ ⑧ 导师与伙伴支持 → ⑨ 留存位（公众号）→ footer
 *
 * 复用既有 campaign 视觉 token（hackerstart-1024.css），纯静态双语渲染，
 * 全部 UI 文案均落在 messages/{zh-CN,en}.json 的 commonGood 命名空间。
 */

const PARTNER_EMAIL = "partners@codingirlsclub.com";
const INITIATIVE_PATH = "/initiatives/hackerstart-common-good";
const STAGE_TONES = ["pink", "mint", "solid"] as const;
const TIMELINE_KEYS = ["recruit", "train", "deliver"] as const;
const WAVE = [12, 20, 28, 36, 48, 36, 60, 48, 72, 60, 84, 72, 100, 84, 68, 52, 36, 24];

const richTags = {
	em: (chunks: ReactNode) => <em>{chunks}</em>,
};

export default function CommonGoodCampaignPage() {
	const t = useTranslations("commonGood");
	const pillars = rawArray<string>(t.raw("hero.pillars"));
	const ngoServices = rawArray<{ t: string; en: string; d: string }>(
		t.raw("ngos.services"),
	);
	const stages = rawArray<{ step: string; t: string; d: string }>(
		t.raw("students.stages"),
	);
	const tracks = rawArray<{
		t: string;
		en: string;
		badge?: string;
		one: string;
		fit: string;
	}>(t.raw("students.tracks"));
	const support = rawArray<string>(t.raw("students.support"));
	const faqs = rawArray<{ q: string; a: string }>(t.raw("faq.items"));
	const stats = rawArray<{ v: string; l: string }>(t.raw("who.stats"));
	const endorse = rawArray<{ text: string; url?: string }>(
		t.raw("who.endorse"),
	);
	const partnerWays = rawArray<{ t: string; d: string }>(
		t.raw("partners.ways"),
	);

	return (
		<main className="hs24-root">
			<SiteHeader active="campaign" />

			{/* ① Hero */}
			<div className="hs24-hero-wrap">
				<div className="hs24-container">
					<section className="hs24-hero" aria-labelledby="cg-hero-title">
						<p className="hs24-hero__eyebrow">{t("hero.eyebrow")}</p>
						<span className="hs24-hero__slogan">{t("hero.slogan")}</span>
						<h1 className="hs24-hero__title" id="cg-hero-title">
							{t("hero.title")}
						</h1>
						<p className="hs24-hero__sub">{t("hero.sub")}</p>
						<p className="hs24-hero__nums">
							{pillars.map((item) => (
								<span key={item}>{item}</span>
							))}
						</p>
						<div className="hs24-hero__cta">
							<a href="#cg-students" className="hs24-cta--white">
								{t("hero.ctaStudents")}
							</a>
							<a href="#cg-ngos" className="hs24-cta--outline">
								{t("hero.ctaNgos")}
							</a>
							<a href="#cg-partners" className="hs24-cta--outline">
								{t("hero.ctaPartners")}
							</a>
						</div>
						<div className="hs24-wave" aria-hidden="true">
							{WAVE.map((height, index) => (
								<i key={index} style={{ height: `${height}%` }} />
							))}
						</div>
					</section>
				</div>
			</div>

			{/* ② 为什么发起 */}
			<section className="hs24-section" aria-labelledby="cg-why-title">
				<div className="hs24-container">
					<div className="hs24-badge-row">
						<span className="hs24-badge">{t("why.badge")}</span>
						<span className="hs24-badge-label">{t("why.label")}</span>
					</div>
					<h2 className="hs24-title" id="cg-why-title">
						{t.rich("why.title", richTags)}
					</h2>
					<p className="hs24-lead">{t("why.lead")}</p>
				</div>
			</section>

			{/* ③ 面向公益组织：设计服务咨询与 FDE 落地 */}
			<section
				className="hs24-section"
				id="cg-ngos"
				aria-labelledby="cg-ngos-title"
			>
				<div className="hs24-container">
					<div className="hs24-badge-row">
						<span className="hs24-badge hs24-badge--mint">
							{t("ngos.badge")}
						</span>
						<span className="hs24-badge-label">{t("ngos.label")}</span>
					</div>
					<h2 className="hs24-title" id="cg-ngos-title">
						{t.rich("ngos.title", richTags)}
					</h2>
					<p className="hs24-lead">{t("ngos.lead")}</p>
					<div className="hs24-cap3">
						{ngoServices.map((service, index) => (
							<div key={service.t} className="hs24-tile">
								<div className="hs24-tile__t">
									<span className="hs24-tile__n">{index + 1}</span>
									{service.t}
									<small>{service.en}</small>
								</div>
								<div className="hs24-tile__d">{service.d}</div>
							</div>
						))}
					</div>
					<a href={`mailto:${PARTNER_EMAIL}`} className="hs24-cta--rose">
						{t("ngos.cta")}
					</a>
					<p className="hs24-cta-note">{t("ngos.ctaNote")}</p>
				</div>
			</section>

			{/* ④ 面向全国大学生：招募、培养与公益实战 */}
			<section
				className="hs24-section"
				id="cg-students"
				aria-labelledby="cg-students-title"
			>
				<div className="hs24-container">
					<div className="hs24-badge-row">
						<span className="hs24-badge">{t("students.badge")}</span>
						<span className="hs24-badge-label">{t("students.label")}</span>
					</div>
					<h2 className="hs24-title" id="cg-students-title">
						{t.rich("students.title", richTags)}
					</h2>
					<p className="hs24-lead">{t("students.lead")}</p>

					<div className="hs24-formula">
						{stages.map((stage, index) => (
							<div
								key={stage.t}
								className={`hs24-fcell hs24-fcell--${STAGE_TONES[index] ?? "pink"}`}
							>
								<div className="hs24-fcell__v">{stage.step}</div>
								<div className="hs24-fcell__l">
									{stage.t} · {stage.d}
								</div>
							</div>
						))}
					</div>

					<p className="hs24-sub">{t("students.tracksTitle")}</p>
					<div className="hs24-cap3">
						{tracks.map((track, index) => (
							<div
								key={track.t}
								className={`hs24-tile${track.badge ? " hs24-tile--featured" : ""}`}
							>
								<div className="hs24-tile__t">
									<span className="hs24-tile__n">{index + 1}</span>
									{track.t}
									{track.badge ? (
										<span className="hs24-tile__badge">{track.badge}</span>
									) : null}
									<small>{track.en}</small>
								</div>
								<div className="hs24-tile__d">{track.one}</div>
								<div className="hs24-tile__d hs24-tile__d--fit">
									{track.fit}
								</div>
							</div>
						))}
					</div>

					<div className="hs24-tile hs24-cohort">
						<span className="hs24-cohort__status">
							{t("students.cohortStatus")}
						</span>
						<span className="hs24-cohort__name">
							{t("students.cohortName")}
						</span>
						<span className="hs24-cohort__note">
							{t("students.cohortNote")}
						</span>
						<span className="hs24-cohort__spacer" />
						<Link
							href={INITIATIVE_PATH}
							className="hs24-cta--rose hs24-cta--flush"
						>
							{t("students.cta")}
						</Link>
					</div>

					<div className="hs24-endorse">
						{support.map((item) => (
							<span key={item}>{item}</span>
						))}
					</div>
					<p className="hs24-cta-note">{t("students.ctaNote")}</p>
				</div>
			</section>

			{/* ⑤ 运行节奏 */}
			<section className="hs24-section" aria-labelledby="cg-timeline-title">
				<div className="hs24-container">
					<div className="hs24-badge-row">
						<span className="hs24-badge">{t("timeline.badge")}</span>
						<span className="hs24-badge-label">{t("timeline.label")}</span>
					</div>
					<h2 className="hs24-title" id="cg-timeline-title">
						{t.rich("timeline.title", richTags)}
					</h2>
					<div className="hs24-timeline">
						{TIMELINE_KEYS.map((key, index) => (
							<div
								key={key}
								className={`hs24-tl__item${index === 0 ? " hs24-tl__item--start" : ""}`}
							>
								<div className="hs24-tl__t">{t(`timeline.${key}.t`)}</div>
								<div className="hs24-tl__d">{t(`timeline.${key}.d`)}</div>
							</div>
						))}
					</div>
				</div>
			</section>

			{/* ⑥ 常见问题 */}
			<section className="hs24-section" aria-labelledby="cg-faq-title">
				<div className="hs24-container">
					<div className="hs24-badge-row">
						<span className="hs24-badge">{t("faq.badge")}</span>
						<span className="hs24-badge-label">{t("faq.label")}</span>
					</div>
					<h2 className="hs24-title" id="cg-faq-title">
						{t.rich("faq.title", richTags)}
					</h2>
					<div className="hs24-faq">
						{faqs.map((item) => (
							<details key={item.q}>
								<summary>{item.q}</summary>
								<p>{item.a}</p>
							</details>
						))}
					</div>
				</div>
			</section>

			{/* ⑦ 我们是谁 */}
			<section className="hs24-section" aria-labelledby="cg-who-title">
				<div className="hs24-container">
					<div className="hs24-badge-row">
						<span className="hs24-badge">{t("who.badge")}</span>
						<span className="hs24-badge-label">{t("who.label")}</span>
					</div>
					<h2 className="hs24-title" id="cg-who-title">
						{t.rich("who.title", richTags)}
					</h2>
					<p className="hs24-lead">{t("who.lead")}</p>
					<div className="hs24-stats">
						{stats.map((stat) => (
							<div key={stat.l} className="hs24-stat">
								<div className="hs24-stat__v">{stat.v}</div>
								<div className="hs24-stat__l">{stat.l}</div>
							</div>
						))}
					</div>
					<p className="hs24-stats__cap">{t("who.statsCap")}</p>
					<div className="hs24-endorse">
						{endorse.map((item) =>
							item.url ? (
								<a
									key={item.text}
									href={item.url}
									target="_blank"
									rel="noopener noreferrer"
								>
									{item.text} ↗
								</a>
							) : (
								<span key={item.text}>{item.text}</span>
							),
						)}
					</div>
					<div className="hs24-lever">{t("who.lever")}</div>
				</div>
			</section>

			{/* ⑧ 导师与伙伴支持 */}
			<section
				className="hs24-section"
				id="cg-partners"
				aria-labelledby="cg-partners-title"
			>
				<div className="hs24-section__corner" aria-hidden="true" />
				<div className="hs24-container">
					<div className="hs24-badge-row">
						<span className="hs24-badge hs24-badge--mint">
							{t("partners.badge")}
						</span>
						<span className="hs24-badge-label">{t("partners.label")}</span>
					</div>
					<h2 className="hs24-title" id="cg-partners-title">
						{t.rich("partners.title", richTags)}
					</h2>
					<p className="hs24-lead">{t("partners.lead")}</p>
					<div className="hs24-openqs">
						{partnerWays.map((way) => (
							<div key={way.t} className="hs24-openq">
								<div className="hs24-openq__t">{way.t}</div>
								<div className="hs24-openq__d">{way.d}</div>
							</div>
						))}
					</div>
					<a href={`mailto:${PARTNER_EMAIL}`} className="hs24-cta--rose">
						{t("partners.cta")}
					</a>
					<p className="hs24-cta-note">{t("partners.ctaNote")}</p>
				</div>
			</section>

			{/* ⑨ 留存位：公众号关注 */}
			<section className="hs24-section" aria-label={t("follow.title")}>
				<div className="hs24-container">
					<div className="hs24-follow">
						<div className="hs24-follow__row">
							<img
								className="hs24-follow__qr"
								src="/hackerstart-1024/cgc-wechat-qr-430.jpg"
								alt={t("follow.qr")}
								width={104}
								height={104}
							/>
							<div className="hs24-follow__copy">
								<div className="hs24-follow__t">{t("follow.title")}</div>
								<div className="hs24-follow__d">{t("follow.desc")}</div>
							</div>
						</div>
						<div className="hs24-follow__tag">{t("hashtag")}</div>
					</div>
				</div>
			</section>

			<footer className="hs24-footer">
				<div className="hs24-container hs24-footer__inner">
					<span>
						{t("footer.org")}
						<br />
						<a href="#cg-students">{t("footer.students")}</a>
					</span>
					<b>{t("hashtag")}</b>
				</div>
			</footer>
		</main>
	);
}
