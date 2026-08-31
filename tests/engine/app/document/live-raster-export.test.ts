import { beforeAll, describe, expect, test } from 'bun:test'

import { SkiaRenderer } from '@open-pencil/core/canvas'
import { createEditor } from '@open-pencil/core/editor'
import { BUILTIN_IO_FORMATS, IORegistry } from '@open-pencil/core/io'

import { createExportTargetActions } from '@/app/document/export/files'

import { initCanvasKit } from '#cli/headless'

import { expectDefined } from '#tests/helpers/assert'

let ck: Awaited<ReturnType<typeof initCanvasKit>>

beforeAll(async () => {
  ck = await initCanvasKit()
})

describe('live raster export', () => {
  test('prepares layout and clears renderer pictures before encoding', async () => {
    const editor = createEditor()
    const page = expectDefined(editor.graph.getPages()[0], 'page')
    const frame = editor.graph.createNode('FRAME', page.id, {
      width: 64,
      height: 64,
      fills: [
        {
          type: 'SOLID',
          color: { r: 1, g: 0, b: 0, a: 1 },
          opacity: 1,
          visible: true
        }
      ]
    })
    const surface = expectDefined(ck.MakeSurface(1, 1), 'surface')
    const renderer = new SkiaRenderer(ck, surface)
    editor.setCanvasKit(ck, renderer)

    let invalidations = 0
    let preparations = 0
    let restorations = 0
    let renderRequests = 0
    const invalidateAllPictures = renderer.invalidateAllPictures.bind(renderer)
    const prepareForExport = renderer.prepareForExport.bind(renderer)
    const requestRender = editor.requestRender.bind(editor)
    renderer.invalidateAllPictures = () => {
      invalidations++
      invalidateAllPictures()
    }
    renderer.prepareForExport = async (...args) => {
      preparations++
      const restore = await prepareForExport(...args)
      return () => {
        restorations++
        restore()
      }
    }
    editor.requestRender = () => {
      renderRequests++
      requestRender()
    }

    try {
      const actions = createExportTargetActions(
        editor,
        editor.state,
        new IORegistry(BUILTIN_IO_FORMATS)
      )
      const png = await actions.renderExportImage([frame.id], 1, 'PNG', page.id)

      expect(png).not.toBeNull()
      expect(invalidations).toBe(1)
      expect(preparations).toBe(1)
      expect(restorations).toBe(1)
      expect(renderRequests).toBe(1)
    } finally {
      editor.dispose()
      renderer.destroy()
    }
  })
})
