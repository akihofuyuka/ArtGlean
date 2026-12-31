<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { getVersion } from '@tauri-apps/api/app'
import { BookOpen, ChevronDown, ChevronUp, Copy, ExternalLink, Scale, Tag } from 'lucide-vue-next'
import { toast } from 'vue-sonner'
import appIconUrl from '@/assets/app-icon.png'
import Badge from '@/components/ui/Badge.vue'
import Sheet from '@/components/ui/Sheet.vue'
import { copyTextToClipboard } from '@/composables/useAndroidBack'
import { useAppStore } from '@/stores/app'

const open = defineModel<boolean>('open', { default: false })

defineProps<{
  side: 'bottom' | 'right'
}>()

const appStore = useAppStore()
const appVersion = ref(__APP_VERSION__)
const creditsExpanded = ref(false)

const REPO_URL = 'https://github.com/akihofuyuka/ArtGlean'
const RELEASES_URL = 'https://github.com/akihofuyuka/ArtGlean/releases'

const platformLabel = computed(() => (appStore.isMobile ? 'Android' : 'Windows'))

const openSourceProjects = [
  'Tauri',
  'Vue 3',
  'Pinia',
  'Tailwind CSS',
  'Reka UI',
  'Lucide',
  'PhotoSwipe',
  'InfiniteGrid',
  'vue-sonner',
  'qrcode',
  'reqwest',
  'rusqlite',
]

const protocolCredits = ['bilibili-API-collect', 'gallery-dl', 'twitter-web-exporter']

watch(open, async (isOpen) => {
  if (!isOpen || !appStore.inTauri) return
  try {
    appVersion.value = await getVersion()
  } catch {
    appVersion.value = __APP_VERSION__
  }
})

async function handleCopyUrl(url: string, label: string) {
  const ok = await copyTextToClipboard(url)
  if (ok) {
    toast.success(`已复制${label}链接`)
  } else {
    toast.info(url)
  }
}
</script>

<template>
  <Sheet v-model:open="open" title="关于" :side="side">
    <div class="space-y-4">
      <!-- App Identity Card -->
      <div class="flex flex-col items-center rounded-3xl bg-[#F6F8FC] px-4 py-6 text-center">
        <img
          :src="appIconUrl"
          alt="ArtGlean"
          class="h-16 w-16 rounded-2xl object-contain shadow-xs"
        />
        <div class="mt-3 flex items-center gap-2">
          <h3 class="text-base font-semibold tracking-tight text-[#1B1E28]">ArtGlean</h3>
          <Badge variant="secondary">v{{ appVersion }}</Badge>
        </div>
        <p class="mt-1.5 text-xs text-[#555F73]">
          跨平台画师刷图与原图收集工具
        </p>
      </div>

      <!-- Links & Metadata -->
      <div class="divide-y divide-[#EEF2FA] overflow-hidden rounded-3xl border border-[#DCE4F2] bg-white">
        <button
          type="button"
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 px-4 py-3 text-left transition hover:bg-[#F8FAFE] active:bg-[#EEF2FA]"
          @click="handleCopyUrl(REPO_URL, '项目主页')"
        >
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <ExternalLink class="h-4 w-4 shrink-0 text-[#3B67C7]" />
            <div class="min-w-0 flex-1">
              <span class="block text-sm font-medium text-[#1B1E28]">项目主页</span>
              <span class="block truncate font-mono text-[11px] text-[#555F73]">
                github.com/akihofuyuka/ArtGlean
              </span>
            </div>
          </div>
          <Copy class="h-3.5 w-3.5 shrink-0 text-[#8A96AB]" />
        </button>

        <button
          type="button"
          class="flex w-full min-w-0 cursor-pointer items-center justify-between gap-3 px-4 py-3 text-left transition hover:bg-[#F8FAFE] active:bg-[#EEF2FA]"
          @click="handleCopyUrl(RELEASES_URL, '版本发布')"
        >
          <div class="flex min-w-0 flex-1 items-center gap-3">
            <Tag class="h-4 w-4 shrink-0 text-[#3B67C7]" />
            <div class="min-w-0 flex-1">
              <span class="block text-sm font-medium text-[#1B1E28]">版本发布</span>
              <span class="block truncate font-mono text-[11px] text-[#555F73]">
                github.com/akihofuyuka/ArtGlean/releases
              </span>
            </div>
          </div>
          <Copy class="h-3.5 w-3.5 shrink-0 text-[#8A96AB]" />
        </button>

        <div class="flex items-center justify-between gap-3 px-4 py-3">
          <div class="flex items-center gap-3">
            <Scale class="h-4 w-4 shrink-0 text-[#3B67C7]" />
            <span class="text-sm font-medium text-[#1B1E28]">许可协议</span>
          </div>
          <span class="text-xs text-[#555F73]">MITNC-1.1</span>
        </div>

        <div class="flex items-center justify-between gap-3 px-4 py-3">
          <div class="flex items-center gap-3">
            <BookOpen class="h-4 w-4 shrink-0 text-[#3B67C7]" />
            <span class="text-sm font-medium text-[#1B1E28]">当前平台</span>
          </div>
          <span class="text-xs text-[#555F73]">{{ platformLabel }}</span>
        </div>
      </div>

      <!-- Collapsible Open-Source Credits -->
      <div class="overflow-hidden rounded-3xl border border-[#DCE4F2] bg-white">
        <button
          type="button"
          class="flex w-full cursor-pointer items-center justify-between px-4 py-3 text-left transition hover:bg-[#F8FAFE]"
          @click="creditsExpanded = !creditsExpanded"
        >
          <span class="text-sm font-medium text-[#1B1E28]">开源致谢</span>
          <ChevronUp v-if="creditsExpanded" class="h-4 w-4 text-[#8A96AB]" />
          <ChevronDown v-else class="h-4 w-4 text-[#8A96AB]" />
        </button>

        <div v-if="creditsExpanded" class="space-y-3 border-t border-[#EEF2FA] px-4 py-3.5">
          <div class="space-y-1.5">
            <p class="text-[11px] font-medium text-[#555F73]">依赖项目</p>
            <div class="flex flex-wrap gap-1.5">
              <span
                v-for="name in openSourceProjects"
                :key="name"
                class="rounded-full bg-[#F6F8FC] px-2.5 py-1 text-[11px] text-[#3B4254]"
              >
                {{ name }}
              </span>
            </div>
          </div>

          <div class="space-y-1.5">
            <p class="text-[11px] font-medium text-[#555F73]">协议参考</p>
            <div class="flex flex-wrap gap-1.5">
              <span
                v-for="name in protocolCredits"
                :key="name"
                class="rounded-full bg-[#F6F8FC] px-2.5 py-1 text-[11px] text-[#3B4254]"
              >
                {{ name }}
              </span>
            </div>
          </div>
        </div>
      </div>

      <!-- Minimal Disclaimer -->
      <p class="px-2 text-center text-[11px] leading-relaxed text-[#7B8499]">
        仅供个人学习与合理收藏公开作品使用，请尊重画师版权并遵守各平台服务条款。
      </p>
    </div>
  </Sheet>
</template>
