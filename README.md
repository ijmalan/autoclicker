<p align="center">
  <img src="assets/mnxmn_icon.png" alt="MNXMN Logo" width="84" />
</p>

<h1 align="center">MNXMN Auto Clicker</h1>

<p align="center">
  <strong>Auto Clicker &amp; Macro Engine Presisi Tinggi untuk Windows — Bahasa Indonesia &amp; Ramah Pemula</strong><br/>
  <sub>Build by SAKATA · Built with Rust + Win32 Native Engine</sub>
</p>

<p align="center">
  <a href="https://github.com/ijmalan/autoclicker/actions/workflows/ci.yml">
    <img src="https://github.com/ijmalan/autoclicker/actions/workflows/ci.yml/badge.svg" alt="CI Build" />
  </a>
  <a href="https://github.com/ijmalan/autoclicker/releases/latest">
    <img src="https://img.shields.io/github/v/release/ijmalan/autoclicker?color=10B981&label=Release" alt="Latest Release" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-0EA5E9" alt="Windows" />
  <img src="https://img.shields.io/badge/Language-Rust-F97316" alt="Rust" />
</p>

---

## Fitur Utama

- **Klik Cepat Presisi Tinggi**
  - **Mode CPS** (`0.05 – 1000 CPS`) dengan *high-resolution timer* (`timeBeginPeriod(1)` + *hybrid spin-wait*).
  - **Mode Jeda Waktu** (`Jam : Menit : Detik : Milidetik`) untuk tugas santai / Anti-AFK.
  - Pilihan tombol (`Klik Kiri`, `Klik Kanan`, `Klik Tengah`), jenis klik (`Single`, `Double`, `Triple`, `Hold`), dan batas ulang (`Tak Terbatas`, `Jumlah Klik`, atau `Durasi Detik`).
- **Mode Natural / Anti-Detect**
  - Mengacak jeda waktu (`± ms`), menggeser titik klik (`± px`), serta memvariasikan durasi tekan (*min–max ms*) agar pola klik menyerupai tangan manusia.
- **Sensor Warna Layar (Color Trigger)**
  - Memantau warna pixel RGB di koordinat tertentu: klik otomatis hanya saat warna **COCOK** atau saat warna **BERUBAH** (cocok untuk *auto-mancing*, *loot*, atau menunggu tombol muncul).
- **Kunci 1 Aplikasi (Smart Focus / Anti-Salah Klik)**
  - Mendeteksi proses `.exe` yang sedang aktif (contoh: tombol 1-klik **Kunci Khusus Roblox** → `RobloxPlayerBeta.exe`).
  - Jika kamu *Alt-Tab* ke WhatsApp atau Browser, clicker otomatis **JEDA** sehingga aplikasi lain 100% aman.
- **Makro Banyak Titik & Live Recorder**
  - Rekam klik mouse secara langsung beserta jeda waktunya (`F9`), atau susun langkah manual (`Klik Mouse`, `Gerak Kursor`, `Tekan Keyboard`, `Wait`).
- **Profil, Preset, & Auto Update**
  - Simpan/muat profil serta **Ekspor / Impor JSON**, ditambah preset siap pakai (*Super Cepat 20 CPS*, *Natural 11 CPS*, *Anti-AFK 25 Detik*).
  - **Auto Update** langsung dari tab **Pengaturan** ke GitHub Releases.

---

## Cara Install & Pakai (Untuk Pengguna)

1. [**Klik di sini untuk Download Langsung `mnxmn-autoclicker.exe` (Selalu Versi Terbaru)**](https://github.com/ijmalan/autoclicker/releases/latest/download/mnxmn-autoclicker.exe)
   *(Atau buka halaman [**Releases**](https://github.com/ijmalan/autoclicker/releases/latest) untuk melihat catatan rilis).*
2. Jalankan langsung file `.exe` tersebut (tidak perlu instalasi tambahan).
3. **Cara Pakai Cepat (3 Langkah):**
   - Buka tab **Klik Cepat**, atur kecepatan (misal `10 CPS`).
   - Arahkan kursor mouse ke tombol di game/aplikasi yang ingin diklik.
   - Tekan **`F6`** untuk **MULAI**, dan tekan **`F6`** lagi untuk **BERHENTI**.

> **Tips Keamanan:** Jika kursor bergerak sendiri dan sulit diklik, langsung geser mouse ke pojok **KIRI-ATAS** layar `(0, 0)` atau tekan **`F8`** untuk berhenti paksa!

---

## Panduan Kunci Aplikasi (Contoh: Roblox)

1. Buka tab **Klik Cepat** → bagian **7. Kunci 1 Aplikasi (Anti-Salah Klik)**.
2. Klik **`Kunci Khusus Roblox`** (atau **`Pilih Aplikasi Lain (3 dtk)`** untuk aplikasi lain).
3. Jalankan clicker di Roblox dengan **`F6`**:
   - Selama jendela Roblox aktif, klik berjalan normal.
   - Begitu kamu pindah ke aplikasi lain (*Alt-Tab*), status otomatis berubah menjadi **`JEDA JENDELA`** sehingga aplikasi lain aman tidak terklik.

---

## Daftar Tombol Cepat (Default)

| Tombol | Fungsi |
| :--- | :--- |
| **`F6`** | Mulai / Berhenti Clicker atau Makro |
| **`F7`** | Simpan posisi kursor ke koordinat tetap `(X, Y)` |
| **`F8`** | Berhenti Darurat (*Emergency Stop*) |
| **`F9`** | Mulai / Selesai Rekam Makro |

*(Semua tombol cepat di atas bisa diubah di tab **Pengaturan**.)*

---

## Update Otomatis

Di dalam aplikasi, buka tab **Pengaturan → Update Otomatis (GitHub Release)**, lalu klik **`Cek Update`**. Jika tersedia versi baru, klik **`Download & Update`** — aplikasi akan mengunduh versi terbaru dan membuka ulang secara otomatis.

---

## Build dari Source & Rilis (Developer)

### Prasyarat
- Windows 10 / 11
- [Rust Toolchain](https://rustup.rs/) (`rustc` & `cargo`)

### Perintah Lokal
```powershell
# Jalankan unit test
cargo test

# Build executable release
cargo build --release
```
Hasil build berada di `target/release/mnxmn-autoclicker.exe`.

### Auto Upload & Auto Release ke GitHub
- **Upload perubahan biasa:**
  ```powershell
  .\scripts\auto-upload.ps1
  ```
- **Rilis versi baru** (otomatis menaikkan versi, test, build `.exe` di GitHub & muncul di Auto Update):
  ```powershell
  .\scripts\auto-release.ps1
  ```
  GitHub Actions (`.github/workflows/release.yml`) akan otomatis menjalankan test, mem-build `.exe`, dan mempublikasikan **GitHub Release** baru.

---

<p align="center">
  <sub><strong>MNXMN Auto Clicker</strong> · Build by <strong>SAKATA</strong></sub>
</p>
