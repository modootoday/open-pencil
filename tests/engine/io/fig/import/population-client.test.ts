import { describe, expect, test } from 'bun:test'

import { SceneGraph } from '@open-pencil/scene-graph'

import {
  type FigPopulationWorkerHandle,
  registerFigPopulationWorker
} from '#core/kiwi/fig/population/client'

function fakeWorker() {
  let terminated = false
  const worker = {
    onmessage: null,
    onerror: null,
    postMessage(message: unknown, transfer: Transferable[]) {
      void message
      void transfer
    },
    terminate() {
      terminated = true
    }
  } satisfies FigPopulationWorkerHandle
  return { worker, wasTerminated: () => terminated }
}

describe('FIG population worker lifecycle', () => {
  test('terminates retained parse workers when lazy worker population is disabled', () => {
    const graph = new SceneGraph()
    const candidate = fakeWorker()

    registerFigPopulationWorker(graph, candidate.worker, { DEV: false })

    expect(candidate.wasTerminated()).toBe(true)
  })

  test('retains parse workers for development lazy population', () => {
    const graph = new SceneGraph()
    const candidate = fakeWorker()

    registerFigPopulationWorker(graph, candidate.worker, { DEV: true })

    expect(candidate.wasTerminated()).toBe(false)
  })
})
