<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { Download, Images, Settings, Users } from 'lucide-vue-next'
import { toast } from 'vue-sonner'
import appIconUrl from '@/assets/app-icon.png'
import Toaster from '@/components/ui/Toaster.vue'
import { installAndroidBackBridge } from '@/composables/useAndroidBack'
import { useAppStore } from '@/stores/app'
import { useArtistsStore } from '@/stores/artists'
import { useDownloadsStore } from '@/stores/downloads'
import { useFeedStore } from '@/stores/feed'
import { useFilterStore } from '@/stores/filter'
import type { ArtistRecord } from '@/types/artist'
import AboutView from '@/views/AboutView.vue'
import ArtistsView from '@/views/ArtistsView.vue'
import DownloadsView from '@/views/DownloadsView.vue'
import FeedView from '@/views/FeedView.vue'
import SettingsView from '@/views/SettingsView.vue'

type NavTab = 'feed' | 'artists' | 'downloads' | 'settings'

const isStandaloneAboutWindow =
  typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('view') === 'about'

const appStore = useAppStore()
const artistsStore = useArtistsStore()
const feedStore = useFeedStore()
const downloadsStore = useDownloadsStore()
const filterStore = useFilterStore()

const activeTab = ref<NavTab>('feed')

const navItems: Array<{ id: NavTab; label: string; icon: typeof Images }> = [
  { id: 'feed', label: '刷图', icon: Images },
  { id: 'artists', label: '画师', icon: Users },
  { id: 'downloads', label: '已存', icon: Download },
  { id: 'settings', label: '设置', icon: Settings },
]

async function handleBrowseArtist(artist: ArtistRecord) {
  activeTab.value = 'feed'
  await feedStore.openArtistFeed(artist)
}

let lastBackAt = 0
let uninstallBackBridge: (() => void) | null = null

onMounted(async () => {
  if (isStandaloneAboutWindow) return

  uninstallBackBridge = installAndroidBackBridge(() => {
    if (activeTab.value === 'feed' && feedStore.selectionMode) {
      feedStore.clearSelection()
      return true
    }
    if (activeTab.value !== 'feed') {
      activeTab.value = 'feed'
      return true
    }
    const now = Date.now()
    if (now - lastBackAt < 2000) {
      return false
    }
    lastBackAt = now
    toast.info('再滑一次返回桌面')
    return true
  })

  await appStore.bootstrap()
  await Promise.all([artistsStore.refresh(), downloadsStore.init(), filterStore.init()])
})

onBeforeUnmount(() => {
  uninstallBackBridge?.()
})
</script>

