import { type ReactNode, useEffect, useRef } from "react";

export function Modal({ title, onClose, paned = false, children }: {
  title: string;
  onClose: () => void;
  /** ขนาดคงที่และไม่มีขอบใน ผู้เรียกจัดหัวข้อเอง */
  paned?: boolean;
  children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog
      ref={dialog}
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      className={`m-auto rounded-lg border border-line bg-panel text-ink backdrop:bg-black/60 ${paned ? "h-[min(34rem,88vh)] w-[min(48rem,92vw)] overflow-hidden" : "w-[min(34rem,90vw)] p-6"}`}
    >
      {!paned && <h2 className="text-lg font-semibold">{title}</h2>}
      {children}
    </dialog>
  );
}
