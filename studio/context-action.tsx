type Props = {
  action: string;
  label: string;
  shortcut: string;
  disabled: boolean;
  onInvoke: (action: string) => void;
};

export function ContextAction(props: Props) {
  return <button className="op-context-action" role="menuitem" data-action={props.action} disabled={props.disabled} onClick={() => props.onInvoke(props.action)}>
    <span className="op-context-label">{props.label}</span>
    <span className="op-context-shortcut">{props.shortcut}</span>
  </button>;
}
