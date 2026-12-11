import { useCallback, useMemo, useRef, useState } from 'react'
import { Button, Image, Input, ScrollView, Text, View } from '@tarojs/components'
import Taro, { useDidHide, useDidShow, useUnload } from '@tarojs/taro'
import { api } from '@/api'
import { getPublicInitiatives } from '@/api/initiatives'
import { buildInitiativeSharePath } from '@/domain/share-route'
import { campaignEntryVisible, openCampaignPage } from '@/domain/campaign'
import { currentPlatform } from '@/platform'
import { AppTabBar } from '@/components/AppTabBar'
import { PageState } from '@/components/PageState'
import type { CatalogItem, PublicInitiativeCard } from '@/domain/models'
import { enrollmentBadgeText, scheduleText } from '@/domain/format'
import { filterInitiatives, initiativeCardStatusText } from '@/domain/initiative'
import { debounce } from '@/domain/debounce'
import styles from './index.module.css'
import flameLogo from '@/assets/brand/cgc-flame.png'

const policyText: Record<CatalogItem['enrollmentPolicy'], string> = {
  open: '开放报名',
  request: '需审批',
  invite_only: '仅邀请'
}

export default function DiscoverPage() {
  const [items, setItems] = useState<CatalogItem[]>([])
  const [keyword, setKeyword] = useState('')
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [isVisitor, setIsVisitor] = useState(true)
  const [initiatives, setInitiatives] = useState<PublicInitiativeCard[]>([])
  const [initiativesLoading, setInitiativesLoading] = useState(true)
  const [initiativesError, setInitiativesError] = useState('')
  const initiativeRequestSeq = useRef(0)

  const keywordRef = useRef('')
  const requestSeq = useRef(0)

  // #355 P2-10：搜索服务端化——keyword 进 getCatalog 的 title ilike filter，
  // 不再前端过滤（Catalog first:50 封顶时第 51 条永远搜不到的契约性缺陷）。
  // requestSeq 丢弃过期响应：旧请求晚于新请求返回时不覆盖列表。
  const load = useCallback(async (kw: string) => {
    const seq = ++requestSeq.current
    setLoading(true)
    setError('')
    try {
      const [catalog, session] = await Promise.all([
        api.getCatalog(kw),
        api.getSession()
      ])
      if (seq !== requestSeq.current) return
      setItems(catalog)
      setIsVisitor(!session.user)
    } catch (reason) {
      if (seq !== requestSeq.current) return
      setError(reason instanceof Error ? reason.message : '暂时无法加载公开内容')
    } finally {
      if (seq === requestSeq.current) setLoading(false)
    }
  }, [])

  const loadInitiatives = useCallback(async () => {
    const seq = ++initiativeRequestSeq.current
    setInitiativesLoading(true)
    setInitiativesError('')
    try {
      const result = await getPublicInitiatives()
      if (seq === initiativeRequestSeq.current) setInitiatives(result)
    } catch (reason) {
      if (seq === initiativeRequestSeq.current) setInitiativesError(reason instanceof Error ? reason.message : '倡导活动加载失败')
    } finally {
      if (seq === initiativeRequestSeq.current) setInitiativesLoading(false)
    }
  }, [])

  // 击键防抖 300ms，停顿后才发服务端搜索；页面隐藏时丢弃挂起的触发
  const debouncedSearch = useMemo(() => debounce((kw: string) => { void load(kw) }, 300), [load])

  useDidShow(() => { void load(keywordRef.current); void loadInitiatives() })
  const invalidateRequests = () => {
    debouncedSearch.cancel()
    requestSeq.current++
    initiativeRequestSeq.current++
  }
  useDidHide(invalidateRequests)
  useUnload(invalidateRequests)

  const events = items.filter(({ kind }) => kind === 'event')
  const courses = items.filter(({ kind }) => kind === 'course')
  // 阶段5：倡导活动随关键词即时收敛（客户端过滤，不发请求；同 web 卡片字段口径）
  const visibleInitiatives = filterInitiatives(initiatives, keyword)

  const openDetail = ({ id, kind }: CatalogItem) => {
    Taro.navigateTo({ url: `/pages/event-detail/index?id=${id}&kind=${kind}` })
  }

  return (
    <View className={styles.page}>
      <ScrollView className={styles.scroll} scrollY>
        <View className={styles.hero}>
          <View className={styles.brandLockup}>
            <Image className={styles.brandMark} src={flameLogo} mode='aspectFit' />
            <Text className={styles.brandName}>程序媛汇 <Text className={styles.brandYear}>2046</Text></Text>
          </View>
          <Text className={styles.title} data-testid='page-title'>发现</Text>
          <Text className={styles.subtitle}>找到下一场活动，认识一起成长的人。</Text>
          <View className={styles.searchBox}>
            <Input
              className={styles.searchInput}
              placeholder='搜索活动、课程'
              value={keyword}
              onInput={(event) => {
                const value = event.detail.value
                setKeyword(value)
                keywordRef.current = value
                requestSeq.current++
                debouncedSearch(value)
              }}
            />
          </View>
        </View>

        {/* R19 入口：入口可见 = 本端注册了 campaign 页（单源 platform-pages，advisor-plans/010
            起微信 + 小红书，tt 不注册）——否则裁剪端上是一条死链（且文案会撞零导流扫描）。 */}
        {campaignEntryVisible(currentPlatform()) && (
          <View className={styles.campaignCard} data-testid='campaign-entry' onClick={() => openCampaignPage(Taro)}>
            <Text className={styles.campaignKicker}>公益赋能 · DESIGN &amp; FDE</Text>
            <Text className={styles.campaignTitle}>CGC 公益赋能计划</Text>
            <Text className={styles.campaignDesc}>全国招募培养大学生，为公益组织交付设计咨询与 FDE 真实项目</Text>
            <View className={styles.campaignFoot}>
              <Text className={styles.campaignMeta}>设计咨询 · FDE · 公益实战</Text>
              <Text className={styles.campaignArrow}>›</Text>
            </View>
          </View>
        )}

        {isVisitor && !loading && (
          <View className={styles.visitor} data-testid='visitor-state'>
            <View>
              <Text className={styles.visitorTitle}>先逛逛，登录后可报名</Text>
              <Text className={styles.visitorText}>手机号快捷登录，不需要设置密码。</Text>
            </View>
            <Button className={styles.loginButton} size='mini' onClick={() => Taro.navigateTo({ url: '/pages/login/index' })}>
              去登录
            </Button>
          </View>
        )}

        <View className={styles.content}>
            {initiativesLoading ? <PageState kind='loading' message='正在加载倡导活动' /> : initiativesError ? <PageState kind='error' message={initiativesError} onRetry={() => void loadInitiatives()} /> : visibleInitiatives.length === 0 ? <PageState kind='empty' message={keyword ? '没有匹配的倡导活动' : '暂时还没有公开倡导活动'} /> : (
              <View className={styles.section}>
                <View className={styles.sectionHeader}>
                  <Text className={styles.sectionTitle}>倡导活动</Text>
                  <Text className={styles.sectionMeta}>{visibleInitiatives.length} 个</Text>
                </View>
                {visibleInitiatives.map((initiative) => (
                  <View
                    key={initiative.id}
                    className={`${styles.contentCard} ${styles.initiativeCard}`}
                    onClick={() => Taro.navigateTo({ url: buildInitiativeSharePath(initiative.slug) })}
                  >
                    <View className={styles.cardTop}><Text className={styles.kind}>INITIATIVE</Text><Text className={styles.policy}>{initiativeCardStatusText(initiative.status)}</Text></View>
                    <Text className={styles.cardTitle}>{initiative.name}</Text>
                    <Text className={styles.cardMeta}>{initiative.hashtag || ''}</Text>
                    {initiative.windowStartsAt ? (
                      <Text className={styles.cardWindow}>{scheduleText(initiative.windowStartsAt, initiative.windowEndsAt)}</Text>
                    ) : null}
                    {initiative.description ? <Text className={styles.cardDesc}>{initiative.description}</Text> : null}
                    <Text className={styles.arrow}>→</Text>
                  </View>
                ))}
              </View>
            )}

        </View>

        {loading ? (
          <PageState kind='loading' />
        ) : error ? (
          <PageState kind='error' message={error} onRetry={() => void load(keywordRef.current)} />
        ) : items.length === 0 ? (
          <PageState kind='empty' message={keyword ? '换个关键词试试' : '还没有公开活动或课程'} />
        ) : (
          <View className={styles.content}>
            <View className={styles.section}>
              <View className={styles.sectionHeader}>
                <Text className={styles.sectionTitle}>即将开始的活动</Text>
                <Text className={styles.sectionMeta}>{events.length} 场</Text>
              </View>
              {events.map((item) => (
                <View
                  key={item.id}
                  className={styles.contentCard}
                  data-testid={`event-card-${item.id}`}
                  onClick={() => openDetail(item)}
                >
                  <View className={styles.cardTop}>
                    <Text className={styles.kind}>EVENT</Text>
                    <Text className={styles.policy}>{policyText[item.enrollmentPolicy]}</Text>
                  </View>
                  <Text className={styles.cardTitle}>{item.title}</Text>
                  <Text className={styles.cardMeta}>{enrollmentBadgeText[item.enrollmentBadge]}</Text>
                  <Text className={styles.arrow}>→</Text>
                </View>
              ))}
            </View>

            <View className={styles.section}>
              <View className={styles.sectionHeader}>
                <Text className={styles.sectionTitle}>推荐 Course</Text>
                <Text className={styles.sectionMeta}>{courses.length} 门</Text>
              </View>
              {courses.map((item) => (
                <View key={item.id} className={styles.courseCard} onClick={() => openDetail(item)}>
                  <View>
                    <Text className={styles.kind}>COURSE</Text>
                    <Text className={styles.cardTitle}>{item.title}</Text>
                    <Text className={styles.cardMeta}>{policyText[item.enrollmentPolicy]}</Text>
                  </View>
                  <Text className={styles.courseArrow}>›</Text>
                </View>
              ))}
            </View>
          </View>
        )}
      </ScrollView>
      <AppTabBar selected='discover' />
    </View>
  )
}
