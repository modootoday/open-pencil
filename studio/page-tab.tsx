type Props = {
  action: string;
  label: string;
  selected: boolean;
  onInvoke: (action: string) => void;
};

export function PageTab(props: Props) {
  return <button className="op-page-tab" role="tab" aria-selected={props.selected} data-action={props.action} onClick={() => props.onInvoke(props.action)}>{props.label}</button>;
}
