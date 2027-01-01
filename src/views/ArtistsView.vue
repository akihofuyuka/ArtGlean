<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  ClipboardPaste,
  Download,
  FolderOpen,
  Pencil,
  Plus,
  Search,
  Trash2,
  Upload,
  Users,
  X,
} from 'lucide-vue-next'
import { toast } from 'vue-sonner'
import AvatarImage from '@/components/ui/AvatarImage.vue'
import Badge from '@/components/ui/Badge.vue'
import Button from '@/components/ui/Button.vue'
import Dialog from '@/components/ui/Dialog.vue'
import Input from '@/components/ui/Input.vue'
import { useArtistsStore } from '@/stores/artists'
import type { ArtistRecord } from '@/types/artist'
import { normalizeAppError } from '@/types/error'
import type { Platform } from '@/types/media'
import { mergeKeywords, normalizeMultilineKeywordPaste } from '@/utils/softFilter'

const emit = defineEmits<{
  (e: 'browse-artist', artist: ArtistRecord): void
}>()

const artistsStore = useArtistsStore()

const platformFilter = ref<'all' | Platform>('all')
const groupFilter = ref<string>('all')
const keyword = ref('')

// Add artist dialog
const addOpen = ref(false)
const addInput = ref('')
const addAlias = ref('')
const addGroup = ref('')
const addPlatformHint = ref<'auto' | Platform>('auto')
const adding = ref(false)

// Edit artist dialog
const editOpen = ref(false)
const editingArtist = ref<ArtistRecord | null>(null)
const editAlias = ref('')
const editGroup = ref('')
const editDisplayName = ref('')
const editExcludeKeywords = ref<string[]>([])
const editIncludeKeywords = ref<string[]>([])
const excludeDraft = ref('')
const includeDraft = ref('')
const savingEdit = ref(false)

// JSON import/export dialog
const transferOpen = ref(false)
const importText = ref('')
const importing = ref(false)
const fileInputRef = ref<HTMLInputElement | null>(null)

const filteredArtists = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  return artistsStore.artists.filter((a) => {
    if (platformFilter.value !== 'all' && a.platform !== platformFilter.value) return false
    if (groupFilter.value !== 'all' && (a.groupName ?? '') !== groupFilter.value) return false
    if (!kw) return true
    return (
      a.displayName.toLowerCase().includes(kw) ||
      (a.alias?.toLowerCase().includes(kw) ?? false) ||
      (a.handle?.toLowerCase().includes(kw) ?? false) ||
      a.platformId.toLowerCase().includes(kw)
    )
  })
})

async function handlePasteInput() {
  try {
    const text = await navigator.clipboard.readText()
    if (text.trim()) {
      addInput.value = text.trim()
      toast.success('已粘贴')
    } else {
      toast.info('剪贴板为空')
    }
  } catch {
    toast.info('请直接在输入框内长按粘贴')
  }
}

async function handleAddArtist() {
  if (!addInput.value.trim()) {
    toast.error('请输入画师 UID、@用户名或主页链接')
    return
  }
  adding.value = true
  try {
    const added = await artistsStore.add({
      input: addInput.value,
      platformHint: addPlatformHint.value === 'auto' ? undefined : addPlatformHint.value,
      alias: addAlias.value,
      groupName: addGroup.value,
    })
    toast.success(`已添加画师：${added.alias || added.displayName}`)
    addInput.value = ''
    addAlias.value = ''
    addGroup.value = ''
    addPlatformHint.value = 'auto'
    addOpen.value = false
  } catch (err) {
    const appErr = normalizeAppError(err)
    toast.error(appErr.message, appErr.detail ? { description: appErr.detail } : undefined)
  } finally {
    adding.value = false
  }
}

function openEdit(artist: ArtistRecord) {
  editingArtist.value = artist
  editAlias.value = artist.alias ?? ''
  editGroup.value = artist.groupName ?? ''
  editDisplayName.value = artist.displayName
  editExcludeKeywords.value = [...(artist.excludeKeywords ?? [])]
  editIncludeKeywords.value = [...(artist.includeKeywords ?? [])]
  excludeDraft.value = ''
  includeDraft.value = ''
  editOpen.value = true
}

