import { tb } from "./i18n";

export type TabId =
  | "opc"
  | "mqtt"
  | "modbus"
  | "rest"
  | "coap"
  | "discovery";

/** Dikirim dari Discovery ke panel protokol untuk mengisi host/port otomatis. */
export interface Prefill {
  host: string;
  port: number;
  nonce: number;
}

export const toStr = (e: unknown): string =>
  typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);

export const parsePorts = (s: string): number[] =>
  s
    .split(",")
    .map((p) => parseInt(p.trim(), 10))
    .filter((p) => p > 0 && p < 65536);

export const fmtTime = (ms: number): string => {
  const d = new Date(ms);
  const p = (n: number, l = 2) => String(n).padStart(l, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
};

export function downloadJson(name: string, data: unknown) {
  const blob = new Blob([JSON.stringify(data, (_, v) => (typeof v === "string" ? tb(v) : v), 2)], { type: "application/json" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  URL.revokeObjectURL(a.href);
}

/**
 * Jalankan `fn` berulang tanpa tumpang tindih: jeda dihitung setelah panggilan sebelumnya selesai.
 * `fn` boleh mengembalikan jeda (ms) khusus untuk putaran berikutnya. Return: fungsi pembatal.
 */
export function pollLoop(fn: () => Promise<number | void>, delayMs: number): () => void {
  let alive = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const tick = async () => {
    let next: number | void = undefined;
    try {
      next = await fn();
    } finally {
      if (alive) timer = setTimeout(tick, next ?? delayMs);
    }
  };
  tick();
  return () => {
    alive = false;
    clearTimeout(timer);
  };
}
