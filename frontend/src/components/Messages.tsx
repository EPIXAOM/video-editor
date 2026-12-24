import { X } from "lucide-react";
import { fileName } from "../services/format";
import { actions, importNotice, useApp } from "../stores/app";
import { Button } from "./Button";
import { Modal } from "./Modal";

export function ErrorBanner() {
  const error = useApp((s) => s.error);
  if (!error) return null;
  return (
    <div role="alert" className="flex items-start gap-3 border-b border-bad bg-bad/10 px-4 py-3 text-sm">
      <div className="min-w-0 flex-1">
        <p className="font-semibold">{error.message}</p>
        <p>{error.hint}</p>
        <details className="mt-1 text-muted">
          <summary>รายละเอียดทางเทคนิค ({error.code})</summary>
          <pre className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap">{error.detail}</pre>
        </details>
      </div>
      <Button variant="quiet" aria-label="ปิดข้อความ" className="w-9 px-0" onClick={() => useApp.setState({ error: null })}>
        <X size={18} aria-hidden />
      </Button>
    </div>
  );
}

export function UnsavedDialog() {
  const open = useApp((s) => s.afterUnsaved !== null);
  const name = useApp((s) => s.view?.name);
  if (!open) return null;
  const answer = (value: "save" | "discard" | "cancel") => void actions.answerUnsaved(value);
  return (
    <Modal title={`บันทึกการเปลี่ยนแปลงใน "${name}" หรือไม่`} onClose={() => answer("cancel")}>
      <p className="mt-2 text-sm text-muted">ถ้าไม่บันทึก สิ่งที่แก้ไว้ตั้งแต่บันทึกครั้งล่าสุดจะหายไป</p>
      <div className="mt-6 flex justify-end gap-2">
        <Button variant="quiet" onClick={() => answer("cancel")}>ยกเลิก</Button>
        <Button onClick={() => answer("discard")}>ไม่บันทึก</Button>
        <Button variant="primary" autoFocus onClick={() => answer("save")}>บันทึก</Button>
      </div>
    </Modal>
  );
}

export function ImportReportDialog() {
  const report = useApp((s) => s.report);
  if (!report) return null;
  const close = () => useApp.setState({ report: null });
  return (
    <Modal title={`นำเข้าไม่ได้ ${report.failures.length} ไฟล์`} onClose={close}>
      <p className="mt-2 text-sm text-muted">{importNotice(report)}</p>
      <ul className="mt-4 max-h-80 overflow-auto text-sm">
        {report.failures.map(({ path, error }) => (
          <li key={path} className="border-t border-line py-3">
            <p className="font-medium break-all" title={path}>{fileName(path)}</p>
            <p>{error.message}</p>
            <p className="text-muted">{error.hint}</p>
          </li>
        ))}
      </ul>
      <div className="mt-6 flex justify-end">
        <Button variant="primary" autoFocus onClick={close}>เข้าใจแล้ว</Button>
      </div>
    </Modal>
  );
}
