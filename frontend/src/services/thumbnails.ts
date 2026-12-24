import { useEffect, useState } from "react";
import type { MediaRef } from "../generated/MediaRef";
import { api } from "./api";

const cache = new Map<string, Promise<string>>();

function load(media: MediaRef): Promise<string> {
  // ไฟล์เดียวกันในโปรเจกต์และใน Smart Bin มี id ต่างกัน แต่ใช้ภาพเดียวกัน
  const key = media.fingerprint;
  let url = cache.get(key);
  if (!url) {
    url = api
      .thumbnail(media.id)
      .then((bytes) => URL.createObjectURL(new Blob([bytes], { type: "image/jpeg" })));
    cache.set(key, url);
    // ให้ลองใหม่ได้เมื่อไฟล์กลับมา
    url.catch(() => cache.delete(key));
  }
  return url;
}

export function clearThumbnails() {
  for (const url of cache.values()) url.then(URL.revokeObjectURL, () => {});
  cache.clear();
}

/** ไม่โหลดรายการที่เลื่อนผ่านไปอย่างรวดเร็ว */
const SETTLE_MS = 80;

export type Thumbnail = { state: "loading" | "none" } | { state: "ready"; url: string };

export function useThumbnail(media: MediaRef): Thumbnail {
  const [result, setResult] = useState<Thumbnail>({ state: "loading" });
  const hasPicture = media.info.video !== null;
  useEffect(() => {
    if (!hasPicture) return;
    let active = true;
    const timer = setTimeout(() => {
      load(media).then(
        (url) => active && setResult({ state: "ready", url }),
        () => active && setResult({ state: "none" }),
      );
    }, SETTLE_MS);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [media, hasPicture]);
  return hasPicture ? result : { state: "none" };
}
