import type { ReactNode } from "react";
import { VirtualList } from "./virtual-list";

type Props = {
  pageName: string;
  pages: ReactNode;
  rows: ReactNode;
  offset: string;
  totalHeight: string;
  visibleCount: string;
  totalCount: string;
};

export function LayerPanel(props: Props) {
  return <aside className="op-panel op-layer-panel" aria-label="Layers">
    <div className="op-panel-header"><h2>Layers</h2><span className="op-panel-hint">{props.pageName}</span></div>
    <nav className="op-page-tabs" aria-label="Pages">{props.pages}</nav>
    <VirtualList label="Layer tree" rows={props.rows} offset={props.offset} totalHeight={props.totalHeight} visibleCount={props.visibleCount} totalCount={props.totalCount}/>
  </aside>;
}
