#!/usr/bin/env bash
set -u

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR" || exit 1

MODE="auto"
case "${1:-}" in
  --dev)   MODE="dev" ;;
  --build) MODE="build" ;;
esac

OS="$(uname -s)"
ARCH="$(uname -m)"

pause_if_interactive() {
  if [ -t 0 ]; then
    echo ""
    read -r -p "Tekan Enter untuk menutup..." _ || true
  fi
}

# Delegate to Windows batch launcher when invoked from Git Bash / MSYS2 / Cygwin
case "$OS" in
  MINGW*|MSYS*|CYGWIN*)
    exec cmd.exe //c "IoT-Scanner.bat" "$@"
    ;;
esac

unsupported_platform() {
  echo ""
  echo "[ERROR] Platform tidak didukung: $1"
  echo "IoT Scanner mendukung:"
  echo "  - Windows 10/11 x86-64"
  echo "  - Ubuntu 22.04+ x86-64 / arm64"
  echo "  - Raspberry Pi OS 64-bit (Bookworm atau lebih baru)"
  echo ""
  echo "Di Raspberry Pi: pasang ulang dengan image 'Raspberry Pi OS (64-bit)' dari Raspberry Pi Imager."
  pause_if_interactive
  exit 1
}

if [ "$OS" != "Linux" ]; then
  unsupported_platform "$OS $ARCH"
else
  # uname -m melaporkan arsitektur KERNEL. Raspberry Pi OS 32-bit di Pi 4/5 memakai kernel
  # 64-bit (uname = aarch64) padahal program-programnya armhf, jadi cek arsitektur userland.
  USERLAND=""
  if command -v dpkg >/dev/null 2>&1; then
    USERLAND="$(dpkg --print-architecture 2>/dev/null || true)"
  fi
  case "$USERLAND" in
    amd64) ARCH="x86_64" ;;
    arm64) ARCH="aarch64" ;;
    "")    ;;
    *)     unsupported_platform "userland $USERLAND (kernel $ARCH)" ;;
  esac
  case "$ARCH" in
    x86_64|aarch64|arm64) ;;
    *) unsupported_platform "$ARCH" ;;
  esac
fi

TRIPLE=""
case "$OS:$ARCH" in
  Linux:x86_64)                TRIPLE="x86_64-unknown-linux-gnu" ;;
  Linux:aarch64|Linux:arm64)   TRIPLE="aarch64-unknown-linux-gnu" ;;
esac

is_native_binary() {
  local f="$1"
  [ -f "$f" ] || return 1
  if ! command -v od >/dev/null 2>&1; then
    [ -x "$f" ]
    return $?
  fi
  local hdr
  hdr="$(od -An -tx1 -N20 "$f" 2>/dev/null | tr -d ' \n\r\t')"
  case "$OS" in
    Linux)
      # ELF magic: 7f 45 4c 46
      case "$hdr" in
        7f454c46*) ;;
        *) return 1 ;;
      esac
      # e_machine at bytes 18-19 (hex offset 36, len 4)
      local mach="${hdr:36:4}"
      case "$ARCH" in
        x86_64)        [ "$mach" = "3e00" ] && return 0 || return 1 ;;
        aarch64|arm64) [ "$mach" = "b700" ] && return 0 || return 1 ;;
        *)             return 1 ;;
      esac
      ;;
    *)
      return 1
      ;;
  esac
}