function handleEditTagPaste(event: ClipboardEvent, target: 'exclude' | 'include') {
  const draft = target === 'exclude' ? excludeDraft : includeDraft
  const next = normalizeMultilineKeywordPaste(event, draft.value)
  if (next !== null) {
    draft.value = next
  }
}

function addEditTag(target: 'exclude' | 'include') {
  const draft = target === 'exclude' ? excludeDraft : includeDraft
  const list = target === 'exclude' ? editExcludeKeywords : editIncludeKeywords
  const { next, addedCount } = mergeKeywords(list.value, draft.value)
  if (addedCount > 0) {
    list.value = next
  }
  draft.value = ''
}

function removeEditTag(target: 'exclude' | 'include', kw: string) {
  const list = target === 'exclude' ? editExcludeKeywords : editIncludeKeywords
  list.value = list.value.filter((k) => k !== kw)
}

async function handleSaveEdit() {
  if (!editingArtist.value) return
  if (excludeDraft.value.trim()) addEditTag('exclude')
  if (includeDraft.value.trim()) addEditTag('include')
  savingEdit.value = true
  try {
    await artistsStore.update({
      id: editingArtist.value.id,
      alias: editAlias.value,
      groupName: editGroup.value,
      displayName: editDisplayName.value,
      excludeKeywords: editExcludeKeywords.value,
      includeKeywords: editIncludeKeywords.value,
    })
    toast.success('已保存')
    editOpen.value = false
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  } finally {
    savingEdit.value = false
  }
}

async function handleDelete(artist: ArtistRecord) {
  try {
    await artistsStore.remove(artist.id)
    toast.info(`已移除画师：${artist.alias || artist.displayName}`)
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  }
}

