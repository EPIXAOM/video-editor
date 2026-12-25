import type { TimelineCommand } from "../generated/TimelineCommand";
import { actions } from "../stores/app";

let nextId = 1;

/**
 * การลากค่าหนึ่งครั้ง ส่งเฉพาะคำสั่งล่าสุดเมื่อคำสั่งก่อนหน้าเสร็จ จึงไม่ค้างคิว
 * ทุกคำสั่งของการลากเดียวกันเลิกทำได้ในครั้งเดียว
 */
export function startGesture(edit: (command: TimelineCommand, gesture: number) => Promise<void> = actions.editTimeline) {
  const id = nextId++;
  let pending: TimelineCommand[] = [];
  let running: Promise<void> | null = null;
  const pump = async () => {
    while (pending.length > 0) {
      const commands = pending;
      pending = [];
      for (const command of commands) await edit(command, id);
    }
    running = null;
  };
  return {
    /** หลายคำสั่งในครั้งเดียว เช่นแนวนอนกับแนวตั้ง ทำครบทุกคำสั่งเสมอ */
    send(...commands: TimelineCommand[]) {
      pending = commands;
      running ??= pump();
    },
    /** รอให้คำสั่งสุดท้ายถึงก่อน */
    async end() {
      await running;
    },
  };
}
