# BARONG AI

<p align="center">
  <a href="https://github.com/DeragoLabs/derago-ai/releases/latest/download/derago-ai.exe">
    <img src="assets/download-windows.svg" alt="Download for Windows" width="300">
  </a>
</p>

Klien chat **DeepSeek** native yang ringan, ditulis penuh di **Rust** dengan **egui**.
Dirancang hemat memory (tanpa Electron / webview / Node) — satu file `.exe` kecil.

## Fitur (MVP)

- Chat streaming ke DeepSeek resmi (`api.deepseek.com`, OpenAI-compatible).
- Pilih model: `deepseek-chat`, `deepseek-reasoner`.
- Riwayat obrolan tersimpan lokal (SQLite) — aman saat app ditutup/restart.
- Render markdown ringan (blok kode monospace).
- System prompt bisa diatur.
- Dark mode.

## Pakai

1. Dapatkan API key dari <https://platform.deepseek.com> (menu API Keys).
2. Jalankan app, buka **⚙ Pengaturan**, tempel API key, pilih model, **Simpan**.
3. Mulai mengobrol. `Ctrl+Enter` untuk kirim, `Enter` untuk baris baru.

## Build

```powershell
cargo run            # debug
cargo build --release
```

Hasil rilis: `target\release\barong-hermes.exe`.

## Data

Tersimpan di `%APPDATA%\BARONG-AI-HERMES\`:
- `config.json` — API key + model + system prompt.
- `history.sqlite` — riwayat obrolan.

> API key disimpan sebagai teks di `config.json`. Untuk keamanan lebih baik,
> bisa diupgrade ke Windows Credential Manager (crate `keyring`) di versi berikutnya.

## Arsitektur

- `src/main.rs` — UI egui + state.
- `src/api.rs` — worker thread + streaming SSE (ureq, blocking, off-thread).
- `src/db.rs` — penyimpanan SQLite (rusqlite bundled).
- `src/config.rs` — konfigurasi + lokasi data.
