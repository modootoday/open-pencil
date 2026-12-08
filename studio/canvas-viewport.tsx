import type { ReactNode } from "react";

type Props = {
  hud: string;
  menu: ReactNode;
};

export function CanvasViewport(props: Props) {
  return <section className="op-canvas-viewport" aria-label="Canvas viewport">
    <div id="op-canvas" className="op-canvas" role="application" aria-label="Design canvas"/>
    <div className="op-canvas-hud" role="status">{props.hud}</div>
    {props.menu}
  </section>;
}
