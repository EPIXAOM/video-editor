import { useState } from "react";
import type { FrameRate } from "../generated/FrameRate";
import { formatTimecode, parseTimecode } from "../timeline/geometry";

/** ช่องเวลา ชั่วโมง:นาที:วินาที:เฟรม ยืนยันด้วย Enter หรือเมื่อออกจากช่อง ค่าที่อ่านไม่ได้คืนเป็นค่าเดิม */
export function TimecodeField({ value, rate, label, className = "", disabled = false, onCommit }: {
  value: number; rate: FrameRate; label: string; className?: string; disabled?: boolean; onCommit: (frame: number) => void;
}) {
  const shown = formatTimecode(value, rate);
  // null คือไม่ได้พิมพ์ค้างไว้ การออกจากช่องหลัง Enter จึงไม่ส่งข้อความเก่าไปทับค่าใหม่
  const [draft, setDraft] = useState<string | null>(null);
  const text = draft ?? shown;
  const commit = () => {
    if (draft === null) return;
    const frame = parseTimecode(draft, rate);
    setDraft(null);
    if (frame !== null && frame !== value) onCommit(frame);
  };
  return (
    <input
      type="text" inputMode="numeric" aria-label={label} title={`${label} (ชั่วโมง:นาที:วินาที:เฟรม)`} value={text} disabled={disabled}
      className={`rounded-md bg-raised px-1.5 text-center tabular-nums disabled:opacity-50 ${className}`}
      onFocus={(e) => e.target.select()} onChange={(e) => setDraft(e.target.value)} onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          // Enter ยืนยันค่าในช่องนี้ ไม่กดปุ่มหลักของหน้าต่าง
          e.preventDefault();
          commit();
        } else if (e.key === "Escape" && text !== shown) {
          e.preventDefault();
          e.stopPropagation();
          setDraft(null);
        }
      }}
    />
  );
}
