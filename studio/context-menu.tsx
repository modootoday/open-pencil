import type { ReactNode } from "react";

type Props = {
  title: string;
  left: string;
  top: string;
  hidden: boolean;
  items: ReactNode;
};

export function ContextMenu(props: Props) {
  return <div className="op-context-menu" role="menu" aria-label={props.title} data-css-left={props.left} data-css-top={props.top} hidden={props.hidden}>{props.items}</div>;
}
