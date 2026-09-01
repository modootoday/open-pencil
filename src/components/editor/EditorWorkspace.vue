<script setup lang="ts">
import { computed, ref } from 'vue'
import { tv } from 'tailwind-variants'
import { useUrlSearchParams } from '@vueuse/core'
import { SplitterGroup, SplitterPanel, SplitterResizeHandle } from 'reka-ui'

import { formatShortcut, useI18n, useViewportKind } from '@open-pencil/vue'

import { useEditorStore } from '@/app/editor/active-store'
import { appMenuShortcut } from '@/app/shell/menu/shortcut'
import { activeTab } from '@/app/tabs'
import CanvasSplitRoot from '@/components/canvas/CanvasSplitRoot.vue'
import CollabPanel from '@/components/CollabPanel/CollabPanel.vue'
import LayersPanel from '@/components/LayersPanel.vue'
import MobileDrawer from '@/components/MobileDrawer.vue'
import MobileHud from '@/components/MobileHud/MobileHud.vue'
import PropertiesPanel from '@/components/PropertiesPanel.vue'
import Tip from '@/components/ui/Tip.vue'
import Toolbar from '@/components/Toolbar/Toolbar.vue'
import { loadEditorLayout, saveEditorLayout } from '@/app/shell/layout-storage'
import splitterTheme from '@/theme/splitter'

const params = useUrlSearchParams('history')
const showChrome = !('no-chrome' in params)
const store = useEditorStore()
const { dialogs } = useI18n()
const { isMobile } = useViewportKind()
const initialEditorLayout = loadEditorLayout()
const horizontalSplitterStyles = tv(splitterTheme)({ direction: 'horizontal' })
const desktopCanvasSlot = ref<HTMLElement | null>(null)
const fallbackCanvasSlot = ref<HTMLElement | null>(null)
const showDesktopChrome = computed(() => !isMobile.value && showChrome && store.state.showUI)
const canvasSlot = computed(() =>
  showDesktopChrome.value ? desktopCanvasSlot.value : fallbackCanvasSlot.value
)
</script>

<template>
  <SplitterGroup
    v-show="showDesktopChrome"
    :key="activeTab?.id"
    direction="horizontal"
    class="flex-1 overflow-hidden"
    @layout="saveEditorLayout"
  >
    <SplitterPanel
      id="layers"
      :default-size="initialEditorLayout[0]"
      :min-size="10"
      :max-size="30"
      class="flex"
    >
      <LayersPanel />
    </SplitterPanel>
    <SplitterResizeHandle
      data-test-id="left-splitter-handle"
      :class="horizontalSplitterStyles.handle()"
    >
      <div :class="horizontalSplitterStyles.divider()" />
    </SplitterResizeHandle>
    <SplitterPanel id="canvas" :default-size="initialEditorLayout[1]" :min-size="30" class="flex">
      <div ref="desktopCanvasSlot" class="relative flex min-w-0 flex-1" />
    </SplitterPanel>
    <SplitterResizeHandle :class="horizontalSplitterStyles.handle()">
      <div :class="horizontalSplitterStyles.divider()" />
    </SplitterResizeHandle>
    <SplitterPanel
      id="properties"
      :default-size="initialEditorLayout[2]"
      :min-size="10"
      :max-size="30"
      class="flex flex-col"
    >
      <div class="flex shrink-0 items-center justify-between border-b border-border px-1.5 py-1.5">
        <CollabPanel />
      </div>
      <PropertiesPanel />
    </SplitterPanel>
  </SplitterGroup>

  <div v-show="!showDesktopChrome" class="flex flex-1 overflow-hidden">
    <div ref="fallbackCanvasSlot" class="relative flex min-w-0 flex-1" />
    <MobileDrawer v-if="isMobile && showChrome && store.state.showUI" />
  </div>

  <Teleport v-if="canvasSlot" :to="canvasSlot">
    <CanvasSplitRoot />
    <MobileHud v-if="isMobile && showChrome && store.state.showUI" />
    <Toolbar v-if="showChrome && store.state.showUI" />
    <div
      v-if="showChrome && !store.state.showUI && !isMobile"
      class="absolute top-7 left-7 z-10 flex items-center gap-2 rounded-lg border border-border bg-panel px-2 py-1 shadow-sm"
    >
      <img src="/favicon-32.png" class="size-4" alt="OpenPencil" />
      <span data-test-id="editor-document-name" class="text-xs text-surface">{{
        store.state.documentName
      }}</span>
      <Tip
        :label="dialogs.showUI({ shortcut: formatShortcut(appMenuShortcut('toggle-ui')) ?? '' })"
      >
        <button
          data-test-id="editor-show-ui"
          class="ml-1 flex size-6 cursor-pointer items-center justify-center rounded text-muted transition-colors hover:bg-hover hover:text-surface"
          @click="store.state.showUI = true"
        >
          <icon-lucide-sidebar class="size-3.5" />
        </button>
      </Tip>
    </div>
  </Teleport>
</template>
