/** รูปแบบข้อความจาก Rust: หมายเลขเฟรม u32, ว่าง u32, เวลาส่ง f64 (ms), YUV420 */
export interface Frame {
  index: number;
  sentAt: number;
  yuv: Uint8Array;
}

export function parseFrame(buffer: ArrayBuffer, headerLen: number): Frame {
  const header = new DataView(buffer, 0, headerLen);
  return {
    index: header.getUint32(0, true),
    sentAt: header.getFloat64(8, true),
    yuv: new Uint8Array(buffer, headerLen),
  };
}

/** ภาพจากเครื่องเล่น: หมายเลขเฟรม, token, กว้าง, สูง (u32 ละตัว) แล้วตามด้วย YUV420 */
export interface Picture {
  frame: number;
  token: number;
  width: number;
  height: number;
  yuv: Uint8Array;
}

export function parsePicture(buffer: ArrayBuffer): Picture {
  const [frame = 0, token = 0, width = 0, height = 0] = new Uint32Array(buffer, 0, 4);
  return { frame, token, width, height, yuv: new Uint8Array(buffer, 16) };
}

/** อ่านหมายเลขที่ฝังในภาพทดสอบ ต้องตรงกับ test_pattern.rs */
export function readPatternIndex(yuv: Uint8Array, width: number): number {
  const block = Math.floor(width / 60);
  const row = Math.floor(block / 2) * width;
  let index = 0;
  for (let bit = 0; bit < 16; bit++) {
    const luma = yuv[row + bit * block + Math.floor(block / 2)] ?? 0;
    if (luma > 128) index |= 1 << bit;
  }
  return index;
}
