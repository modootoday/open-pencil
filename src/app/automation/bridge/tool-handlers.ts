import { renderTreeNode } from '@open-pencil/core/design-jsx'
import type { FigmaAPI } from '@open-pencil/core/figma-api'
import { computeAllLayouts } from '@open-pencil/core/layout'
import { ALL_TOOLS, registerComponentCatalog } from '@open-pencil/core/tools'
import type { JSONObject } from '@open-pencil/scene-graph/primitives'

import type { AutomationTarget } from '@/app/automation/bridge/target'
import { ensureGraphFonts } from '@/app/editor/fonts'
import { useLibraryService } from '@/app/libraries'

type FigmaFactory = (store: AutomationTarget['store'], pageId?: string) => FigmaAPI

async function syncLiveViewState(
  target: AutomationTarget,
  figma: FigmaAPI,
  toolName: string,
  result: unknown
): Promise<void> {
  const store = target.store
  if (toolName === 'switch_page' && result && typeof result === 'object') {
    const pageId = (result as JSONObject).id
    if (typeof pageId === 'string' && pageId !== store.state.currentPageId) {
      await store.switchPage(pageId)
    }
    return
  }
  if (toolName === 'select_nodes') {
    if (target.pageId !== store.state.currentPageId) await store.switchPage(target.pageId)
    store.select(figma.currentPage.selection.map((node) => node.id))
    return
  }
  if (toolName !== 'viewport_zoom_to_fit' || !result || typeof result !== 'object') return

  const bounds = (result as JSONObject).bounds
  if (!bounds || typeof bounds !== 'object' || Array.isArray(bounds)) return
  const { x, y, width, height } = bounds as JSONObject
  if (
    typeof x !== 'number' ||
    typeof y !== 'number' ||
    typeof width !== 'number' ||
    typeof height !== 'number'
  ) {
    return
  }
  if (target.pageId !== store.state.currentPageId) await store.switchPage(target.pageId)
  store.zoomToBounds(x, y, x + width, y + height)
}

export function createAutomationToolHandler(makeFigma: FigmaFactory) {
  async function handleToolRender(
    target: AutomationTarget,
    toolArgs: Record<string, unknown>
  ): Promise<unknown> {
    const store = target.store
    const tree = toolArgs.tree as Parameters<typeof renderTreeNode>[1]
    const replaceId =
      typeof toolArgs.replace_id === 'string' ? toolArgs.replace_id : undefined
    let parentId =
      typeof toolArgs.parent_id === 'string' ? toolArgs.parent_id : target.pageId
    let replaceIndex = -1
    let x = typeof toolArgs.x === 'number' ? toolArgs.x : undefined
    let y = typeof toolArgs.y === 'number' ? toolArgs.y : undefined

    if (replaceId) {
      const targetNode = store.graph.getNode(replaceId)
      if (targetNode?.parentId) {
        parentId = targetNode.parentId
        x ??= targetNode.x
        y ??= targetNode.y
        const parent = store.graph.getNode(parentId)
        if (parent) replaceIndex = parent.childIds.indexOf(replaceId)
      }
    }

    const result = await renderTreeNode(store.graph, tree, {
      parentId,
      x,
      y
    })
    if (replaceId && replaceIndex >= 0) {
      store.graph.reorderChild(result.id, parentId, replaceIndex)
      store.graph.deleteNode(replaceId)
    } else if (typeof toolArgs.insert_index === 'number') {
      store.graph.reorderChild(result.id, parentId, toolArgs.insert_index)
    }
    await ensureGraphFonts(store.graph, [result.id], store.renderer)
    computeAllLayouts(store.graph, target.pageId)
    store.requestRender()
    store.flashNodes([result.id])
    return {
      ok: true,
      result: { id: result.id, name: result.name, type: result.type, children: result.childIds }
    }
  }

  return async function handleTool(target: AutomationTarget, args: unknown): Promise<unknown> {
    const toolName = (args as { name?: string }).name
    const toolArgs = (args as { args?: Record<string, unknown> }).args ?? {}
    if (!toolName) throw new Error('Missing "name" in args')

    if (toolName === 'render' && toolArgs.tree) {
      return handleToolRender(target, toolArgs)
    }

    const def = ALL_TOOLS.find((t) => t.name === toolName)
    if (!def) throw new Error(`Unknown tool: ${toolName}`)
    const store = target.store
    const libraryService = useLibraryService()
    libraryService.bindEditor(store)
    registerComponentCatalog(store.graph, libraryService)
    const figma = makeFigma(store, target.pageId)
    const result = await def.execute(figma, toolArgs)

    await syncLiveViewState(target, figma, toolName, result)

    if (def.mutates) {
      const pageNode = store.graph.getNode(figma.currentPageId)
      if (pageNode) await ensureGraphFonts(store.graph, pageNode.childIds, store.renderer)
      computeAllLayouts(store.graph, figma.currentPageId)
      store.requestRender()
      store.flashNodes(extractNodeIds(result))
    }
    return { ok: true, result }
  }
}

function extractNodeIds(result: unknown): string[] {
  if (!result || typeof result !== 'object') return []
  const obj = result as JSONObject
  if (typeof obj.deleted === 'string') return []
  const ids: string[] = []
  if (typeof obj.id === 'string') ids.push(obj.id)
  if (Array.isArray(obj.results)) {
    for (const item of obj.results) {
      if (item && typeof item === 'object' && typeof (item as JSONObject).id === 'string')
        ids.push((item as JSONObject).id as string)
    }
  }
  return ids
}
