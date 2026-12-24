import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { type AppCommand, type CommandId, commands } from "../commands";
import { useApp } from "../stores/app";

export interface MenuRequest {
  x: number;
  y: number;
  items: CommandId[];
}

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
      if (!menu.current?.contains(e.target as Node)) onClose();
    };
    addEventListener("pointerdown", outside);
    addEventListener("blur", onClose);
    return () => {
      removeEventListener("pointerdown", outside);
      removeEventListener("blur", onClose);
    };
  }, [onClose]);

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
        if (e.key === "Escape" || e.key === "Tab") onClose();
        else if (e.key === "ArrowDown") move(1);
        else if (e.key === "ArrowUp") move(-1);
        else return;
        e.preventDefault();
      }}
      className="fixed z-50 min-w-60 rounded-md border border-line bg-raised p-1 text-sm shadow-xl"
    >
      {request.items.map((id) => (
        <Item key={id} command={commands[id]} onDone={onClose} />
      ))}
    </div>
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
      className="flex w-full items-center gap-3 rounded px-3 py-2 text-left hover:bg-line focus:bg-line focus:outline-none disabled:opacity-40"
    >
      <Icon size={16} aria-hidden />
      <span className="flex-1">{command.label}</span>
      {command.key && <span className="text-xs text-muted">{command.key.text}</span>}
    </button>
  );
}
