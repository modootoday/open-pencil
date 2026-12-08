type Props = {
  label: string;
  value: string;
  unit: string;
};

export function InspectorField(props: Props) {
  return <div className="op-field">
    <label className="op-field-label">{props.label}</label>
    <span className="op-field-value">{props.value}</span>
    <span className="op-field-unit">{props.unit}</span>
  </div>;
}
