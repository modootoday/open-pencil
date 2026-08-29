import { describe, expect, test } from 'bun:test'

import { SceneGraph } from '@open-pencil/scene-graph'

import { handleExport } from '@/app/automation/bridge/export-handlers'
import { makeFigmaFromStore } from '@/app/automation/bridge/figma-factory'
import type { AutomationTarget } from '@/app/automation/bridge/target'
import type { EditorStore } from '@/app/editor/active-store'

function makeStore() {
  const graph = new SceneGraph()
  const initialPage = graph.getPages()[0]
  if (!initialPage) throw new Error('Expected the default page')
  const page = graph.createNode('CANVAS', graph.rootId, { name: 'Target page' })
  const frame = graph.createNode('FRAME', page.id, {
    name: 'Target frame',
    width: 320,
    height: 200
  })
  const calls: Array<{ ids: string[]; scale: number; format: string; pageId?: string }> = []
  const store = {
    graph,
    renderer: null,
    state: {
      currentPageId: initialPage.id,
      selectedIds: new Set<string>(),
      panX: 0,
      panY: 0,
      zoom: 1
    },
    renderExportImage: async (ids: string[], scale: number, format: string, pageId?: string) => {
      calls.push({ ids, scale, format, pageId })
      return new Uint8Array([1, 2, 3])
    }
  } as EditorStore
  return { store, page, frame, calls }
}

describe('automation page-targeted raster export', () => {
  test('forwards the Figma API target page to the renderer', async () => {
    const { store, page, frame, calls } = makeStore()
    Object.assign(globalThis, { window: { innerWidth: 1440, innerHeight: 960 } })
    const figma = makeFigmaFromStore(store, page.id)

    await figma.exportImage?.([frame.id], { scale: 0.5, format: 'PNG' })

    expect(calls).toEqual([{ ids: [frame.id], scale: 0.5, format: 'PNG', pageId: page.id }])
  })

  test('forwards the raw automation export target page to the renderer', async () => {
    const { store, page, frame, calls } = makeStore()
    const target = {
      store,
      documentId: 'document-1',
      documentName: 'Document',
      pageId: page.id,
      pageName: page.name
    } satisfies AutomationTarget

    await handleExport(target, { nodeIds: [frame.id], scale: 1, format: 'PNG' })

    expect(calls).toEqual([{ ids: [frame.id], scale: 1, format: 'PNG', pageId: page.id }])
  })
})
