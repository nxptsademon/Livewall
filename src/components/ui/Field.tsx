import { forwardRef, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from "react";

import { cn } from "@/utils/format";

export const TextInput = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement>>(function TextInput(
  { className, ...props },
  ref,
) {
  return (
    <input
      ref={ref}
      className={cn(
        "h-9 w-full rounded-lg border border-line bg-panel px-3 text-sm text-fg placeholder:text-subtle",
        "transition-colors outline-none hover:bg-hover focus:border-accent focus:bg-panel-solid focus-visible:outline-none",
        className,
      )}
      {...props}
    />
  );
});

export function Select({ className, children, ...props }: SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select
      className={cn(
        "lw-select h-9 rounded-lg border border-line bg-panel pl-3 text-sm text-fg outline-none",
        "transition-colors hover:bg-hover focus:border-accent",
        className,
      )}
      {...props}
    >
      {children}
    </select>
  );
}

/** One row of a settings card: label and hint on the left, control on the right. */
export function SettingRow({
  label,
  hint,
  children,
  stacked,
  disabled,
}: {
  label: ReactNode;
  hint?: ReactNode;
  children?: ReactNode;
  stacked?: boolean;
  disabled?: boolean;
}) {
  return (
    <div
      className={cn(
        "flex gap-4 px-4 py-3 not-last:border-b not-last:border-line",
        stacked ? "flex-col" : "items-center justify-between",
        disabled && "opacity-50",
      )}
    >
      <div className="min-w-0">
        <div className="text-sm text-fg">{label}</div>
        {hint && <div className="mt-0.5 text-xs leading-relaxed text-muted">{hint}</div>}
      </div>
      {children && <div className={cn("shrink-0", stacked && "w-full")}>{children}</div>}
    </div>
  );
}

export function Card({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div className={cn("overflow-hidden rounded-xl border border-line bg-panel backdrop-blur-xl", className)}>
      {children}
    </div>
  );
}

export function SectionTitle({ children, icon }: { children: ReactNode; icon?: ReactNode }) {
  return (
    <h2 className="mb-2 flex items-center gap-2 px-1 text-[13px] font-semibold tracking-wide text-muted">
      {icon}
      {children}
    </h2>
  );
}
