import type { ReactNode } from "react";

type Props = {
  label: string;
  rows: ReactNode;
  offset: string;
  totalHeight: string;
  visibleCount: string;
  totalCount: string;
};

export function VirtualList(props: Props) {
  return <div className="op-virtual-list" role="tree" aria-label={props.label} data-visible-count={props.visibleCount} data-total-count={props.totalCount}>
    <div className="op-virtual-spacer" data-css-height={props.totalHeight}>
      <div className="op-virtual-window" data-css-margin-top={props.offset}>{props.rows}</div>
    </div>
  </div>;
}
