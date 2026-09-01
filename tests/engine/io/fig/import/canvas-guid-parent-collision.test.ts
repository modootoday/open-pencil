import { describe, expect, test } from 'bun:test'

import { importNodeChanges } from '@open-pencil/core'
import type { NodeChange } from '@open-pencil/kiwi/fig/codec'
import { generateId } from '@open-pencil/scene-graph'

describe('canvas GUID parent collisions', () => {
  test('keeps nested children under their SceneGraph parent', () => {
    const generated = generateId()
    const localId = Number(generated.split(':')[1])
    expect(Number.isSafeInteger(localId)).toBe(true)

    // importNodeChanges creates a root, a disposable default page, then the
    // two imported pages. The first nested node therefore receives localId + 5.
    // Give the earlier canvas that same GUID to reproduce the namespace clash.
    const collidingCanvasLocalId = localId + 5
    const nodeChanges: NodeChange[] = [
      {
        guid: { sessionID: 0, localID: 0 },
        type: 'DOCUMENT',
        name: 'Document',
        phase: 'CREATED'
      },
      {
        guid: { sessionID: 0, localID: collidingCanvasLocalId },
        parentIndex: { guid: { sessionID: 0, localID: 0 }, position: '!' },
        type: 'CANVAS',
        name: 'Earlier page',
        phase: 'CREATED'
      },
      {
        guid: { sessionID: 0, localID: 1_000_000_000 },
        parentIndex: { guid: { sessionID: 0, localID: 0 }, position: '"' },
        type: 'CANVAS',
        name: 'Target page',
        phase: 'CREATED'
      },
      {
        guid: { sessionID: 1, localID: 1 },
        parentIndex: {
          guid: { sessionID: 0, localID: 1_000_000_000 },
          position: '!'
        },
        type: 'FRAME',
        name: 'Nested parent',
        phase: 'CREATED'
      },
      {
        guid: { sessionID: 1, localID: 2 },
        parentIndex: { guid: { sessionID: 1, localID: 1 }, position: '!' },
        type: 'TEXT',
        name: 'Nested child',
        textData: { characters: 'Preserved' },
        phase: 'CREATED'
      }
    ]

    const graph = importNodeChanges(nodeChanges)
    const earlierPage = graph.getPages().find((page) => page.name === 'Earlier page')
    const targetPage = graph.getPages().find((page) => page.name === 'Target page')
    const nestedParent = graph
      .getChildren(targetPage?.id ?? '')
      .find((node) => node.name === 'Nested parent')

    expect(graph.getChildren(nestedParent?.id ?? '').map((node) => node.name)).toEqual([
      'Nested child'
    ])
    expect(graph.getChildren(earlierPage?.id ?? '').map((node) => node.name)).toEqual([])
  })
})
