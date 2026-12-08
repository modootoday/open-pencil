import type { ReactNode } from "react";
import { SplitPane } from "./split-pane";

type Props = {
  toolbar: ReactNode;
  layers: ReactNode;
  canvas: ReactNode;
  inspector: ReactNode;
  status: ReactNode;
  layersSize: string;
  inspectorSize: string;
  layersHidden: boolean;
  inspectorHidden: boolean;
};

export function StudioApp(props: Props) {
  return <main className="op-studio-shell">
    {props.toolbar}
    <div className="op-studio-body">
      <SplitPane orientation="horizontal" start={props.layers} end={<SplitPane orientation="horizontal" start={props.canvas} end={props.inspector} startSize="" endSize={props.inspectorSize} startHidden={false} endHidden={props.inspectorHidden}/>} startSize={props.layersSize} endSize="" startHidden={props.layersHidden} endHidden={false}/>
    </div>
    {props.status}
  </main>;
}
