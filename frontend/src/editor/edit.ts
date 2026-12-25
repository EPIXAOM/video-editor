import { createContext, useContext } from "react";
import type { TimelineCommand } from "../generated/TimelineCommand";
import { actions } from "../stores/app";

/** ปลายทางของคำสั่งแก้ค่า ปกติคือโปรเจกต์ที่เปิดอยู่ ในหน้าตั้งค่าคือ Filter ที่เก็บไว้ในเครื่อง */
export type Edit = (command: TimelineCommand, gesture?: number | null) => Promise<void>;

export const EditContext = createContext<Edit>((command, gesture) => actions.editTimeline(command, gesture));
export const useEdit = () => useContext(EditContext);
