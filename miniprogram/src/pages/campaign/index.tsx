import { Button, Text, View } from '@tarojs/components'
import Taro from '@tarojs/taro'
import { CAMPAIGN_BRAND_EMAIL, campaignBrandContactVisible, openCampaignEntry } from '@/domain/campaign'
import { currentPlatform } from '@/platform'
import styles from './index.module.css'

/**
 * campaign 宣传页（微信 + 小红书；tt 不注册，见 src/domain/platform-pages.ts）。
 * 承载「CGC 公益赋能计划 · Design & FDE」倡导：全国招募并培养大学生，
 * 为公益组织提供设计服务咨询与 FDE 前线工程落地。
 * 小红书端不渲染邮箱出口（规范 2.5 禁止站外联系方式），文案严守零导流禁词。
 */

const brandContactVisible = campaignBrandContactVisible(currentPlatform())

const TIMELINE = [
  { title: '全国招募与需求征集', detail: '开放大学生报名，同步征集公益组织真实项目需求' },
  { title: '集中培养与团队匹配', detail: '完成 Design × FDE 训练营，组队匹配公益组织与导师' },
  { title: '驻点共创与公开交付', detail: '深入公益一线完成设计开发部署、交接验收与公开 Demo' }
]

export default function CampaignPage() {
  return (
    <View className={styles.page}>
      <View className={styles.hero}>
        <Text className={styles.brand}>程序媛汇 · <Text className={styles.brandAccent}>公益赋能倡导</Text></Text>
        <Text className={styles.title} data-testid='campaign-title'>CGC 公益赋能计划 · Design &amp; FDE</Text>
        <Text className={styles.subtitle}>全国招募并培养大学生，为公益组织交付设计服务咨询与 FDE 真实项目</Text>
        <Text className={styles.slogan}>Design Consulting × FDE · 让设计与工程抵达公益一线</Text>
        <View className={styles.numbers}>
          <Text className={styles.number}><Text className={styles.numberValue}>设计咨询</Text> 服务蓝图与体验</Text>
          <Text className={styles.number}><Text className={styles.numberValue}>FDE</Text> 前线工程落地</Text>
          <Text className={styles.number}><Text className={styles.numberValue}>全国高校</Text> 培养与实战</Text>
        </View>
        <View className={styles.ctaRow}>
          <View className={styles.cta} data-testid='campaign-hero-join' onClick={() => openCampaignEntry(Taro, 'join')}>
            <Text className={styles.ctaText}>大学生报名</Text>
          </View>
          {brandContactVisible && (
            <View className={`${styles.cta} ${styles.ctaGhost}`} data-testid='campaign-hero-mentor' onClick={() => openCampaignEntry(Taro, 'mentor')}>
              <Text className={styles.ctaTextGhost}>成为行业导师</Text>
            </View>
          )}
        </View>
      </View>

      <View className={styles.body}>
        <Text className={styles.sectionTitle}>参与方式<Text className={styles.sectionEn}>{brandContactVisible ? 'THREE WAYS IN' : 'ONE WAY IN'}</Text></Text>

        <View className={`${styles.card} ${styles.cardBorder}`} data-testid='campaign-entry-join' onClick={() => openCampaignEntry(Taro, 'join')}>
          <View className={styles.cardTop}>
            <Text className={styles.kicker}>JOIN</Text>
            <Text className={styles.arrow}>›</Text>
          </View>
          <Text className={styles.cardTitle}>全国大学生报名与培养</Text>
          <Text className={styles.cardDesc}>面向全国高校不限专业招募。先参加 Design × FDE 系统训练营，再组队进入公益组织交付真实可用的设计与数字化项目。</Text>
        </View>

        {brandContactVisible && (
          <View className={`${styles.card} ${styles.cardBorder}`} data-testid='campaign-entry-mentor' onClick={() => openCampaignEntry(Taro, 'mentor')}>
            <View className={styles.cardTop}>
              <Text className={styles.kicker}>MENTOR</Text>
              <Text className={styles.arrow}>›</Text>
            </View>
            <Text className={styles.cardTitle}>成为行业导师与共建伙伴</Text>
            <Text className={styles.cardDesc}>欢迎一线设计师、产品经理与 FDE 工程师担任项目导师，每周 1–2 小时参与需求把关、架构评审与交付护航。</Text>
            <View className={styles.brandRow}>
              <Text className={styles.brandEmail} data-testid='campaign-mentor-email'>{CAMPAIGN_BRAND_EMAIL}</Text>
              <Button className={styles.copyButton} size='mini' data-testid='campaign-copy-mentor-email'>复制邮箱</Button>
            </View>
            <Text className={styles.cardNote}>导师与伙伴共建统一通道 · 48 小时内回复</Text>
          </View>
        )}

        {/* 公益组织需求对接与伙伴共建：出口 = 复制邮箱（小红书端整卡不渲染，遵循规范 2.5） */}
        {brandContactVisible && (
          <View className={`${styles.card} ${styles.cardBorder}`} data-testid='campaign-entry-brand'>
            <View className={styles.cardTop}>
              <Text className={styles.kicker}>PARTNERSHIP</Text>
            </View>
            <Text className={styles.cardTitle}>公益组织需求对接与伙伴共建</Text>
            <Text className={styles.cardDesc}>欢迎一线公益组织提交服务设计与 FDE 数字化落地需求，也欢迎基金会、高校与科技伙伴以课题或资源形式共建。</Text>
            <View className={styles.brandRow}>
              <Text className={styles.brandEmail} data-testid='campaign-brand-email'>{CAMPAIGN_BRAND_EMAIL}</Text>
              <Button className={styles.copyButton} size='mini' data-testid='campaign-copy-email' onClick={() => openCampaignEntry(Taro, 'brand')}>复制邮箱</Button>
            </View>
            <Text className={styles.cardNote}>48 小时内回复 · 公益组织项目需求与伙伴共建统一通道</Text>
          </View>
        )}

        <Text className={styles.sectionTitle}>项目运行节奏<Text className={styles.sectionEn}>TIMELINE</Text></Text>
        <View className={styles.card}>
          {TIMELINE.map((node, index) => (
            <View key={node.title} className={styles.step} data-testid={`campaign-timeline-${index + 1}`}>
              <Text className={styles.stepIndex}>{index + 1}</Text>
              <Text className={styles.stepText}><Text className={styles.stepTitle}>{node.title}</Text> · {node.detail}</Text>
            </View>
          ))}
        </View>

        <Text className={styles.sectionTitle}>十年社区，可以被查证的十年<Text className={styles.sectionEn}>RECOGNITION</Text></Text>
        <View className={styles.card}>
          <Text className={styles.cardDesc}>程序媛汇（Coding Girls Club）· 2016 年成立 · 中国首个女性编程社区（社会企业）。</Text>
          <Text className={styles.cardDesc}>2016-2025 历史累计：10 城 · 45+ 场工作坊 · 4,000+ 学员 · 阅读 2,000 万+。</Text>
          <Text className={styles.cardDesc}>ICSE CHASE 2021（IEEE）论文收录 · 联合国开发计划署「科技与慈善」案例 · 中国日报 / 环球时报 / CGTN 报道——均可公开检索。</Text>
          <Text className={styles.lever}>把设计与工程能力带向更广阔的公益一线。</Text>
        </View>
      </View>
    </View>
  )
}
