import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Check, type LucideIcon } from "lucide-react";
import { type AppCommand, type CommandId, commands } from "../commands";
import { useApp } from "../stores/app";

export interface MenuRequest {
  x: number;
  y: number;
  /** ปุ่มที่เปิดเมนู กดซ้ำเพื่อปิด และได้โฟกัสคืนเมื่อกด Esc */
  anchor?: HTMLElement;
  items: (CommandId | MenuEntry)[];
}

/** รายการเฉพาะของสิ่งที่คลิก ซึ่งไม่ใช่คำสั่งทั่วไปของโปรแกรม */
export type MenuEntry =
  | { heading: string }
  | { label: string; icon?: LucideIcon; checked?: boolean; disabled?: boolean; run: () => void };

export function ContextMenu({ request, onClose }: { request: MenuRequest; onClose: () => void }) {
  const menu = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState({ left: request.x, top: request.y });

  useLayoutEffect(() => {
    const box = menu.current?.getBoundingClientRect();
    if (!box) return;
    setPosition({
      left: Math.max(0, Math.min(request.x, innerWidth - box.width - 4)),
      top: Math.max(0, Math.min(request.y, innerHeight - box.height - 4)),
    });
    menu.current?.querySelector<HTMLButtonElement>("button:enabled")?.focus();
  }, [request]);

  useEffect(() => {
    const outside = (e: PointerEvent) => {
      if (!menu.current?.contains(e.target as Node) && !request.anchor?.contains(e.target as Node)) onClose();
    };
    addEventListener("pointerdown", outside);
    addEventListener("blur", onClose);
    return () => {
      removeEventListener("pointerdown", outside);
      removeEventListener("blur", onClose);
    };
  }, [onClose, request]);

  const move = (step: number) => {
    const buttons = [...(menu.current?.querySelectorAll<HTMLButtonElement>("button:enabled") ?? [])];
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
    buttons[(index + step + buttons.length) % buttons.length]?.focus();
  };

  return (
    <div
      ref={menu}
      role="menu"
      style={position}
      onKeyDown={(e) => {
        if (e.key === "Escape" || e.key === "Tab") {
          onClose();
          request.anchor?.focus();
        }
        else if (e.key === "ArrowDown") move(1);
        else if (e.key === "ArrowUp") move(-1);
        else return;
        e.preventDefault();
      }}
      className="fixed z-50 max-h-screen min-w-60 overflow-y-auto rounded-md border border-line bg-raised p-1 text-sm shadow-xl"
    >
      {request.items.map((item, i) => {
        if (typeof item === "string") return <Item key={item} command={commands[item]} onDone={onClose} />;
        if ("heading" in item) {
          return <p key={item.heading} className="mt-1 border-t border-line px-3 pt-2 pb-1 text-xs text-muted first:mt-0 first:border-t-0">{item.heading}</p>;
        }
        return <Entry key={`${i} ${item.label}`} entry={item} onDone={onClose} />;
      })}
    </div>
  );
}

const ROW = "flex w-full items-center gap-3 rounded px-3 py-2 text-left hover:bg-line focus:bg-line focus:outline-none disabled:opacity-40";

function Entry({ entry, onDone }: { entry: Exclude<MenuEntry, { heading: string }>; onDone: () => void }) {
  const { label, checked, disabled, run } = entry;
  const Icon = entry.icon ?? Check;
  return (
    <button
      type="button" disabled={disabled} className={ROW}
      {...(checked === undefined ? { role: "menuitem" } : { role: "menuitemcheckbox", "aria-checked": checked })}
      onClick={() => {
        onDone();
        run();
      }}
    >
      <Icon size={16} aria-hidden className={checked === false ? "invisible" : ""} />
      <span className="max-w-80 flex-1 truncate">{label}</span>
    </button>
  );
}

function Item({ command, onDone }: { command: AppCommand; onDone: () => void }) {
  const enabled = useApp(command.enabled);
  const Icon = command.icon;
  return (
    <button
      type="button"
      role="menuitem"
      disabled={!enabled}
      onClick={() => {
        onDone();
        command.run();
      }}
      className={ROW}
    >
      <Icon size={16} aria-hidden />
      <span className="flex-1">{command.label}</span>
      {command.key && <span className="text-xs text-muted">{command.key.text}</span>}
    </button>
  );
}
