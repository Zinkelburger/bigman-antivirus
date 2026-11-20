import { Lock } from "lucide-react";
import { useId } from "react";

interface ToggleProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  description?: string | undefined;
  disabled?: boolean;
  /** Who decided this setting, such as "Set by your organization": it is then shown as its state, with a lock, and no switch. */
  lockedBy?: string | undefined;
}

export function Toggle({ checked, onChange, label, description, disabled = false, lockedBy }: ToggleProps) {
  const id = useId();
  // A setting decided elsewhere is shown as what it is, not as a control that cannot be used.
  if (lockedBy) {
    return (
      <div className="flex flex-col">
        <span className="text-body font-semibold text-ink">{label}</span>
        <span className="flex items-center gap-1 text-small text-ink">
          <Lock aria-hidden size={13} strokeWidth={2} />
          {checked ? "On" : "Off"}. {lockedBy}.
        </span>
        {description && <span className="text-small text-ink-muted">{description}</span>}
      </div>
    );
  }
  const described = [description ? `${id}-description` : null, lockedBy ? `${id}-locked` : null].filter(Boolean).join(" ");
  return (
    <div className="flex items-start justify-between gap-4">
      <div className="flex flex-col">
        <label htmlFor={id} className="text-body font-semibold text-ink">
          {label}
        </label>
        {lockedBy && (
          <span id={`${id}-locked`} className="flex items-center gap-1 text-small text-ink">
            <Lock aria-hidden size={13} strokeWidth={2} />
            {lockedBy}
          </span>
        )}
        {description && (
          <span id={`${id}-description`} className="text-small text-ink-muted">
            {description}
          </span>
        )}
      </div>
      <button
        id={id}
        type="button"
        role="switch"
        aria-checked={checked}
        aria-describedby={described || undefined}
        disabled={disabled || lockedBy !== undefined}
        onClick={() => onChange(!checked)}
        className={`relative mt-0.5 h-5 w-9 shrink-0 cursor-pointer rounded-full border transition-colors duration-150 disabled:cursor-not-allowed disabled:opacity-50 ${checked ? "border-accent bg-accent" : "border-rule-strong bg-sunken"}`}
      >
        <span
          aria-hidden
          className={`absolute top-0.5 size-3.5 rounded-full transition-[left] duration-150 ${checked ? "left-[18px] bg-accent-ink" : "left-0.5 bg-ink-muted"}`}
        />
      </button>
    </div>
  );
}
