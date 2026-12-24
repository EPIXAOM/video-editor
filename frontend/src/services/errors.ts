import type { UserError } from "../generated/UserError";

export function toUserError(e: unknown): UserError {
  if (typeof e === "object" && e !== null && "code" in e && "hint" in e) return e as UserError;
  return {
    code: "UI_ERROR",
    message: "หน้าจอทำงานผิดพลาด",
    hint: "ลองอีกครั้ง ถ้ายังเกิดซ้ำให้ปิดแล้วเปิดโปรแกรมใหม่",
    detail: String(e),
  };
}
