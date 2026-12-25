import { useLayoutEffect, useRef } from "react";
import type { MediaRef } from "../generated/MediaRef";
import { peakColumns, useWaveform } from "../services/waveforms";

let color: string | undefined;

/** วาดเฉพาะช่วงที่เห็น เพราะคลิปยาวเมื่อขยายมากจะกว้างเกินขนาดสูงสุดของ canvas */
export function Waveform({ media, sound, left, width, from, secondsPerPixel }: {
  media: MediaRef;
  /** แทร็กเสียงในไฟล์ */
  sound: number;
  /** ระยะจากขอบซ้ายของคลิป */
  left: number;
  width: number;
  /** วินาทีในไฟล์ต้นฉบับที่ขอบซ้าย */
  from: number;
  secondsPerPixel: number;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const peaks = useWaveform(media, sound);
  const pixels = Math.ceil(width);

  useLayoutEffect(() => {
    const element = canvas.current;
    const paint = element?.getContext("2d");
    if (!element || !paint || !peaks) return;
    element.width = pixels;
    element.height = element.clientHeight;
    const { height } = element;
    // อ่านสีครั้งเดียว การอ่าน style ทุกคลิปทุกครั้งที่ zoom ทำให้เบราว์เซอร์คำนวณหน้าใหม่ทั้งหน้า
    color ??= getComputedStyle(element).color;
    paint.fillStyle = color;
    peakColumns(peaks, from, secondsPerPixel, pixels).forEach((peak, x) => {
      // รากที่สองช่วยให้เห็นเสียงพูดเบา ๆ
      const tall = Math.max(1, Math.sqrt(peak) * height);
      paint.fillRect(x, (height - tall) / 2, 1, tall);
    });
    element.dataset.ready = "true";
  }, [peaks, pixels, from, secondsPerPixel]);

  return (
    <canvas
      ref={canvas} aria-hidden data-testid="waveform"
      className="pointer-events-none absolute inset-y-0 h-full text-ink/35" style={{ left, width: pixels }}
    />
  );
}
