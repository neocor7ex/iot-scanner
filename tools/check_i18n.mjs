// Memastikan setiap pesan berbahasa Indonesia di backend Rust punya terjemahan Inggris.
// Jalankan: npm run check:i18n   (butuh Node 22.18+)
import { readFileSync, readdirSync } from "node:fs";
import { toEnglish } from "../src/backendText.ts";

const dir = new URL("../src-tauri/src/", import.meta.url);
const INDONESIAN =
  /\b(ada|alamat|anda|anonim|atau|autentikasi|belum|berhasil|biner|buka|bukan|butuh|dalam|dari|dengan|dibatasi|didukung|diterima|ditemukan|ditolak|gagal|gunakan|hanya|harus|jumlah|kode|koneksi|kosong|kurang|melewati|membaca|membuat|membalas|menerima|mengirim|menolak|menunggu|merespons|nilai|panjang|percaya|pesan|rentang|respons|saat|sampai|sertifikat|terbaca|terbuka|terhubung|terlalu|terlihat|terputus|tersedia|tersebut|tertutup|tidak|untuk|yang)\b/i;

let checked = 0;
const missing = [];
for (const file of readdirSync(dir).filter((f) => f.endsWith(".rs") && !f.includes("test"))) {
  const code = readFileSync(new URL(file, dir), "utf8")
    .split(/^#\[cfg\(test\)\]\s*\n(?:pub )?mod /m)[0]
    .replace(/^\s*\/\/.*$/gm, "")
    .replace(/\s\/\/ .*$/gm, "");
  for (const [, pre, raw] of code.matchAll(/(contains\()?"((?:[^"\\]|\\[^])*)"/g)) {
    if (pre) continue; // kata pencocokan di dalam kode, bukan teks tampilan
    const text = raw
      .replace(/\\\r?\n\s*/g, "")
      .replace(/\\n/g, "\n")
      .replace(/\\"/g, '"')
      .replace(/\{\{|\}\}/g, "")
      .replace(/\{[^{}]*\}/g, "X1");
    if (!INDONESIAN.test(text)) continue;
    checked++;
    const en = toEnglish(text);
    if (INDONESIAN.test(en)) missing.push(`${file}: "${text}" -> "${en}"`);
  }
}
console.log(`${checked} Indonesian backend messages checked, ${missing.length} without a full translation`);
missing.forEach((m) => console.log("  " + m));
process.exit(missing.length || checked === 0 ? 1 : 0);
