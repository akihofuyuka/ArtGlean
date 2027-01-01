import PhotoSwipe, { type SlideData } from 'photoswipe'
import { watch } from 'vue'
import { toast } from 'vue-sonner'
import { copyTextToClipboard, registerBackHandler } from '@/composables/useAndroidBack'
import { useAppStore } from '@/stores/app'
import { useDownloadsStore } from '@/stores/downloads'
import { useFilterStore } from '@/stores/filter'
import type { DownloadedMediaRecord } from '@/types/download'
import type { ArtworkItem } from '@/types/media'

/**
 * Builds a lightweight WebP lightbox preview URL through `artglean-img`.
 * (Downloading still fetches the true lossless `originalUrl`.)
 */
function buildLightboxImageUrl(
  platform: 'bilibili' | 'x',
  originalUrl: string,
  thumbUrl: string | undefined,
  proxyFn: (u?: string) => string | undefined,
): string {
  if (platform === 'bilibili') {
    const base = originalUrl.split('@')[0]
    const highPreview = `${base}@1280w.webp`
    return proxyFn(highPreview) ?? highPreview
  }
  try {
    const parsed = new URL(originalUrl)
    const isMobile = typeof window !== 'undefined' && window.innerWidth < 768
    parsed.searchParams.set('format', 'webp')
    parsed.searchParams.set('name', isMobile ? 'medium' : 'large')
    const url = parsed.toString()
    return proxyFn(url) ?? url
  } catch {
    const fallback = thumbUrl || originalUrl
    return proxyFn(fallback) ?? fallback
  }
}

function buildSavedThumbUrl(
  item: DownloadedMediaRecord,
  proxyFn: (u?: string) => string | undefined,
): string {
  if (item.platform === 'bilibili') {
    const base = item.originalUrl.split('@')[0]
    return proxyFn(`${base}@640w.webp`) ?? `${base}@640w.webp`
  }
  try {
    const parsed = new URL(item.originalUrl)
    parsed.searchParams.set('format', 'webp')
    parsed.searchParams.set('name', 'small')
    return proxyFn(parsed.toString()) ?? parsed.toString()
  } catch {
    return proxyFn(item.originalUrl) ?? item.originalUrl
  }
}

function formatPublishedAt(ts?: number): string {
  if (!ts) return ''
  return new Date(ts * 1000).toLocaleString('zh-CN', {
    hour12: false,
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })
}

const ICON_DOWNLOAD =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>'
const ICON_CHECK =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>'
const ICON_EYE_OFF =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9.88 9.88a3 3 0 1 0 4.24 4.24"/><path d="M10.73 5.08A10.43 10.43 0 0 1 12 5c7 0 10 7 10 7a13.16 13.16 0 0 1-1.67 2.68"/><path d="M6.61 6.61A13.526 13.526 0 0 0 2 12s3 7 10 7a9.74 9.74 0 0 0 5.39-1.61"/><line x1="2" y1="2" x2="22" y2="22"/></svg>'
const ICON_EYE =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7Z"/><circle cx="12" cy="12" r="3"/></svg>'
const ICON_LINK =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>'
const ICON_TEXT =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 6.1H3"/><path d="M21 12.1H3"/><path d="M15.1 18H3"/></svg>'
const ICON_COPY =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>'

function makeDockButton(iconSvg: string, label: string, extraClass = ''): HTMLButtonElement {
  const btn = document.createElement('button')
  btn.type = 'button'
  btn.className = `pswp__artglean-dock-btn ${extraClass}`.trim()
  btn.innerHTML = `${iconSvg}<span>${label}</span>`
  return btn
}

function setDockButtonContent(btn: HTMLButtonElement, iconSvg: string, label: string) {
  btn.innerHTML = `${iconSvg}<span>${label}</span>`
}

export interface OpenLightboxOptions {
  artistDisplayName?: string
  onNearEnd?: () => Promise<ArtworkItem[]>
}