<template>
  <!-- Dedicated standalone About window on desktop (`/?view=about`) -->
  <div v-if="isStandaloneAboutWindow" class="min-h-screen w-full bg-[#F6F8FC] text-[#1B1E28]">
    <Toaster />
    <AboutView standalone-window />
  </div>

  <div v-else class="flex min-h-full w-full max-w-full flex-col overflow-x-clip bg-[#F6F8FC] text-[#1B1E28] md:flex-row">
    <!-- Global shadcn-vue Sonner Toaster -->
    <Toaster />

    <!-- Desktop Material You Compact Navigation Rail (72px) -->
    <aside
      class="hidden w-[72px] shrink-0 flex-col items-center justify-between border-r border-[#DCE4F2] bg-white/95 py-4 md:sticky md:top-0 md:flex md:h-screen"
    >
      <div class="flex w-full flex-col items-center gap-5">
        <img
          :src="appIconUrl"
          alt="ArtGlean"
          title="ArtGlean"
          class="h-10 w-10 rounded-2xl object-cover shadow-2xs"
        />

        <nav class="flex w-full flex-col items-center gap-2 px-1.5">
          <button
            v-for="item in navItems"
            :key="item.id"
            type="button"
            class="group flex w-full cursor-pointer flex-col items-center gap-1 rounded-2xl py-1 text-[11px] font-medium transition-all duration-200 ease-out active:scale-95"
            :class="activeTab === item.id ? 'text-[#112D63]' : 'text-[#555F73] hover:text-[#1B1E28]'"
            @click="activeTab = item.id"
          >
            <span
              class="relative flex h-8 w-12 items-center justify-center rounded-full transition-all duration-200 ease-out"
              :class="
                activeTab === item.id
                  ? 'scale-100 bg-[#DAE6FF] text-[#112D63]'
                  : 'scale-95 group-hover:scale-100 group-hover:bg-[#EEF2FA]'
              "
            >
              <component
                :is="item.icon"
                class="h-4 w-4 transition-transform duration-200"
                :class="activeTab === item.id ? 'scale-105' : ''"
              />
              <span
                v-if="item.id === 'downloads' && downloadsStore.activeCount > 0"
                class="absolute -right-0.5 -top-1 rounded-full bg-[#3B67C7] px-1.5 text-[9px] font-semibold text-white"
              >
                {{ downloadsStore.activeCount }}
              </span>
            </span>
            <span>{{ item.label }}</span>
          </button>
        </nav>
      </div>

      <!-- Ultra-compact Account Status Dots -->
      <button
        type="button"
        title="查看账号状态"
        class="flex cursor-pointer flex-col items-center gap-1.5 rounded-2xl bg-[#F6F8FC] px-2.5 py-2 text-[10px] font-medium text-[#555F73] transition hover:bg-[#EEF2FA]"
        @click="activeTab = 'settings'"
      >
        <span class="flex items-center gap-1.5">
          <span
            class="h-2 w-2 rounded-full"
            :class="appStore.accounts.bilibili.valid ? 'bg-[#1F8A5B]' : 'bg-[#CBD5E6]'"
          />
          <span>B</span>
        </span>
        <span class="flex items-center gap-1.5">
          <span
            class="h-2 w-2 rounded-full"
            :class="appStore.accounts.x.valid ? 'bg-[#1F8A5B]' : 'bg-[#CBD5E6]'"
          />
          <span>X</span>
        </span>
      </button>
    </aside>

    <!-- Main Workspace -->
    <main class="min-w-0 flex-1 overflow-x-clip px-3 pb-16 pt-3 md:px-4 md:pb-8 md:pt-4">
      <KeepAlive>
        <FeedView
          v-if="activeTab === 'feed'"
          @go-artists="activeTab = 'artists'"
          @go-settings="activeTab = 'settings'"
        />
        <ArtistsView v-else-if="activeTab === 'artists'" @browse-artist="handleBrowseArtist" />
        <DownloadsView v-else-if="activeTab === 'downloads'" />
        <SettingsView v-else />
      </KeepAlive>
    </main>

    <!-- Mobile Bottom Navigation (Slim, One-Handed Friendly) -->
    <nav
      class="fixed inset-x-0 bottom-0 z-20 flex items-center justify-around border-t border-[#DCE4F2] bg-white/95 px-2 pt-1 pb-[max(0.35rem,env(safe-area-inset-bottom))] backdrop-blur-md md:hidden"
    >
      <button
        v-for="item in navItems"
        :key="item.id"
        type="button"
        class="relative flex cursor-pointer flex-col items-center gap-0.5 rounded-xl px-3 py-0.5 text-[10px] font-medium leading-tight transition-all duration-200 ease-out active:scale-95"
        :class="activeTab === item.id ? 'text-[#2850A7]' : 'text-[#555F73]'"
        @click="activeTab = item.id"
      >
        <span
          class="relative flex h-6 w-11 items-center justify-center rounded-full transition-all duration-200 ease-out"
          :class="
            activeTab === item.id
              ? 'scale-100 bg-[#DAE6FF]'
              : 'scale-90 bg-transparent'
          "
        >
          <component
            :is="item.icon"
            class="h-4 w-4 transition-transform duration-200"
            :class="activeTab === item.id ? 'scale-105' : ''"
          />
          <span
            v-if="item.id === 'downloads' && downloadsStore.activeCount > 0"
            class="absolute -top-1 right-1 rounded-full bg-[#3B67C7] px-1.5 text-[9px] font-semibold text-white"
          >
            {{ downloadsStore.activeCount }}
          </span>
        </span>
        <span>{{ item.label }}</span>
      </button>
    </nav>
  </div>
</template>
