import type { Surface } from 'canvaskit-wasm'

type DisposableSurface = Pick<Surface, 'dispose'>

/**
 * CanvasKit 0.41.1 keeps the pixel allocation of raster-backed surfaces outside the
 * embind object. `delete()` releases only the SkSurface; `dispose()` also frees that
 * allocation before deleting the surface.
 */
export function disposeSurface(surface: DisposableSurface | null | undefined): void {
  surface?.dispose()
}