launch_binary_detached() {
  local bin="$1"
  case "$bin" in
    /*|./*) ;;
    *) bin="./$bin" ;;
  esac
  [ -x "$bin" ] || chmod +x "$bin" 2>/dev/null || true
  if [ ! -x "$bin" ]; then
    echo "[ERROR] File tidak memiliki izin eksekusi: $bin"
    echo "Jalankan: chmod +x \"$bin\""
    return 1
  fi

  echo "[IoT Scanner] Menjalankan aplikasi: $bin"
  local logfile
  logfile="$(mktemp "${TMPDIR:-/tmp}/iot-scanner.XXXXXX" 2>/dev/null || echo "/tmp/iot-scanner-launch.log")"

  local pid
  if command -v setsid >/dev/null 2>&1; then
    setsid "$bin" </dev/null >"$logfile" 2>&1 &
    pid=$!
  else
    nohup "$bin" </dev/null >"$logfile" 2>&1 &
    pid=$!
  fi

  sleep 1
  if kill -0 "$pid" 2>/dev/null; then
    disown "$pid" 2>/dev/null || true
    rm -f "$logfile" 2>/dev/null || true
    return 0
  fi

  wait "$pid" 2>/dev/null
  local rc=$?
  if [ "$rc" -eq 0 ]; then
    rm -f "$logfile" 2>/dev/null || true
    return 0
  fi

  echo ""
  echo "[ERROR] Aplikasi berhenti langsung (exit code $rc)."
  if [ -s "$logfile" ]; then
    echo "--- Log ---"
    cat "$logfile"
    if grep -qE "libwebkit2gtk|libjavascriptcoregtk|libgtk-3|libsoup-3" "$logfile" 2>/dev/null; then
      echo ""
      echo "Pustaka runtime WebKitGTK belum terpasang. Jalankan:"
      echo "  sudo apt install libwebkit2gtk-4.1-0 libgtk-3-0"
      echo "(atau pasang paket .deb dengan: sudo apt install ./iot-scanner_*.deb)"
    fi
  fi
  rm -f "$logfile" 2>/dev/null || true
  return 1
}

try_launch_release() {
  local bin
  for bin in \
    "./iot-scanner" \
    "./iot-scanner-linux-x64" \
    "./iot-scanner-linux-arm64" \
    "bin/iot-scanner" \
    "bin/iot-scanner-linux-x64" \
    "bin/iot-scanner-linux-arm64" \
    "bin/linux/iot-scanner" \
    "bin/linux/iot-scanner-linux-x64" \
    "bin/linux/iot-scanner-linux-arm64" \
    "src-tauri/target/release/iot-scanner" \
    ${TRIPLE:+"src-tauri/target/$TRIPLE/release/iot-scanner"}; do
    if is_native_binary "$bin"; then
      launch_binary_detached "$bin"
      return $?
    fi
  done

  if [ "$OS" = "Linux" ]; then
    local img
    shopt -s nullglob
    for img in \
      ./*.AppImage \
      bin/*.AppImage \
      bin/linux/*.AppImage \
      src-tauri/target/release/bundle/appimage/*.AppImage \
      ${TRIPLE:+src-tauri/target/$TRIPLE/release/bundle/appimage/*.AppImage}; do
      if is_native_binary "$img"; then
        shopt -u nullglob
        launch_binary_detached "$img"
        return $?
      fi
    done
    shopt -u nullglob

    local sys_bin
    sys_bin="$(command -v iot-scanner 2>/dev/null || true)"
    if [ -n "$sys_bin" ] && is_native_binary "$sys_bin"; then
      launch_binary_detached "$sys_bin"
      return $?
    fi
  fi

  return 2
}

if [ "$MODE" = "auto" ]; then
  try_launch_release
  rc=$?
  if [ "$rc" -eq 0 ]; then
    exit 0
  elif [ "$rc" -eq 1 ]; then
    pause_if_interactive
    exit 1
  fi
fi

# Ensure common user toolchains are in PATH (GUI launchers often skip ~/.bashrc)
set +u
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
set -u
for p in \
  "$HOME/.cargo/bin" \
  "/usr/local/bin" \
  "$HOME/.volta/bin" \
  "$HOME/.asdf/shims" \
  "$HOME/.nodenv/shims" \
  "$HOME/.local/bin"; do
  [ -d "$p" ] && PATH="$p:$PATH"
done
export PATH

if ! command -v node >/dev/null 2>&1 || ! command -v npm >/dev/null 2>&1; then
  set +u
  if [ -s "$HOME/.nvm/nvm.sh" ]; then
    . "$HOME/.nvm/nvm.sh"
  elif command -v fnm >/dev/null 2>&1; then
    eval "$(fnm env)" 2>/dev/null || true
  elif [ -x "$HOME/.local/share/fnm/fnm" ]; then
    PATH="$HOME/.local/share/fnm:$PATH"
    eval "$("$HOME/.local/share/fnm/fnm" env)" 2>/dev/null || true
  fi
  set -u
fi

if ! command -v node >/dev/null 2>&1 || ! command -v npm >/dev/null 2>&1; then
  echo ""
  echo "[ERROR] Node.js / npm tidak ditemukan."
  echo "Install Node.js LTS dari: https://nodejs.org"
  pause_if_interactive
  exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo ""
  echo "[ERROR] Rust / Cargo tidak ditemukan."
  echo "Install Rust dengan perintah:"
  echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
  pause_if_interactive
  exit 1
fi

node_modules_ok() {
  [ -x "./node_modules/.bin/tauri" ] \
    && [ -x "./node_modules/.bin/vite" ] \
    && ./node_modules/.bin/tauri --version >/dev/null 2>&1 \
    && ./node_modules/.bin/vite --version >/dev/null 2>&1
}

if ! node_modules_ok; then
  echo "[IoT Scanner] Menginstall / menyesuaikan dependensi Node.js untuk $OS ($ARCH)..."
  if ! npm ci; then
    echo ""
    echo "[ERROR] Gagal menjalankan npm ci. Pastikan koneksi internet aktif."
    pause_if_interactive
    exit 1
  fi
  if ! node_modules_ok; then
    echo "[IoT Scanner] Membersihkan cache node_modules lintas-OS dan install ulang..."
    rm -rf node_modules
    if ! npm ci; then
      echo ""
      echo "[ERROR] Gagal menjalankan npm ci."
      pause_if_interactive
      exit 1
    fi
  fi
fi

if [ "$MODE" = "build" ]; then
  echo "[IoT Scanner] Membuild versi release IoT Scanner..."
  if ! npm run tauri build; then
    echo ""
    echo "[ERROR] Build gagal. Periksa pesan error di atas."
    pause_if_interactive
    exit 1
  fi
  try_launch_release
  exit $?
fi

echo "[IoT Scanner] Menjalankan IoT Scanner..."
if ! npm run tauri dev; then
  echo ""
  echo "[ERROR] Aplikasi gagal dijalankan. Periksa pesan error di atas."
  pause_if_interactive
  exit 1
fi
