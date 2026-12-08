import { InspectorField } from "./inspector-field";

type Props = {
  nodeName: string;
  nodeKind: string;
  x: string;
  y: string;
  width: string;
  height: string;
  opacity: string;
  radius: string;
  fillHex: string;
  fillOpacity: string;
  strokeHex: string;
  strokeWeight: string;
  layoutMode: string;
  itemSpacing: string;
  padding: string;
  fontFamily: string;
  fontStyle: string;
  fontSize: string;
  lineHeight: string;
  letterSpacing: string;
  characters: string;
};

export function Inspector(props: Props) {
  return <aside className="op-panel op-inspector" aria-label="Inspector">
    <div className="op-panel-header"><h2>{props.nodeName}</h2><span className="op-panel-hint">{props.nodeKind}</span></div>
    <section className="op-section" aria-label="Metrics">
      <h3>Metrics</h3>
      <InspectorField label="X" value={props.x} unit="px"/>
      <InspectorField label="Y" value={props.y} unit="px"/>
      <InspectorField label="W" value={props.width} unit="px"/>
      <InspectorField label="H" value={props.height} unit="px"/>
      <InspectorField label="Opacity" value={props.opacity} unit="%"/>
      <InspectorField label="Radius" value={props.radius} unit="px"/>
    </section>
    <section className="op-section" aria-label="Fills">
      <h3>Fill</h3>
      <InspectorField label="Color" value={props.fillHex} unit={props.fillOpacity}/>
      <InspectorField label="Stroke" value={props.strokeHex} unit={props.strokeWeight}/>
    </section>
    <section className="op-section" aria-label="Layout">
      <h3>Auto layout</h3>
      <InspectorField label="Mode" value={props.layoutMode} unit=""/>
      <InspectorField label="Gap" value={props.itemSpacing} unit="px"/>
      <InspectorField label="Pad" value={props.padding} unit="px"/>
    </section>
    <section className="op-section" aria-label="Typography">
      <h3>Typography</h3>
      <InspectorField label="Font" value={props.fontFamily} unit={props.fontStyle}/>
      <InspectorField label="Size" value={props.fontSize} unit="px"/>
      <InspectorField label="Line" value={props.lineHeight} unit="px"/>
      <InspectorField label="Track" value={props.letterSpacing} unit="px"/>
      <p className="op-text-preview">{props.characters}</p>
    </section>
  </aside>;
}
