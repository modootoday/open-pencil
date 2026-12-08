import type { ReactNode } from "react";
import { ToolButton } from "./tool-button";

type Props = {
  documentName: string;
  pageName: string;
  zoomLabel: string;
  activeTool: string;
  tools: ReactNode;
  onInvoke: (action: string) => void;
};

export function Toolbar(props: Props) {
  return <header className="op-toolbar" role="toolbar" aria-label="Studio toolbar">
    <div className="op-toolbar-group op-toolbar-brand">
      <span className="op-brand-mark" aria-hidden="true">OP</span>
      <span className="op-document-name">{props.documentName}</span>
      <span className="op-page-name">{props.pageName}</span>
    </div>
    <div className="op-toolbar-group op-toolbar-tools">{props.tools}</div>
    <div className="op-toolbar-group op-toolbar-view">
      <ToolButton action="zoom:out" label="Zoom out" glyph="-" active={false} onInvoke={props.onInvoke}/>
      <span className="op-zoom-label" role="status">{props.zoomLabel}</span>
      <ToolButton action="zoom:in" label="Zoom in" glyph="+" active={false} onInvoke={props.onInvoke}/>
      <ToolButton action="zoom:fit" label="Zoom to fit" glyph="[]" active={false} onInvoke={props.onInvoke}/>
      <ToolButton action="toggle:layers" label="Toggle layers panel" glyph="L" active={false} onInvoke={props.onInvoke}/>
      <ToolButton action="toggle:inspector" label="Toggle inspector" glyph="I" active={false} onInvoke={props.onInvoke}/>
    </div>
  </header>;
}
