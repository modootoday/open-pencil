import type { ReactNode } from "react";

type Props = {
  orientation: string;
  start: ReactNode;
  end: ReactNode;
  startSize: string;
  endSize: string;
  startHidden: boolean;
  endHidden: boolean;
};

export function SplitPane(props: Props) {
  return <div className="op-split-pane" data-orientation={props.orientation}>
    <div className="op-split-start" data-css-flex-basis={props.startSize} hidden={props.startHidden}>{props.start}</div>
    <div className="op-split-divider" role="separator" aria-orientation={props.orientation}/>
    <div className="op-split-end" data-css-flex-basis={props.endSize} hidden={props.endHidden}>{props.end}</div>
  </div>;
}
