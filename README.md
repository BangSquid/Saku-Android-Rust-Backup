# Saku — teman nabung (v0.9.0)

Aplikasi keuangan pribadi yang **offline-first**, aman, dan ramah pengguna. Antarmuka dan logika ditulis dalam **Rust + Slint**; di Android berjalan sebagai native app (`arm64-v8a`, hardware-accelerated Skia renderer) tanpa WebView. Data tabungan dan pemindaian struk tetap di perangkat. Izin internet hanya dipakai saat kamu meminta pencarian GIF di GIPHY.

## Unduh APK Android

- [Lihat halaman Releases Saku](https://github.com/BangSquid/Saku-teman-nabung/releases). APK Android v0.9.0 akan tersedia di sana setelah paket rilis ditandatangani.

## Pembaruan v0.9.0

- **Kartu dompet di Beranda**: Dompet Tabungan terpisah dari dompet harian; tambah dompet biasa sampai tiga dompet total. Kartu menampilkan saldo dan pengeluaran bulan ini.
- **Kustomisasi kartu**: pilih enam tema warna, gambar dari galeri, atau GIF. GIF yang sudah tersimpan di galeri dapat dipakai tanpa internet; pencarian GIPHY bersifat opsional, perlu API key beta gratis milik pengguna, dan menampilkan atribusi GIPHY.
- **Scan struk atau screenshot**: pilih gambar atau ambil foto, baca saran nominal, toko, dan kategori secara lokal, lalu periksa dan ubah sebelum transaksi disimpan. Pemindaian tidak mengirim gambar ke internet.
- **Ringkasan statistik**: lihat pengeluaran minggu berjalan (Senin–Minggu) dan bulan ini, bagan donat kategori, serta filter per dompet.
- **Catatan transaksi terdeteksi**: notifikasi transaksi bank/e-wallet menyertakan ringkasan agar mudah ditinjau sebelum dicatat atau diabaikan.
- **Keyboard dan beranda**: hilangkan reset input keyboard berulang dan kembalikan scroll beranda ke atas saat tab Beranda dipilih lagi.
- **Logo baru**: ikon bunga matahari-dompet dari Agil dipakai sebagai launcher dan identitas aplikasi.
- Model OCR dilisensikan CC BY-SA 4.0; lihat [OCR-MODEL-LICENSE.md](OCR-MODEL-LICENSE.md). Saran OCR dapat keliru, jadi transaksi tidak disimpan otomatis.

## Pembaruan Utama v0.8.0

- **Logo Saku baru**: ilustrasi bunga matahari dengan dompet dipakai sebagai ikon aplikasi dan identitas di dalam aplikasi.
- **Dompet tabungan dan dompet harian terpisah**: saldo tabungan mengikuti jumlah target, sedangkan dompet biasa punya catatan saldo masuk/keluar sendiri yang tampil di Riwayat. Total maksimal 3 dompet untuk versi ini.
- **Konfirmasi transaksi keluar**: transaksi bank/e-wallet yang terdeteksi membuka pilihan untuk mencatatnya sebagai pengeluaran ke dompet biasa atau mengabaikannya.
- **Keyboard lebih responsif**: menghindari permintaan keyboard ganda saat kolom disentuh.
- **Beranda lebih ringan**: mode animasi bawaan memakai tingkat ringan; maskot tetap bergerak dan animasi penuh tetap bisa dipilih di Setelan.
- **Migrasi data otomatis**: file tabungan dari versi lama tetap terbaca dan mendapat dua dompet awal.

## Pembaruan Sebelumnya v0.7.2

- **Notifikasi Sistem Interaktif & Deteksi Pindah Saldo (`myBCA → DANA`)**:
  - Menampilkan heads-up notification native saat transaksi bank/e-wallet terdeteksi (`↔ Pindah Saldo Terdeteksi`, `↓ Dana Masuk Terdeteksi`, `↑ Transaksi Terdeteksi`) dengan tombol aksi langsung `✓ Catat Pindah Saldo` / `✓ Setor ke Saku` / `✓ Catat Transaksi` dan `Abaikan`.
  - Mendeteksi perpindahan saldo antar-aplikasi secara otomatis baik dari satu notifikasi maupun korelasi dua aplikasi (aplikasi keluar + aplikasi masuk bernominal sama dalam 90 detik).
- **Gulir Beranda 1:1 Bebas Delay**:
  - Menggunakan `Flickable` langsung tanpa pembungkus `ScrollView` dan menjeda animasi idle latar saat jari menyentuh/menggulir layar agar Android me-render tiap frame gerakan jari secara instan.
- **Filter Notifikasi Lebih Ketat (Bebas Riwayat Hantu & Promo)**:
  - Menolak notifikasi lama di status bar sebelum Saku aktif/diperbarui, migrasi antrean `v2`, serta memblokir notifikasi promo, gratis ongkir, pengiriman paket, PayLater, dan pengingat tagihan belum dibayar.

## Pembaruan Sebelumnya (v0.7.0 – v0.7.1)

- **Auto-Deteksi Transaksi Bank & E-Wallet (Beta · 100% Offline)**:
  - Memindai aplikasi bank, bank digital, e-wallet, dan investasi Indonesia yang **benar-benar terpasang di perangkat Android** (mendukung Android 11–15 `<queries>`), lalu menyajikannya sebagai daftar ceklis interaktif (*Pilih Semua* / *Hapus Semua*).
  - Mendengar notifikasi pop-up transaksi melalui `NotificationListenerService` native tanpa izin internet, membuang notifikasi OTP/PIN/password/promo secara ketat, menyamarkan nomor rekening 10+ digit, dan menampilkan konfirmasi di Beranda (1-klik *+ Setor Cepat*, *Sesuaikan*, atau *Abaikan*).
  - Dilengkapi panduan pemecahan masalah Android 13–15 (*Setelan Terbatas*) dan tombol *Tes Simulasi Notifikasi*.

## Fitur Sebelumnya (v0.6.0)

- **Keyboard Virtual Bebas Stutter & Instan Muncul Kembali**:
  - Menggunakan `SOFT_INPUT_ADJUST_NOTHING` dengan sinkronisasi *WindowInsets* + pembersih fokus native JNI (`nativeOnKeyboardHidden`) sehingga layar tidak terbelah saat mengetik dan keyboard langsung terbuka saat mengetuk kolom lagi setelah ditutup.
- **Transisi Portal Lingkaran Tema & Animasi Kawaii Interaktif**:
  - Peralihan Mode Terang/Gelap dan palet warna kini membuka portal lingkaran mulus dari tengah layar.
  - Maskot Saku dilengkapi pantulan jelly (*squash & stretch*), partikel ledakan radial + pil reaksi melayang, kombo ekspresi ke-5 `^ ◡ ^`, serta efek selebrasi konfeti saat target tercapai atau naik level.
- **Impor & Ekspor Lintas Perangkat (Tanpa Login/Akun)**:
  - Ekspor/Impor file `.json` melalui Android Storage Access Framework, tombol *Share Sheet*, dan Salin/Tempel papan klip.
  - Mendukung dekripsi `VaultEnvelope` lintas perangkat memakai PIN perangkat asal tanpa mengubah PIN aktif perangkat baru.
- **Fitur Nabung Baru**:
  - **Tantangan Celengan Seru** (mode *7 Hari Bertahap*, *14 Hari Koin Rutin*, dan *30 Hari Disiplin* + tombol 1-tap cap langkah), **Simulasi Target Pintar**, **Proyeksi Laju Nabung 30 Hari**, dan **Chip Catatan Cepat**.

## Fitur Lengkap Saku 0.6.0

- **Maskot Interaktif 60 FPS, Transisi Halus & Mode Performa 3-Tingkat**:
  - Pilihan **Hemat** (ramah perangkat low-end, nol animasi idle), **Ringan** (animasi inti halus), dan **Penuh** (animasi 60 FPS penuh dengan kilau shimmer, kunang-kunang ambient, dan awan 2.5D).
  - Transisi arah antar menu & subtab (*PageTransition*), bar segmen dengan pil meluncur halus (*SakuSegmentedBar*), animasi kemunculan modal, dan penonaktifan otomatis tick animasi latar saat gulir daftar atau mengetik agar tetap responsif & hemat baterai.
  - Maskot koin bunga matahari 6 level evolusi (*Tunas Kecil* → *Sultan Matahari*) yang dapat diketuk untuk berganti ekspresi.
- **Keamanan & Privasi Lokal**:
  - **Brankas Terenkripsi ChaCha20-Poly1305 + PBKDF2-SHA256**: Saat PIN diaktifkan, seluruh isi `savings.json`, `.json.bak`, dan file backup JSON dienkripsi autentik dengan kunci dari PIN (100.000 iterasi PBKDF2-HMAC-SHA256 + salt CSPRNG OS 16-byte + nonce CSPRNG 12-byte baru di setiap penyimpanan) serta verifikasi integritas tag Poly1305 dan zeroization memori.
  - **Auto-Kunci & Privasi Layar Android**: Mengunci brankas dan membersihkan data di RAM otomatis saat aplikasi pindah ke latar belakang (`Pause`/`Stop`), serta memasang `FLAG_SECURE` di Android untuk mencegah tangkapan layar dan kebocoran pratinjau *Recent Apps*.
  - **Validasi PIN Ketat & Lockout Persisten**: Menolak PIN lemah (digit kembar `0000` atau berurutan `1234`) dan menerapkan jeda salah progresif yang tersimpan aman.
  - **Navigasi & Ergonomi Android Native**: Menghormati *safe-area insets* (notch/status bar/gesture bar), menyesuaikan tata letak saat keyboard virtual muncul, mendukung tombol/gestur **Back** Android untuk menutup dialog atau kembali ke Beranda, dan menata aksi target agar nyaman disentuh jempol.
  - **Kunci Target (Anti Impulsif)**: Kunci target tabungan agar penarikan dan pemindahan saldo diblokir sementara hingga kunci dibuka.
  - **Penyimpanan Anti Korupsi & Backup**: Penulisan atomik `.tmp` → `sync_all` → `.bak` dengan auto-pemulihan jika file utama rusak, serta daftar cadangan lokal 1-klik **Pulihkan**.
  - **Hardening Manifest Android**: `android:allowBackup="false"`, `dataExtractionRules` & `backup_rules` memblokir transfer cloud/kabel, `android:usesCleartextTraffic="false"`, `android:debuggable="false"`, `FLAG_SECURE`, dan zero network permissions.
- **Fitur Nabung Serius**:
  - **Jadwal Nabung Rutin**: Rencana setoran harian, mingguan, atau bulanan dengan pengingat jatuh tempo di Beranda (1-klik *Setor* atau *Lewati*).
  - **4 Sumber Dompet**: Lacak asal dana (*Tunai*, *Bank*, *E-Wallet*, *Investasi*) beserta grafik distribusi sumber dana di tab Statistik.
  - **Arsip Target Impian**: Simpan target yang sudah selesai atau ingin diparkir di subtab Arsip tanpa menghilangkan riwayat transaksi.
  - **Filter Periode & Ekspor CSV (Excel)**: Filter riwayat (*Semua Tgl*, *7 Hari*, *Bulan Ini*, *90 Hari*) dan ekspor laporan CSV UTF-8 dengan perlindungan *formula injection*.
  - **Dukungan Nominal Besar (`u64`)**: Bebas overflow hingga ratusan triliun Rupiah (memperbaiki batas 2,14M di versi sebelumnya).

## Jalankan preview desktop

```powershell
cargo run --bin saku-preview
```

Di Windows, data preview tersimpan di `%LOCALAPPDATA%\Saku\savings.json`.

## Jalankan pengujian

```powershell
cargo test --lib
```

## Bangun & pasang APK Android (Windows)

Prasyarat:
- Target Rust Android: `rustup target add aarch64-linux-android`
- `cargo-apk2`: `cargo install cargo-apk2 --locked`
- Android SDK Platform 35, Build-Tools 35.0.1, dan NDK r30 (`30.0.16248370`)

Jalankan skrip build otomatis:

```powershell
.\build-apk.ps1
```

APK rilis bertanda tangan dihasilkan di `dist\Saku-v0.9.0-android.apk`. Untuk memasang ke ponsel Android via ADB:

```powershell
adb install -r dist\Saku-v0.9.0-android.apk
```
