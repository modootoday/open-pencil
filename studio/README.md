# OpenPencil Studio UI

Optional pure-Rust native desktop Studio shell (`openpencil studio [file.fig]`, built with `--features studio`).

## Layout

- Rust host, reducer, canvas painter and window loop: `crates/open-pencil-cli/src/studio/`
- React/TSX workspace components (this directory), parsed by `meari` at runtime and rendered by
  `blitz` through a small static renderer in `crates/open-pencil-cli/src/studio/ui.rs`:

| File | Component | Role |
| --- | --- | --- |
| `app.tsx` | `StudioApp` | Shell: toolbar, split panes, status bar |
| `split-pane.tsx` | `SplitPane` | Resizable-width start/end panes |
| `toolbar.tsx`, `tool-button.tsx` | `Toolbar`, `ToolButton` | Dark toolbar with tools and zoom controls |
| `layer-panel.tsx`, `virtual-list.tsx`, `layer-row.tsx` | `LayerPanel`, `VirtualList`, `LayerRow` | Windowed layer tree |
| `canvas-viewport.tsx` | `CanvasViewport` | Hosts the `#op-canvas` custom paint surface |
| `inspector.tsx`, `inspector-field.tsx` | `Inspector`, `InspectorField` | Metrics, fills, layout, typography |
| `context-menu.tsx`, `context-action.tsx` | `ContextMenu`, `ContextAction` | Context actions |
| `status-bar.tsx` | `StatusBar` | Document summary |
| `studio.css` | n/a | Figma-like dark theme |

## Conventions

- Props are `string`, `boolean`, `ReactNode` or callbacks only (the `meari` bounded TSX subset).
- Dynamic numbers are formatted by the host and passed as strings.
- `data-css-<property>` attributes become inline CSS (for example `data-css-flex-basis`).
- `data-action` carries the action id resolved by the host when an element is clicked.
- The canvas itself is painted by Rust (`anyrender` scene) into the `#op-canvas` element.
