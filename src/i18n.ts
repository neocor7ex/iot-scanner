import { useSyncExternalStore } from "react";
import { toEnglish } from "./backendText";

export type Lang = "id" | "en";

const KEY = "iot-scanner-lang";

/** Pilihan tersimpan; bila belum ada, ikut bahasa perangkat (Indonesia bila terdaftar, selain itu Inggris). */
function initial(): Lang {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "id" || v === "en") return v;
  } catch {
    /* penyimpanan tidak tersedia */
  }
  return navigator.languages.some((l) => /^(id|in)\b/i.test(l)) ? "id" : "en";
}

let lang: Lang = initial();
const listeners = new Set<() => void>();
document.documentElement.lang = lang;

export function setLang(next: Lang) {
  lang = next;
  document.documentElement.lang = next;
  try {
    localStorage.setItem(KEY, next);
  } catch {
    /* pilihan tetap berlaku untuk sesi ini */
  }
  listeners.forEach((l) => l());
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
};

/** Dipakai di App dan di komponen memo(), supaya digambar ulang saat bahasa berganti. */
export const useLang = (): Lang => useSyncExternalStore(subscribe, () => lang);

/** Pilih teks menurut bahasa aktif. Kedua bahasa ditulis berdampingan supaya tidak ada yang tertinggal. */
export const tr = <T,>(id: T, en: T): T => (lang === "id" ? id : en);

/** Terjemahkan pesan dari backend. */
export const tb = (msg: string): string => (lang === "id" ? msg : toEnglish(msg));
