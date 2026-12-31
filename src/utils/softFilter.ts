import type { ArtistRecord } from '@/types/artist'
import type { FilterRulesConfig, SoftFilterResult } from '@/types/filter'
import type { ArtworkItem } from '@/types/media'

/**
 * Evaluates whether an artwork item should be soft-hidden under current global + per-artist rules
 * or manual ignore. Never drops items from the underlying feed list.
 */
export function evaluateSoftFilter(
  item: ArtworkItem,
  rules: FilterRulesConfig,
  artist: ArtistRecord | null,
  isIgnored: boolean,
): SoftFilterResult {
  if (isIgnored) {
    return { filtered: true, kind: 'ignored', label: '已忽略' }
  }

  const override = artist?.filterOverride
  if (override?.disableRuleFilter) {
    return { filtered: false }
  }

  const useCustomSize = Boolean(override?.overrideSizeRules)
  const filterAspectRatio = useCustomSize
    ? (override?.filterAspectRatio ?? rules.filterAspectRatio)
    : rules.filterAspectRatio
  const maxAspectRatio = useCustomSize
    ? (override?.maxAspectRatio ?? rules.maxAspectRatio)
    : rules.maxAspectRatio
  const filterSmallImage = useCustomSize
    ? (override?.filterSmallImage ?? rules.filterSmallImage)
    : rules.filterSmallImage
  const minLongEdgePx = useCustomSize
    ? (override?.minLongEdgePx ?? rules.minLongEdgePx)
    : rules.minLongEdgePx

  // Size & aspect ratio rules only run when valid dimension metadata is present.
  if (item.width && item.height && item.width > 0 && item.height > 0) {
    if (filterAspectRatio) {
      const ratio = Math.max(item.width / item.height, item.height / item.width)
      if (ratio > maxAspectRatio) {
        return { filtered: true, kind: 'aspectRatio', label: '细长图' }
      }
    }

    if (filterSmallImage) {
      const longEdge = Math.max(item.width, item.height)
      if (longEdge < minLongEdgePx) {
        return { filtered: true, kind: 'smallImage', label: '小图' }
      }
    }
  }

  const captionLower = (item.caption || '').toLowerCase()

  // Per-artist whitelist ("只看词"): when configured, caption must match at least one term.
  const includeKeywords = artist?.includeKeywords ?? []
  if (includeKeywords.length > 0) {
    const matchedInclude = includeKeywords.some((kw) => {
      const cleaned = kw.trim().toLowerCase()
      return cleaned.length > 0 && captionLower.includes(cleaned)
    })
    if (!matchedInclude) {
      return { filtered: true, kind: 'notIncluded', label: '未匹配只看词' }
    }
  }

  // Combined exclude keywords: per-artist + (optional) global.
  const artistExcludes = artist?.excludeKeywords ?? []
  const combinedExcludes = override?.ignoreGlobalKeywords
    ? artistExcludes
    : [...artistExcludes, ...rules.globalExcludeKeywords]

  for (const kw of combinedExcludes) {
    const cleaned = kw.trim()
    if (cleaned.length > 0 && captionLower.includes(cleaned.toLowerCase())) {
      return { filtered: true, kind: 'keyword', label: `排除词：${cleaned}` }
    }
  }

  return { filtered: false }
}
