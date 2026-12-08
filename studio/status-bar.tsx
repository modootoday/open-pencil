type Props = {
  summary: string;
  selection: string;
  platform: string;
};

export function StatusBar(props: Props) {
  return <footer className="op-status-bar" role="contentinfo">
    <span className="op-status-summary">{props.summary}</span>
    <span className="op-status-selection">{props.selection}</span>
    <span className="op-status-platform">{props.platform}</span>
  </footer>;
}