async function handleExportJson() {
  try {
    const json = await artistsStore.exportJson()
    const blob = new Blob([json], { type: 'application/json;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const link = document.createElement('a')
    link.href = url
    link.download = `artglean-artists-${new Date().toISOString().slice(0, 10)}.json`
    link.click()
    URL.revokeObjectURL(url)
    toast.success('已导出画师订阅列表 JSON')
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  }
}

function handleFileSelect(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  const reader = new FileReader()
  reader.onload = () => {
    importText.value = String(reader.result ?? '')
  }
  reader.readAsText(file)
  input.value = ''
}

async function handleImportJson() {
  if (!importText.value.trim()) {
    toast.error('请先选择 JSON 文件或粘贴 JSON 内容')
    return
  }
  importing.value = true
  try {
    const res = await artistsStore.importJson(importText.value)
    toast.success(`导入完成：新增 ${res.imported} 位，更新 ${res.updated} 位`)
    importText.value = ''
    transferOpen.value = false
  } catch (err) {
    toast.error(normalizeAppError(err).message)
  } finally {
    importing.value = false
  }
}

onMounted(() => {
  if (!artistsStore.loaded) {
    void artistsStore.refresh()
  }
})
</script>

<template>
  <div class="space-y-5">
    <!-- Top Header & Primary Actions -->
    <header class="flex flex-wrap items-center justify-between gap-3">
      <h2 class="text-base font-semibold tracking-tight text-[#1B1E28]">画师</h2>
      <div class="flex flex-wrap items-center gap-2">
        <Button variant="outline" size="sm" @click="transferOpen = true">
          <Upload class="h-3.5 w-3.5" />
          <span>导入 / 导出</span>
        </Button>
        <Button size="sm" @click="addOpen = true">
          <Plus class="h-4 w-4" />
          <span>添加画师</span>
        </Button>
      </div>
    </header>

    <!-- Search + Platform & Group Filter Chips -->
    <section class="rounded-3xl border border-[#DCE4F2] bg-white p-4 shadow-xs space-y-3">
      <div class="flex flex-col gap-3 sm:flex-row sm:items-center">
        <div class="relative flex-1">
          <Search class="pointer-events-none absolute left-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-[#7B8499]" />
          <Input v-model="keyword" placeholder="搜索备注、昵称、@用户名或 UID" class="pl-10" />
        </div>
        <div class="inline-flex items-center gap-1 rounded-full bg-[#EEF2FA] p-1">
          <button
            v-for="tab in [
              { id: 'all', label: '全部' },
              { id: 'bilibili', label: 'B 站' },
              { id: 'x', label: 'X' },
            ] as const"
            :key="tab.id"
            type="button"
            class="cursor-pointer rounded-full px-3.5 py-1.5 text-xs font-medium transition"
            :class="
              platformFilter === tab.id
                ? 'bg-white text-[#112D63] shadow-xs'
                : 'text-[#555F73] hover:text-[#1B1E28]'
            "
            @click="platformFilter = tab.id"
          >
            {{ tab.label }}
          </button>
        </div>
      </div>

      <!-- Group Filter Row -->
      <div v-if="artistsStore.groups.length > 0" class="flex flex-wrap items-center gap-1.5">
        <FolderOpen class="h-3.5 w-3.5 text-[#555F73]" />
        <button
          type="button"
          class="cursor-pointer rounded-full px-3 py-1 text-xs font-medium transition"
          :class="
            groupFilter === 'all'
              ? 'bg-[#DAE6FF] text-[#112D63]'
              : 'bg-[#F6F8FC] text-[#555F73] hover:bg-[#EEF2FA]'
          "
          @click="groupFilter = 'all'"
        >
          全部分组
        </button>
        <button
          v-for="grp in artistsStore.groups"
          :key="grp"
          type="button"
          class="cursor-pointer rounded-full px-3 py-1 text-xs font-medium transition"
          :class="
            groupFilter === grp
              ? 'bg-[#DAE6FF] text-[#112D63]'
              : 'bg-[#F6F8FC] text-[#555F73] hover:bg-[#EEF2FA]'
          "
          @click="groupFilter = grp"
        >
          {{ grp }}
        </button>
      </div>
    </section>

    <!-- Empty State -->
    <section
      v-if="filteredArtists.length === 0"
      class="flex flex-col items-center justify-center rounded-3xl border border-dashed border-[#CBD5E6] bg-white/70 px-6 py-12 text-center"
    >
      <div class="flex h-12 w-12 items-center justify-center rounded-2xl bg-[#DAE6FF] text-[#2850A7]">
        <Users class="h-5 w-5" />
      </div>
      <p class="mt-3 text-sm font-medium text-[#1B1E28]">
        {{ artistsStore.artists.length === 0 ? '还没有添加画师' : '无匹配画师' }}
      </p>
      <Button v-if="artistsStore.artists.length === 0" size="sm" class="mt-3.5" @click="addOpen = true">
        <Plus class="h-4 w-4" />
        <span>添加画师</span>
      </Button>
    </section>

    <!-- Artists Card Grid (whole card taps straight into Feed) -->
    <section v-else class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
      <article
        v-for="artist in filteredArtists"
        :key="artist.id"
        class="group flex min-w-0 cursor-pointer items-center gap-3 rounded-3xl border border-[#DCE4F2] bg-white p-3.5 shadow-2xs transition hover:border-[#B6C8EB] hover:bg-[#FAFBFD] hover:shadow-sm"
        @click="emit('browse-artist', artist)"
      >
        <div
          class="flex h-12 w-12 shrink-0 items-center justify-center overflow-hidden rounded-2xl bg-[#EEF2FA] text-[#3B67C7]"
        >
          <AvatarImage
            :src="artist.avatarUrl"
            :alt="artist.alias || artist.displayName"
            icon-class="h-6 w-6"
            loading="lazy"
          />
        </div>

        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-1.5">
            <h3 class="truncate text-sm font-semibold text-[#1B1E28]">
              {{ artist.alias || artist.displayName }}
            </h3>
            <Badge :variant="artist.platform === 'bilibili' ? 'default' : 'secondary'" class="shrink-0">
              {{ artist.platform === 'bilibili' ? 'B 站' : 'X' }}
            </Badge>
          </div>
          <p class="mt-0.5 truncate text-xs text-[#555F73]">
            <template v-if="artist.alias && artist.alias !== artist.displayName">
              {{ artist.displayName }} ·
            </template>
            <template v-if="artist.handle">@{{ artist.handle }}</template>
            <template v-else>ID {{ artist.platformId }}</template>
          </p>
          <div v-if="artist.groupName" class="mt-1">
            <Badge variant="outline">{{ artist.groupName }}</Badge>
          </div>
        </div>

        <div class="flex shrink-0 items-center gap-0.5" @click.stop>
          <Button
            variant="ghost"
            size="icon"
            class="h-8 w-8"
            aria-label="编辑画师"
            @click="openEdit(artist)"
          >
            <Pencil class="h-3.5 w-3.5" />
          </Button>
          <Button
            variant="ghost"
            size="icon"
            class="h-8 w-8 text-[#9A342E] hover:bg-[#FCECEB] hover:text-[#7D2622]"
            aria-label="删除画师"
            @click="handleDelete(artist)"
          >
            <Trash2 class="h-3.5 w-3.5" />
          </Button>
        </div>
      </article>
    </section>

    <!-- Add Artist Dialog -->
    <Dialog v-model:open="addOpen" title="添加画师">
      <form class="space-y-3.5" @submit.prevent="handleAddArtist">
        <div>
          <label class="mb-1.5 block text-xs font-medium text-[#1B1E28]">UID、@用户名或主页链接</label>
          <div class="flex min-w-0 gap-2">
            <Input
              v-model="addInput"
              placeholder="B 站 UID / 空间链接 或 X @用户名 / 主页链接"
              class="min-w-0 flex-1"
            />
            <Button
              type="button"
              variant="outline"
              size="sm"
              class="h-10 shrink-0 px-3"
              @click="handlePasteInput"
            >
              <ClipboardPaste class="h-3.5 w-3.5" />
              <span>粘贴</span>
            </Button>
          </div>
        </div>

        <div>
          <label class="mb-1.5 block text-xs font-medium text-[#1B1E28]">平台</label>
          <div class="flex gap-2">
            <button
              v-for="opt in [
                { id: 'auto', label: '自动识别' },
                { id: 'bilibili', label: 'B 站' },
                { id: 'x', label: 'X' },
              ] as const"
              :key="opt.id"
              type="button"
              class="cursor-pointer rounded-full px-3.5 py-1.5 text-xs font-medium transition"
              :class="
                addPlatformHint === opt.id
                  ? 'bg-[#DAE6FF] text-[#112D63]'
                  : 'bg-[#EEF2FA] text-[#555F73]'
              "
              @click="addPlatformHint = opt.id"
            >
              {{ opt.label }}
            </button>
          </div>
        </div>

        <div class="grid gap-3 sm:grid-cols-2">
          <div>
            <label class="mb-1.5 block text-xs font-medium text-[#1B1E28]">备注（可选）</label>
            <Input v-model="addAlias" placeholder="自定义名称" />
          </div>
          <div>
            <label class="mb-1.5 block text-xs font-medium text-[#1B1E28]">分组（可选）</label>
            <Input v-model="addGroup" placeholder="例如：厚涂 / 场景" />
          </div>
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <Button variant="ghost" @click="addOpen = false">取消</Button>
          <Button type="submit" :disabled="adding">
            {{ adding ? '添加中...' : '添加' }}
          </Button>
        </div>
      </form>
    </Dialog>

    <!-- Edit Artist Dialog -->
    <Dialog v-model:open="editOpen" title="编辑画师">
      <form class="space-y-3.5" @submit.prevent="handleSaveEdit">
        <div>
          <label class="mb-1.5 block text-xs font-medium text-[#1B1E28]">昵称</label>
          <Input v-model="editDisplayName" />
        </div>
        <div>
          <label class="mb-1.5 block text-xs font-medium text-[#1B1E28]">备注</label>
          <Input v-model="editAlias" placeholder="留空使用原昵称" />
        </div>
        <div>
          <label class="mb-1.5 block text-xs font-medium text-[#1B1E28]">分组</label>
          <Input v-model="editGroup" placeholder="例如：角色 / 场景" />
        </div>

        <!-- Per-artist exclude keywords -->
        <div class="space-y-2 border-t border-[#F0F3FA] pt-3">
          <label class="block text-xs font-medium text-[#1B1E28]">排除词（可选）</label>
          <div class="flex gap-2">
            <Input
              v-model="excludeDraft"
              placeholder="命中即隐藏，逗号/顿号可填多个，如：抽奖、转发"
              class="h-9 text-xs"
              @paste="handleEditTagPaste($event, 'exclude')"
              @keydown.enter.prevent="addEditTag('exclude')"
            />
            <Button type="button" variant="tonal" size="sm" @click="addEditTag('exclude')">
              <Plus class="h-3.5 w-3.5" />
              <span>添加</span>
            </Button>
          </div>
          <div v-if="editExcludeKeywords.length > 0" class="flex flex-wrap gap-1.5">
            <Badge
              v-for="kw in editExcludeKeywords"
              :key="kw"
              variant="secondary"
              class="pr-1.5"
            >
              <span>{{ kw }}</span>
              <button
                type="button"
                class="ml-0.5 flex h-4 w-4 cursor-pointer items-center justify-center rounded-full hover:bg-[#CBD5E6]/70"
                @click="removeEditTag('exclude', kw)"
              >
                <X class="h-3 w-3" />
              </button>
            </Badge>
          </div>
        </div>

        <!-- Per-artist include whitelist keywords -->
        <div class="space-y-2 border-t border-[#F0F3FA] pt-3">
          <label class="block text-xs font-medium text-[#1B1E28]">只看词（可选）</label>
          <div class="flex gap-2">
            <Input
              v-model="includeDraft"
              placeholder="仅显示含这些词的动态，逗号/顿号分隔，如：#摸鱼、#插画"
              class="h-9 text-xs"
              @paste="handleEditTagPaste($event, 'include')"
              @keydown.enter.prevent="addEditTag('include')"
            />
            <Button type="button" variant="tonal" size="sm" @click="addEditTag('include')">
              <Plus class="h-3.5 w-3.5" />
              <span>添加</span>
            </Button>
          </div>
          <div v-if="editIncludeKeywords.length > 0" class="flex flex-wrap gap-1.5">
            <Badge
              v-for="kw in editIncludeKeywords"
              :key="kw"
              variant="default"
              class="pr-1.5"
            >
              <span>{{ kw }}</span>
              <button
                type="button"
                class="ml-0.5 flex h-4 w-4 cursor-pointer items-center justify-center rounded-full hover:bg-[#B8CFFA]"
                @click="removeEditTag('include', kw)"
              >
                <X class="h-3 w-3" />
              </button>
            </Badge>
          </div>
        </div>

        <div class="flex justify-end gap-2 pt-2">
          <Button variant="ghost" @click="editOpen = false">取消</Button>
          <Button type="submit" :disabled="savingEdit">
            {{ savingEdit ? '保存中...' : '保存' }}
          </Button>
        </div>
      </form>
    </Dialog>

    <!-- JSON Export / Import Dialog -->
    <Dialog v-model:open="transferOpen" title="导入与导出">
      <div class="space-y-4">
        <div class="flex items-center justify-between rounded-2xl bg-[#F6F8FC] p-3.5">
          <span class="text-xs font-medium text-[#1B1E28]">共 {{ artistsStore.artists.length }} 位画师</span>
          <Button variant="tonal" size="sm" @click="handleExportJson">
            <Download class="h-3.5 w-3.5" />
            <span>导出 JSON</span>
          </Button>
        </div>

        <div class="space-y-2">
          <div class="flex items-center justify-between">
            <label class="text-xs font-medium text-[#1B1E28]">导入 JSON</label>
            <input
              ref="fileInputRef"
              type="file"
              accept=".json,application/json"
              class="hidden"
              @change="handleFileSelect"
            />
            <Button variant="outline" size="sm" @click="fileInputRef?.click()">
              <Upload class="h-3.5 w-3.5" />
              <span>选择文件</span>
            </Button>
          </div>
          <textarea
            v-model="importText"
            rows="6"
            placeholder="选择 JSON 文件或直接粘贴内容"
            class="w-full rounded-2xl border border-[#D6DEEC] bg-[#F6F8FC] p-3 font-mono text-xs text-[#1B1E28] outline-none focus:border-[#3B67C7] focus:bg-white"
          />
          <div class="flex justify-end gap-2">
            <Button variant="ghost" @click="transferOpen = false">取消</Button>
            <Button :disabled="importing || !importText.trim()" @click="handleImportJson">
              {{ importing ? '导入中...' : '导入' }}
            </Button>
          </div>
        </div>
      </div>
    </Dialog>
  </div>
</template>
