import type { ReactNode } from "react";

export const SETTING_FIELD = "h-9 rounded-md border border-line bg-base-bg px-2 text-sm";

/** หนึ่งค่าในหน้าตั้งค่า คำอธิบายใส่เฉพาะที่จำเป็นและไม่เกินหนึ่งบรรทัด */
export function SettingRow({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="flex min-h-12 items-center justify-between gap-6 py-1.5 text-sm">
      <span className="min-w-0">
        {label}
        {hint && <span className="block text-xs text-muted">{hint}</span>}
      </span>
      {children}
    </label>
  );
}

export function Switch({ checked, onChange }: { checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <input
      type="checkbox" role="switch" checked={checked} onChange={(e) => onChange(e.target.checked)}
      className="relative h-5 w-9 shrink-0 cursor-pointer appearance-none rounded-full bg-line transition-colors before:absolute before:top-0.5 before:left-0.5 before:size-4 before:rounded-full before:bg-ink before:transition-transform checked:bg-accent checked:before:translate-x-4 checked:before:bg-base-bg"
    />
  );
}

/** เลือกหนึ่งจากไม่กี่อย่าง เห็นครบโดยไม่ต้องเปิดรายการ */
export function Segments<T extends string>({ label, value, options, onChange }: {
  label: string; value: T; options: Record<T, string>; onChange: (value: T) => void;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="flex shrink-0 gap-1 rounded-md bg-base-bg p-1">
      {(Object.entries(options) as [T, string][]).map(([key, text]) => (
        <label
          key={key}
          className={`flex h-7 min-w-14 cursor-pointer items-center justify-center rounded px-3 text-sm has-focus-visible:outline-2 has-focus-visible:outline-accent ${value === key ? "bg-raised text-ink" : "text-muted hover:text-ink"}`}
        >
          <input type="radio" name={label} checked={value === key} onChange={() => onChange(key)} className="sr-only" />
          {text}
        </label>
      ))}
    </div>
  );
}
