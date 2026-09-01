import { expect, mock, test } from 'bun:test'

import { disposeSurface } from '#core/canvas/renderer/surface'

test('surface disposal releases CanvasKit-owned raster allocation', () => {
  const dispose = mock()
  const surface = { dispose }

  disposeSurface(surface)

  expect(dispose).toHaveBeenCalledTimes(1)
})

test('surface disposal accepts absent in-flight backing surfaces', () => {
  expect(() => disposeSurface(null)).not.toThrow()
  expect(() => disposeSurface(undefined)).not.toThrow()
})
