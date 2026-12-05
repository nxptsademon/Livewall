import { cn } from "@/utils/format";

interface SwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  label?: string;
}

export function Switch({ checked, onChange, disabled, label }: SwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn(
        "relative inline-flex h-5 w-10 shrink-0 items-center rounded-full border transition-colors duration-200",
        "disabled:cursor-default disabled:opacity-45",
        checked ? "border-accent bg-accent" : "border-muted/60 bg-transparent hover:bg-hover",
      )}
    >
      <span
        className={cn(
          "absolute size-3 rounded-full transition-all duration-200 ease-out",
          checked ? "left-[22px] size-3.5 bg-accent-contrast" : "left-[4px] bg-muted",
        )}
      />
    </button>
  );
}
