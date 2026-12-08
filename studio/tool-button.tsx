type Props = {
  action: string;
  label: string;
  glyph: string;
  active: boolean;
  onInvoke: (action: string) => void;
};

export function ToolButton(props: Props) {
  return <button className="op-tool-button" data-action={props.action} aria-label={props.label} aria-pressed={props.active} onClick={() => props.onInvoke(props.action)}>
    <span className="op-tool-glyph" aria-hidden="true">{props.glyph}</span>
  </button>;
}
