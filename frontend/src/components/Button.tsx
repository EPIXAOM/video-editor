import type { ButtonHTMLAttributes, Ref } from "react";
import { type AppCommand, type CommandId, commands, tooltip } from "../commands";
import { useApp } from "../stores/app";
import { usePreferences } from "../stores/preferences";

const STYLE = {
  primary: "bg-ink text-base-bg font-semibold hover:bg-white",
  normal: "border border-line bg-panel hover:border-muted",
  quiet: "hover:bg-raised",
};

export function Button({
  variant = "normal",
  className = "",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: keyof typeof STYLE; ref?: Ref<HTMLButtonElement> }) {
  return (
    <button
      type="button"
      className={`inline-flex h-9 items-center justify-center gap-2 rounded-md px-3 text-sm whitespace-nowrap disabled:pointer-events-none disabled:opacity-40 ${STYLE[variant]} ${className}`}
      {...props}
    />
  );
}

export function CommandButton({ id, showLabel = false, variant = "quiet", text }: {
  id: CommandId;
  showLabel?: boolean;
  variant?: keyof typeof STYLE;
  /** ชื่อสั้นที่แสดงบนปุ่ม ชื่อเต็มยังอยู่ใน tooltip และสำหรับโปรแกรมอ่านหน้าจอ */
  text?: string;
}) {
  const command: AppCommand = commands[id];
  const enabled = useApp(command.enabled);
  // วาดใหม่เมื่อคีย์ลัดเปลี่ยน คำแนะนำบนปุ่มจึงตรงกับคีย์ที่ใช้อยู่
  usePreferences((s) => s.value?.shortcuts);
  const Icon = command.icon;
  return (
    <Button
      variant={variant}
      disabled={!enabled}
      title={tooltip(command)}
      aria-label={command.label}
      onClick={command.run}
      className={showLabel ? "" : "w-9 px-0"}
    >
      <Icon size={18} aria-hidden />
      {showLabel && (text ?? command.label)}
    </Button>
  );
}
