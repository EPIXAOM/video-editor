import { type ReactNode, useCallback, useRef, useState } from "react";
import { Button } from "./Button";
import { ContextMenu, type MenuRequest } from "./ContextMenu";

/** ปุ่มที่รวมคำสั่งไว้ในเมนู `items` ถูกเรียกตอนเปิด */
export function MenuButton({ label, items, variant = "quiet", className = "", children }: {
  label: string;
  items: () => MenuRequest["items"];
  variant?: "primary" | "quiet";
  className?: string;
  children: ReactNode;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  const close = useCallback(() => setMenu(null), []);
  return (
    <>
      <Button
        ref={button} variant={variant} aria-haspopup="menu" aria-expanded={menu !== null} aria-label={label} title={label} className={className}
        onClick={() => {
          const box = button.current?.getBoundingClientRect();
          setMenu(menu || !box || !button.current ? null : { x: box.left, y: box.bottom + 4, items: items(), anchor: button.current });
        }}
      >
        {children}
      </Button>
      {menu && <ContextMenu request={menu} onClose={close} />}
    </>
  );
}
