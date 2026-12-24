import { create } from "zustand";
import type { Preferences } from "../generated/Preferences";
import type { ProxyStatus } from "../generated/ProxyStatus";
import { api } from "../services/api";
import { applyShortcuts } from "../shortcuts";
import { actions, attempt, useApp } from "./app";

interface PreferencesStore {
  /** ค่าของโปรแกรมในเครื่องนี้ null จนกว่าจะอ่านเสร็จ */
  value: Preferences | null;
  proxies: ProxyStatus;
}

export const usePreferences = create<PreferencesStore>(() => ({
  value: null,
  proxies: { ready: [], waiting: 0, current: null },
}));

export const preferences = {
  load: async () => {
    await api.proxyAttach((message) => {
      if (message.type === "status") usePreferences.setState({ proxies: message.status });
      else actions.fail(message.error);
    });
    const value = await api.preferences();
    applyShortcuts(value.shortcuts);
    usePreferences.setState({ value });
  },
  change: (part: Partial<Preferences>) =>
    attempt(async () => {
      const { value: old } = usePreferences.getState();
      if (!old) return;
      // แสดงค่าใหม่ทันที และคืนค่าเดิมถ้าบันทึกไม่ได้
      const value = { ...old, ...part };
      applyShortcuts(value.shortcuts);
      usePreferences.setState({ value });
      try {
        await api.setPreferences(value);
      } catch (e) {
        applyShortcuts(old.shortcuts);
        usePreferences.setState({ value: old });
        throw e;
      }
    }),
  makeProxies: () =>
    attempt(async () => {
      const count = await api.makeProxies([...useApp.getState().selection]);
      if (count === 0) {
        useApp.setState({ notice: "ไม่ต้องสร้าง Proxy เพราะไฟล์ที่เลือกมีแล้ว หรือไม่ใหญ่กว่า 1280×720" });
      }
    }),
  cancelProxies: () => attempt(api.cancelProxies),
};
