import type { ReactNode } from "react";
import { create } from "zustand";

/** ส่วนที่ผู้ใช้เปิดหรือปิดเอง จำไว้จนปิดโปรแกรม เลือกคลิปอื่นแล้วจึงไม่ต้องเปิดใหม่ */
const useFolds = create<Record<string, boolean>>(() => ({}));

/** เปิดส่วนที่พับไว้ให้ เมื่อพาผู้ใช้มาหาค่านั้นโดยตรง */
export const openFold = (id: string) => useFolds.setState({ [id]: true });

/** ค่าที่ใช้ไม่บ่อย พับไว้ให้แผงโล่ง `open` คือค่าเริ่มต้นก่อนผู้ใช้เลือกเอง */
export function Fold({ id, title, open = false, children }: { id: string; title: string; open?: boolean; children: ReactNode }) {
  const chosen = useFolds((s) => s[id]);
  const shown = chosen ?? open;
  return (
    <details className="mt-4" open={shown}>
      <summary
        className="cursor-pointer rounded py-1 text-muted select-none hover:text-ink"
        onClick={(e) => {
          e.preventDefault();
          useFolds.setState({ [id]: !shown });
        }}
      >
        {title}
      </summary>
      {children}
    </details>
  );
}