export function usePhotoSwipeLightbox() {
  const appStore = useAppStore()
  const downloadsStore = useDownloadsStore()
  const filterStore = useFilterStore()

  function toSlide(item: ArtworkItem): SlideData {
    const msrc = appStore.proxiedImage(item.thumbUrl) ?? item.thumbUrl
    const src = buildLightboxImageUrl(item.platform, item.originalUrl, item.thumbUrl, (u) =>
      appStore.proxiedImage(u),
    )
    return {
      src,
      msrc,
      width: item.width ?? 1200,
      height: item.height ?? 1600,
      alt: item.caption || `${item.artistName ?? item.artistId}`,
    }
  }

  function openLightbox(
    initialItems: ArtworkItem[],
    startIndex: number,
    optionsOrArtistName?: string | OpenLightboxOptions,
  ) {
    if (initialItems.length === 0) return

    const opts: OpenLightboxOptions =
      typeof optionsOrArtistName === 'string'
        ? { artistDisplayName: optionsOrArtistName }
        : (optionsOrArtistName ?? {})

    const liveItems = [...initialItems]
    const slides: SlideData[] = liveItems.map(toSlide)
    let loadingMore = false
    let captionExpanded = false

    const pswp = new PhotoSwipe({
      dataSource: slides,
      index: Math.max(0, Math.min(startIndex, liveItems.length - 1)),
      bgOpacity: 0.94,
      preload: [1, 1],
      pinchToClose: true,
      closeOnVerticalDrag: true,
      wheelToZoom: true,
      allowPanToNext: true,
      tapAction: 'toggle-controls',
      padding: { top: 48, bottom: 92, left: 8, right: 8 },
    })

    // Dynamically refine slide dimensions when upstream metadata omitted width/height.
    pswp.on('contentLoadImage', ({ content }) => {
      const img = content.element as HTMLImageElement | undefined
      if (!img) return
      const orig = liveItems[content.index]
      if (orig && (!orig.width || !orig.height)) {
        img.addEventListener(
          'load',
          () => {
            if (img.naturalWidth > 0 && img.naturalHeight > 0) {
              content.data.width = img.naturalWidth
              content.data.height = img.naturalHeight
              content.slide?.updateContentSize(true)
            }
          },
          { once: true },
        )
      }
    })

    let syncDock: (() => void) | null = null

    pswp.on('uiRegister', () => {
      // Unified bottom thumb-zone dock (hides cleanly when user taps image to enter immersive mode)
      pswp.ui?.registerElement({
        name: 'artglean-bottom-dock',
        order: 9,
        isButton: false,
        appendTo: 'root',
        className: 'pswp__artglean-dock',
        onInit: (el, pswpInstance) => {
          // Stop taps inside the dock from triggering PhotoSwipe's tap-to-toggle-controls
          el.addEventListener('pointerdown', (e) => e.stopPropagation())
          el.addEventListener('click', (e) => e.stopPropagation())

          const captionBox = document.createElement('div')
          captionBox.className = 'pswp__artglean-caption-drawer'
          captionBox.style.display = 'none'

          const metaRow = document.createElement('div')
          metaRow.className = 'pswp__artglean-meta-row'

          const actionsRow = document.createElement('div')
          actionsRow.className = 'pswp__artglean-actions-row'

          const saveBtn = makeDockButton(ICON_DOWNLOAD, '存原图', 'is-primary')
          const ignoreBtn = makeDockButton(ICON_EYE_OFF, '忽略')
          const linkBtn = makeDockButton(ICON_LINK, '原动态')
          const captionBtn = makeDockButton(ICON_TEXT, '文案')

          actionsRow.append(saveBtn, ignoreBtn, linkBtn, captionBtn)
          el.append(captionBox, metaRow, actionsRow)

          const render = () => {
            const current = liveItems[pswpInstance.currIndex]
            if (!current) return

            const author = opts.artistDisplayName?.trim() || current.artistName || current.artistId
            const parts = [author]
            if (current.pageTotal > 1) {
              parts.push(`图 ${current.pageIndex + 1}/${current.pageTotal}`)
            }
            if (current.width && current.height) {
              parts.push(`${current.width}×${current.height}`)
            }
            const dateStr = formatPublishedAt(current.publishedAt)
            if (dateStr) {
              parts.push(dateStr)
            }
            metaRow.textContent = parts.join(' · ')

            // Save button state (reactively tracks active downloads & saved state)
            const saved = downloadsStore.isDownloaded(current.platform, current.mediaId)
            const downloading = downloadsStore.tasks.some(
              (t) =>
                t.platform === current.platform &&
                t.mediaId === current.mediaId &&
                (t.state === 'queued' || t.state === 'downloading' || t.state === 'retrying'),
            )
            saveBtn.classList.toggle('is-saved', saved)
            saveBtn.classList.toggle('is-primary', !saved)
            if (downloading) {
              setDockButtonContent(saveBtn, ICON_DOWNLOAD, '下载中')
            } else if (saved) {
              setDockButtonContent(saveBtn, ICON_CHECK, '已存')
            } else {
              setDockButtonContent(saveBtn, ICON_DOWNLOAD, '存原图')
            }

            // Ignore button state
            const ignored = filterStore.isIgnored(current.platform, current.mediaId)
            ignoreBtn.classList.toggle('is-ignored', ignored)
            setDockButtonContent(ignoreBtn, ignored ? ICON_EYE : ICON_EYE_OFF, ignored ? '取消忽略' : '忽略')

            // Caption drawer
            const hasCaption = Boolean(current.caption?.trim())
            captionBtn.classList.toggle('is-active', captionExpanded && hasCaption)
            captionBtn.disabled = !hasCaption
            if (captionExpanded && hasCaption) {
              captionBox.textContent = current.caption
              captionBox.style.display = 'block'
            } else {
              captionBox.style.display = 'none'
            }
          }

          saveBtn.addEventListener('click', async () => {
            const current = liveItems[pswpInstance.currIndex]
            if (!current) return
            const already = downloadsStore.isDownloaded(current.platform, current.mediaId)
            try {
              await downloadsStore.enqueueArtworks([current], opts.artistDisplayName, already)
              toast.success(already ? '已加入重新下载' : '已加入下载')
              render()
            } catch {
              toast.error('加入下载失败')
            }
          })

          ignoreBtn.addEventListener('click', async () => {
            const current = liveItems[pswpInstance.currIndex]
            if (!current) return
            const alreadyIgnored = filterStore.isIgnored(current.platform, current.mediaId)
            try {
              if (alreadyIgnored) {
                await filterStore.unignoreOne(current.platform, current.mediaId)
                toast.info('已取消忽略')
              } else {
                await filterStore.ignoreOne(current.platform, current.mediaId, current.artistId)
                toast.info('已忽略此图')
              }
              render()
            } catch {
              toast.error('操作失败，请重试')
            }
          })

          linkBtn.addEventListener('click', async () => {
            const current = liveItems[pswpInstance.currIndex]
            if (!current?.sourceUrl) return
            const copied = await copyTextToClipboard(current.sourceUrl)
            if (copied) {
              toast.success('已复制原动态链接')
            } else {
              toast.info(current.sourceUrl)
            }
          })

          captionBtn.addEventListener('click', () => {
            const current = liveItems[pswpInstance.currIndex]
            if (!current?.caption?.trim()) return
            captionExpanded = !captionExpanded
            render()
          })

          syncDock = render
          render()
          pswpInstance.on('change', () => {
            captionExpanded = false
            render()
          })
        },
      })
    })

    // Seamless next-page loading when swiping near the end of loaded slides
    if (opts.onNearEnd) {
      pswp.on('change', async () => {
        if (loadingMore || pswp.currIndex < liveItems.length - 2) return
        loadingMore = true
        try {
          const appended = await opts.onNearEnd?.()
          if (appended && appended.length > 0) {
            const existing = new Set(liveItems.map((i) => i.mediaId))
            const fresh = appended.filter((i) => !existing.has(i.mediaId))
            if (fresh.length > 0) {
              liveItems.push(...fresh)
              slides.push(...fresh.map(toSlide))
              pswp.options.dataSource = slides
              pswp.updateSize(true)
              const counterEl = pswp.element?.querySelector('.pswp__counter')
              if (counterEl) {
                counterEl.textContent = `${pswp.currIndex + 1} / ${slides.length}`
              }
            }
          }
        } finally {
          loadingMore = false
        }
      })
    }

    // Live-sync download button state while lightbox is open
    const stopDownloadWatch = watch(
      [() => downloadsStore.downloadedKeys.size, () => downloadsStore.tasks.length],
      () => syncDock?.(),
    )

    const unregisterBack = registerBackHandler(() => {
      pswp.close()
      return true
    })
    pswp.on('destroy', () => {
      stopDownloadWatch()
      unregisterBack()
    })

    pswp.init()
  }

  /**
   * Opens fullscreen lightbox for saved gallery records with path copy action in thumb zone.
   */
  function openSavedLightbox(records: DownloadedMediaRecord[], startIndex: number) {
    if (records.length === 0) return

    const slides: SlideData[] = records.map((rec) => ({
      src:
        appStore.savedMediaUrl(rec.platform, rec.mediaId, false) ??
        buildLightboxImageUrl(rec.platform, rec.originalUrl, undefined, (u) =>
          appStore.proxiedImage(u),
        ),
      msrc:
        appStore.savedMediaUrl(rec.platform, rec.mediaId, true) ??
        buildSavedThumbUrl(rec, (u) => appStore.proxiedImage(u)),
      width: 1200,
      height: 1600,
      alt: rec.mediaId,
    }))

    const pswp = new PhotoSwipe({
      dataSource: slides,
      index: Math.max(0, Math.min(startIndex, records.length - 1)),
      bgOpacity: 0.94,
      preload: [1, 1],
      pinchToClose: true,
      closeOnVerticalDrag: true,
      wheelToZoom: true,
      allowPanToNext: true,
      tapAction: 'toggle-controls',
      padding: { top: 48, bottom: 92, left: 8, right: 8 },
    })

    pswp.on('contentLoadImage', ({ content }) => {
      const img = content.element as HTMLImageElement | undefined
      if (!img) return
      img.addEventListener(
        'load',
        () => {
          if (img.naturalWidth > 0 && img.naturalHeight > 0) {
            content.data.width = img.naturalWidth
            content.data.height = img.naturalHeight
            content.slide?.updateContentSize(true)
          }
        },
        { once: true },
      )
    })

    pswp.on('uiRegister', () => {
      pswp.ui?.registerElement({
        name: 'artglean-saved-dock',
        order: 9,
        isButton: false,
        appendTo: 'root',
        className: 'pswp__artglean-dock',
        onInit: (el, pswpInstance) => {
          el.addEventListener('pointerdown', (e) => e.stopPropagation())
          el.addEventListener('click', (e) => e.stopPropagation())

          const pathLine = document.createElement('div')
          pathLine.className = 'pswp__artglean-meta-row pswp__artglean-path-line'

          const actionsRow = document.createElement('div')
          actionsRow.className = 'pswp__artglean-actions-row'

          const copyBtn = makeDockButton(ICON_COPY, '复制路径', 'is-primary')
          actionsRow.append(copyBtn)
          el.append(pathLine, actionsRow)

          const render = () => {
            const current = records[pswpInstance.currIndex]
            if (!current) return
            const platformTag = current.platform === 'bilibili' ? 'B 站' : 'X'
            pathLine.textContent = `${platformTag} · ${current.savedPath}`
          }

          copyBtn.addEventListener('click', async () => {
            const current = records[pswpInstance.currIndex]
            if (!current?.savedPath) return
            const ok = await copyTextToClipboard(current.savedPath)
            if (ok) {
              toast.success('已复制路径')
            } else {
              toast.error('复制失败')
            }
          })

          render()
          pswpInstance.on('change', render)
        },
      })
    })

    const unregisterBack = registerBackHandler(() => {
      pswp.close()
      return true
    })
    pswp.on('destroy', () => unregisterBack())

    pswp.init()
  }

  return { openLightbox, openSavedLightbox }
}
