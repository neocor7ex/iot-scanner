import { useEffect, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

export type ThemeChoice = "light" | "dark" | "auto";

const KEY = "iot-scanner-theme";
const systemDark = window.matchMedia("(prefers-color-scheme: dark)");

function load(): ThemeChoice {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "light" || v === "dark") return v;
  } catch {
    /* penyimpanan tidak tersedia: pakai otomatis */
  }
  return "auto";
}

function apply(choice: ThemeChoice) {
  const theme = choice === "auto" ? (systemDark.matches ? "dark" : "light") : choice;
  document.documentElement.dataset.theme = theme;
}

/** Samakan juga title bar jendela dengan tema; null = ikut sistem. */
function applyWindow(choice: ThemeChoice) {
  if (isTauri()) {
    getCurrentWindow()
      .setTheme(choice === "auto" ? null : choice)
      .catch(() => {});
  }
}

// Dijalankan saat modul dimuat, sebelum React menggambar, supaya tidak berkedip.
apply(load());

export function useTheme(): [ThemeChoice, (c: ThemeChoice) => void] {
  const [choice, setChoice] = useState<ThemeChoice>(load);

  useEffect(() => {
    apply(choice);
    applyWindow(choice);
    if (choice !== "auto") return;
    const onChange = () => apply("auto");
    systemDark.addEventListener("change", onChange);
    return () => systemDark.removeEventListener("change", onChange);
  }, [choice]);

  const set = (c: ThemeChoice) => {
    try {
      localStorage.setItem(KEY, c);
    } catch {
      /* pilihan tetap berlaku untuk sesi ini */
    }
    setChoice(c);
  };
  return [choice, set];
}
