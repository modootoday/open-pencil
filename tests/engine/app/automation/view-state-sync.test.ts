import 'fake-indexeddb/auto'

import { describe, expect, test } from 'bun:test'
import * as fakeIndexedDB from 'fake-indexeddb'

import { SceneGraph } from '@open-pencil/scene-graph'

import { makeFigmaFromStore } from '@/app/automation/bridge/figma-factory'
import type { AutomationTarget } from '@/app/automation/bridge/target'
import { createAutomationToolHandler } from '@/app/automation/bridge/tool-handlers'
import type { EditorStore } from '@/app/editor/active-store'

function makeStore() {
  const graph = new SceneGraph()
  const initialPage = graph.getPages()[0]
  if (!initialPage) throw new Error('Expected the default page')
  const page = graph.createNode('CANVAS', graph.rootId, { name: 'Target page' })
  const frame = graph.createNode('FRAME', page.id, {
    name: 'Target frame',
    x: 1520,
    y: 100,
    width: 1440,
    height: 960
  })
  const state = {
    currentPageId: initialPage.id,
    selectedIds: new Set<string>(),
    panX: 0,
    panY: 0,
    zoom: 1
  }
  const store = {
    graph,
    renderer: null,
    state,
    switchPage: async (pageId: string) => {
      state.currentPageId = pageId
      state.selectedIds = new Set()
    },
    select: (ids: string[]) => {
      state.selectedIds = new Set(ids)
    },
    zoomToBounds: (_minX: number, _minY: number, _maxX: number, _maxY: number) => undefined,
    requestRender: () => undefined,
    flashNodes: () => undefined
  } as EditorStore
  const target = {
    store,
    documentId: 'document-1',
    documentName: 'Document',
    pageId: initialPage.id,
    pageName: initialPage.name
  } satisfies AutomationTarget
  return { store, target, initialPage, page, frame }
}

function installBrowserGlobals() {
  Object.assign(globalThis, fakeIndexedDB)
  const window = { innerWidth: 1440, innerHeight: 960, indexedDB: fakeIndexedDB.indexedDB }
  Object.assign(globalThis, { window })
}

describe('automation view-state synchronization', () => {
  test('switch_page updates the live editor page', async () => {
    const { store, target, page } = makeStore()
    installBrowserGlobals()
    const handleTool = createAutomationToolHandler(makeFigmaFromStore)

    await handleTool(target, { name: 'switch_page', args: { page: page.id } })

    expect(store.state.currentPageId).toBe(page.id)
  })

  test('select_nodes updates the live editor selection on the target page', async () => {
    const { store, target, page, frame } = makeStore()
    installBrowserGlobals()
    const handleTool = createAutomationToolHandler(makeFigmaFromStore)

    await handleTool(
      { ...target, pageId: page.id, pageName: page.name },
      { name: 'select_nodes', args: { ids: [frame.id] } }
    )

    expect(store.state.currentPageId).toBe(page.id)
    expect([...store.state.selectedIds]).toEqual([frame.id])
  })

  test('viewport_zoom_to_fit updates the live editor viewport', async () => {
    const { store, target, page, frame } = makeStore()
    installBrowserGlobals()
    let fittedBounds: number[] | undefined
    store.zoomToBounds = (minX, minY, maxX, maxY) => {
      fittedBounds = [minX, minY, maxX, maxY]
    }
    const handleTool = createAutomationToolHandler(makeFigmaFromStore)

    await handleTool(
      { ...target, pageId: page.id, pageName: page.name },
      { name: 'viewport_zoom_to_fit', args: { ids: [frame.id] } }
    )

    expect(fittedBounds).toEqual([1520, 100, 2960, 1060])
  })

  test('preprocessed render trees preserve replace_id semantics', async () => {
    const { store, target, initialPage } = makeStore()
    installBrowserGlobals()
    const placeholder = store.graph.createNode('FRAME', initialPage.id, {
      name: 'Placeholder',
      x: 420,
      y: 96,
      width: 320,
      height: 200
    })
    const trailing = store.graph.createNode('FRAME', initialPage.id, {
      name: 'Trailing sibling',
      width: 320,
      height: 200
    })
    const handleTool = createAutomationToolHandler(makeFigmaFromStore)

    const response = (await handleTool(target, {
      name: 'render',
      args: {
        replace_id: placeholder.id,
        tree: {
          type: 'frame',
          props: { name: 'Replacement', width: 320, height: 200 },
          children: []
        }
      }
    })) as { result: { id: string } }

    expect(store.graph.getNode(placeholder.id)).toBeUndefined()
    expect(store.graph.getNode(response.result.id)).toMatchObject({ x: 420, y: 96 })
    expect(store.graph.getNode(initialPage.id)?.childIds).toEqual([
      response.result.id,
      trailing.id
    ])
  })
})
