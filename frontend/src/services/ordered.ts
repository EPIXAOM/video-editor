let last: Promise<unknown> = Promise.resolve();

/**
 * ทำทีละคำสั่งตามลำดับที่เรียก Rust รับคำสั่งแบบขนาน คำสั่งที่ส่งติดกันจึงอาจสลับกันได้
 * เช่นพิมพ์ค่าแล้วกด Ctrl+Z ทันที คำสั่งที่ล้มเหลวไม่ขวางคำสั่งถัดไป
 */
export function ordered<T>(work: () => Promise<T>): Promise<T> {
  const next = last.then(work);
  last = next.catch(() => {});
  return next;
}

/** รอคำสั่งที่ส่งไปแล้วให้เสร็จก่อน แต่ไม่ขวางคำสั่งถัดไป สำหรับงานที่อาจใช้เวลานาน */
export const afterEdits = <T>(work: () => Promise<T>): Promise<T> => last.then(work);
