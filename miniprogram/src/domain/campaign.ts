/**
 * campaign 页（R19，微信端专属）与发现页入口卡的落地动作单源：三入口跳转目标、
 * 品牌邮箱复制。文案与内容留在页面（静态营销页），判据与调起落在本模块——小程序
 * 没有页面渲染测试，逻辑必须下沉 domain（AGENTS.md）。
 *
 * Taro 作为参数注入（同 domain/entry 的两条启动路径）：纯函数测试打不到「谁按哪个
 * 入口调了什么」。
 */

import { buildInitiativeSharePath } from './share-route'
import { pageRegistered, type RoutePlatform } from './platform-pages'

/**
 * campaign 落地 Initiative：slug 由上线检查单（plan R16）创建，发布后不可改
 * （ADR-0014）——集中在这里，改一处即可。
 */
export const CAMPAIGN_INITIATIVE_SLUG = 'hackerstart-common-good'


/** campaign 页自身（发现页入口卡的落点；页清单登记见 src/domain/platform-pages.ts） */
export const CAMPAIGN_PAGE_PATH = '/pages/campaign/index'

/** 发现页 campaign 入口卡：本端注册了 campaign 页才显示（tt 未注册，显示即死链） */
export function campaignEntryVisible(platform: RoutePlatform): boolean {
  return pageRegistered(CAMPAIGN_PAGE_PATH, platform)
}

/** 品牌合作邮箱出口：小红书规范 2.5 禁止站外联系方式（邮箱属之），小红书端整卡不渲染 */
export function campaignBrandContactVisible(platform: RoutePlatform): boolean {
  return platform !== 'xhs'
}

/** 品牌合作收件邮箱（与 web 端 R3 的 mailto 同址；小程序出口 = 复制而非 mailto） */
export const CAMPAIGN_BRAND_EMAIL = 'partners@codingirlsclub.com'

/** 三入口定死：大学生报名 / 行业导师与共建伙伴 / 公益组织与伙伴共建 */
export type CampaignEntryKey = 'join' | 'mentor' | 'brand'

/**
 * 入口跳转目标；null = 无页面可跳，走页内复制共建邮箱。
 *
 * 导师入口不再复用 Hacker Start 1024 的志愿者招募流（那条流只有场次主理人 /
 * 教程研究员 / 活动教练三个职位，没有公益项目导师）；web 宣传页的「导师与伙伴
 * 支持」出口同为共建邮箱，这里保持同一收件口。
 */
export function campaignEntryUrl(key: CampaignEntryKey): string | null {
  switch (key) {
    case 'join': return buildInitiativeSharePath(CAMPAIGN_INITIATIVE_SLUG)
    case 'mentor':
    case 'brand': return null
  }
}

/** 注入面：只取用到的三个方法（真 Taro 结构兼容，测试可传假实现） */
export interface CampaignTaro {
  navigateTo: (option: { url: string }) => unknown
  setClipboardData: (option: { data: string }) => Promise<unknown>
  showToast: (option: { title: string; icon: 'none' }) => unknown
}

/** 发现页入口卡 → campaign 页 */
export function openCampaignPage(taro: CampaignTaro): void {
  void taro.navigateTo({ url: CAMPAIGN_PAGE_PATH })
}

/**
 * 三入口的唯一落地口：join 走 navigateTo；mentor / brand 复制共建邮箱。
 *
 * 小程序没有 web-view 业务域名，对外出口 = 剪贴板（先例 pages/openclacky）：
 * 复制成功由平台自带「内容已复制」toast，只有失败才自己提示。
 */
export function openCampaignEntry(taro: CampaignTaro, key: CampaignEntryKey): void {
  const url = campaignEntryUrl(key)
  if (url) {
    void taro.navigateTo({ url })
    return
  }
  void taro.setClipboardData({ data: CAMPAIGN_BRAND_EMAIL }).catch(() => {
    taro.showToast({ title: '复制失败，请手动记录', icon: 'none' })
  })
}
