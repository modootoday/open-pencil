type Props = {
  nodeId: string;
  label: string;
  kind: string;
  glyph: string;
  indent: string;
  selected: boolean;
  hovered: boolean;
  hidden: boolean;
  onSelect: (nodeId: string) => void;
};

export function LayerRow(props: Props) {
  return <button className="op-layer-row" role="treeitem" aria-selected={props.selected} aria-current={props.hovered} aria-disabled={props.hidden} data-action={props.nodeId} data-css-padding-left={props.indent} onClick={() => props.onSelect(props.nodeId)}>
    <span className="op-layer-glyph" aria-hidden="true">{props.glyph}</span>
    <span className="op-layer-label">{props.label}</span>
    <span className="op-layer-kind">{props.kind}</span>
  </button>;
}
