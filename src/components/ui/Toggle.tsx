export function Toggle({
  checked,
  onChange,
  label,
  id,
  'aria-describedby': describedBy,
  disabled = false,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  id?: string;
  'aria-describedby'?: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      id={id}
      role="switch"
      aria-label={label}
      aria-describedby={describedBy}
      aria-checked={checked}
      className="toggle-switch"
      data-active={checked || undefined}
      disabled={disabled}
      onClick={() => onChange(!checked)}
    >
      <span />
    </button>
  );
}
