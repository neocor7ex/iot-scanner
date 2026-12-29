/**
 * Pesan dari backend Rust ditulis dalam bahasa Indonesia dan diterjemahkan saat ditampilkan,
 * sehingga hasil yang sudah ada di layar ikut berganti bahasa.
 * Kelengkapannya diperiksa oleh `npm run check:i18n`. File ini tidak boleh mengimpor apa pun.
 */
const RULES: [RegExp, string][] = [
  // OPC UA
  [/Folder data user tidak ditemukan \(LOCALAPPDATA \/ HOME tidak diset\)\./, "User data folder not found (LOCALAPPDATA / HOME is not set)."],
  [/Gagal membuat folder /, "Could not create folder "],
  [/Gagal mengatur izin folder /, "Could not set permissions on folder "],
  [/Timeout: server tidak merespons dalam 10 detik\./, "Timeout: the server did not respond within 10 seconds."],
  [/Timeout saat membuat sesi\./, "Timeout while creating the session."],
  [/Gagal terhubung ke server \(autentikasi\/sertifikat ditolak\?\)\./, "Could not connect to the server (authentication or certificate rejected?)."],
  [
    /Sertifikat server belum dipercaya\. Pastikan server ini memang milik Anda, lalu centang "Percayai sertifikat server ini" dan Connect lagi, atau pindahkan file \.der dari ([^]*) ke ([^]*)\.$/,
    'The server certificate is not trusted yet. Make sure this server is really yours, then tick "Trust this server certificate" and Connect again, or move the .der file from $1 to $2.',
  ],
  [/Belum terhubung ke OPC UA server\./, "Not connected to an OPC UA server."],
  [/Belum terhubung ke broker MQTT\./, "Not connected to an MQTT broker."],
  [/Terhubung ke broker /, "Connected to broker "],
  [/Terhubung ke /, "Connected to "],
  [/NodeId tidak valid: /, "Invalid NodeId: "],
  [/Browse ditolak server: /, "Browse rejected by the server: "],
  [/Server mengirim hasil Read yang tidak lengkap\./, "The server returned an incomplete Read result."],
  [/Read atribut gagal: /, "Reading attributes failed: "],
  [/Nilai Boolean harus true\/false, bukan '([^]*)'/, "A Boolean value must be true/false, not '$1'"],
  [/Nilai '([^]*)' tidak valid untuk tipe (\S+)/, "Value '$1' is not valid for type $2"],
  [/Nilai '([^]*)' bukan angka (Float|Double)/, "Value '$1' is not a $2 number"],
  [/Write untuk tipe '([^']*)' belum didukung\./, "Write is not supported for type '$1' yet."],
  [/Hanya node bertipe Variable yang bisa ditulis\./, "Only Variable nodes can be written."],
  [/Node tidak dapat ditulis oleh user ini \(UserAccessLevel = (\S+), bit CurrentWrite tidak aktif\)\./, "This user cannot write to the node (UserAccessLevel = $1, CurrentWrite bit is off)."],
  [/IP tidak valid: /, "Invalid IP: "],
  [/CIDR dibatasi \/22 sampai \/32 \(maks 1024 host\)\./, "CIDR is limited to /22 through /32 (1024 hosts max)."],
  [/CIDR tidak valid/, "Invalid CIDR"],
  [/Rentang tidak valid atau lebih dari 1024 host\./, "Invalid range, or more than 1024 hosts."],
  [/Rentang tidak valid/, "Invalid range"],
  [/Target kosong\./, "The target is empty."],
  [/Port terbuka, discovery timeout/, "Port open, discovery timed out"],
  // MQTT
  [/Host broker kosong\./, "The broker host is empty."],
  [/Koneksi MQTT gagal: /, "MQTT connection failed: "],
  [/Timeout menunggu CONNACK dari broker\./, "Timeout waiting for CONNACK from the broker."],
  [/Timeout menunggu CONNACK\./, "Timeout waiting for CONNACK."],
  [/Topic kosong\./, "The topic is empty."],
  [/Topic publish tidak boleh kosong atau mengandung wildcard \(\+ \/ #\)\./, "The publish topic must not be empty or contain wildcards (+ / #)."],
  [/Koneksi ditolak \/ gagal: /, "Connection refused / failed: "],
  [/Koneksi ANONIM diterima\. (\S+) topic terlihat saat subscribe '#'\./, "ANONYMOUS connection accepted. $1 topics visible when subscribed to '#'."],
  [/Login diterima\. (\S+) topic terlihat\./, "Login accepted. $1 topics visible."],
  // Modbus
  [/Koneksi ke (\S+) gagal: /, "Connection to $1 failed: "],
  [/Timeout koneksi ke /, "Timeout connecting to "],
  [/Timeout menunggu respons/, "Timeout waiting for a response"],
  [/Timeout membaca body respons/, "Timeout reading the response body"],
  [/Koneksi terputus: /, "Connection lost: "],
  [/Respons bukan frame Modbus TCP yang valid/, "The response is not a valid Modbus TCP frame"],
  [/Function code harus 1, 2, 3, atau 4 \(read-only\)\./, "The function code must be 1, 2, 3 or 4 (read-only)."],
  [/Jumlah harus 1\.\.(\S+) untuk function (\S+)\./, "The quantity must be 1..$1 for function $2."],
  [/Address \+ jumlah melewati 65535\./, "Address + quantity exceeds 65535."],
  [/Respons terlalu pendek/, "The response is too short"],
  [/Panjang data respons tidak sesuai/, "The response data length does not match"],
  [/Data bit kurang/, "Missing bit data"],
  [/Data register kurang/, "Missing register data"],
  [/OK \(holding register 0 terbaca\)/, "OK (holding register 0 readable)"],
  [/Merespons: /, "Responded: "],
  [/Rentang Unit ID dibatasi maksimal 32 unit per scan\./, "The Unit ID range is limited to 32 units per scan."],
  // REST
  [/URL harus diawali http:\/\/ atau https:\/\//, "The URL must start with http:// or https://"],
  [/Method tidak didukung: /, "Unsupported method: "],
  [/Timeout: server tidak merespons\./, "Timeout: the server did not respond."],
  [/^Tersedia$/, "Available"],
  [/Ada, butuh autentikasi/, "Exists, authentication required"],
  [/Ada, method GET tidak diizinkan/, "Exists, GET not allowed"],
  [/Tidak ada respons dari server \(host tidak dapat dijangkau\)\./, "No response from the server (host unreachable)."],
  // CoAP
  [/Alamat tidak valid \/ tidak dapat di-resolve: /, "Invalid address / cannot be resolved: "],
  [/Tidak ada layanan CoAP di alamat\/port tersebut \(port UDP tertutup\)\./, "No CoAP service at that address/port (UDP port closed)."],
  [/Gagal menerima: /, "Receive failed: "],
  [/Server menolak pesan \(RST\)\./, "The server rejected the message (RST)."],
  [/Timeout: tidak ada respons CoAP\./, "Timeout: no CoAP response."],
  [/Server membalas /, "The server replied "],
  [/Gagal kirim multicast: /, "Multicast send failed: "],
  // Discovery
  [/kode model (\S+)/, "model code $1"],
  [/CPU merespons tanpa nama model/, "CPU responded without a model name"],
  [/PLC merespons kode error (\S+)/, "PLC responded with error code $1"],
  [/(Frame \S+(?: \(SLMP\))?) biner/, "$1 binary"],
  [/(\d+|\S+) endpoint ditemukan/, "$1 endpoint(s) found"],
  [/Merespons OPC UA Hello, GetEndpoints gagal/, "Answered OPC UA Hello, GetEndpoints failed"],
  [/Broker MQTT, koneksi ANONIM DITERIMA/, "MQTT broker, ANONYMOUS connection ACCEPTED"],
  [/Broker MQTT, anonim ditolak \(kode (\S+)\)/, "MQTT broker, anonymous rejected (code $1)"],
  [/Broker AMQP 0-9-1 merespons/, "AMQP 0-9-1 broker responded"],
  [
    /Port MELSOFT PLC Mitsubishi ([^]*), dikenali dari nomor port \(tidak dikirimi data\)\. Buka port MC Protocol \/ SLMP untuk membaca model CPU/,
    "Mitsubishi PLC MELSOFT port $1, recognized by port number (no data sent). Open an MC Protocol / SLMP port to read the CPU model",
  ],
  [/Port terbuka, protokol tidak teridentifikasi \(label dari nomor port\)/, "Port open, protocol not identified (label from the port number)"],
  [/Alamat tidak valid\. Gunakan IP perangkat atau alamat broadcast \(mis\. 192\.168\.1\.255\)\./, "Invalid address. Use a device IP or a broadcast address (e.g. 192.168.1.255)."],
  [/Gagal mengirim M-SEARCH: /, "Could not send M-SEARCH: "],
  [/Gagal mengirim: /, "Send failed: "],
  // umum, paling akhir
  [/Koneksi gagal: /, "Connection failed: "],
  [/\b([A-Z]\w+) gagal: /, "$1 failed: "],
];

export function toEnglish(text: string): string {
  let out = text;
  for (const [re, en] of RULES) out = out.replace(re, en);
  return out;
}
