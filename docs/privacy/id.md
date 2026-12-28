# Kebijakan privasi Hamsooni Zip

Kebijakan ini berlaku untuk Hamsooni Zip.

Terakhir diubah: 2026-11-27. Kebijakan ini disimpan di repositori GitHub resmi sebagai `PRIVACY.md`. Bahasa lain ada di `docs/privacy/`.

## Ringkasan satu baris

Hamsooni Zip tidak mengumpulkan informasi pribadi.

Aplikasi ini tidak mengirim informasi lewat internet.

Membuat dan mengekstrak arsip hanya terjadi di PC ini.

## Pengumpulan dan pengiriman

Hamsooni Zip tidak membuat akun.

Aplikasi ini tidak mengumpulkan nama, alamat email, lokasi, atau pengenal iklan.

Catatan pemakaian tidak dikirim ke server eksternal.

Aplikasi ini tidak terhubung untuk memeriksa pembaruan.

Pada 2026-11-27, aplikasi ini tidak memiliki fitur yang mengirim permintaan lewat internet. Panduan tentang folder cloud hanya melihat jalur dan atribut berkas. Jaringan tidak dipakai.

## Berkas yang hanya tetap di PC ini

Kata sandi tidak disimpan di Pengaturan.

Pengaturan yang Anda pilih hanya tetap di PC ini.

Lokasi bawaan adalah:

Jika Anda meletakkan berkas `hamsooni-zip.portable` di samping exe, pengaturan disimpan di samping exe sebagai `hamsooni-zip.settings`.

- Pengaturan: `%LOCALAPPDATA%\HamsooniZip\settings.txt`
- Daftar jadwal: `schedules.txt` di folder yang sama
- Log jalannya jadwal: `schedule-log.txt` di folder yang sama
- Jika kata sandi cadangan terjadwal dinyalakan: `sched-pw-<nomor>.bin` di folder yang sama (kata sandi disimpan terkunci dengan perlindungan data Windows (DPAPI) sehingga hanya pengguna Windows ini di PC ini yang dapat membukanya. Berkas itu dihapus saat jadwal dihapus atau kata sandi dimatikan)
- Jika kunci pengaturan dinyalakan: `settings-lock.txt` di folder yang sama (hanya hash dan garam, bukan kata sandinya) dan `settings-lock.fail`
- Folder sementara: `%LOCALAPPDATA%\HamsooniZip\tmp` (dibersihkan saat pekerjaan selesai atau pada mulai berikutnya)
- Catatan mogok: `%LOCALAPPDATA%\HamsooniZip\crash` (tidak dibuat pada pemakaian biasa; paling banyak 5 berkas)

Jika Anda menyalakan kompresi terjadwal, tugas pengguna didaftarkan di Penjadwal Tugas Windows. Menghapus jadwal atau mencopot aplikasi dirancang agar tugas itu juga dihapus.

Jika Anda memakai cadangan terjadwal, secara bawaan sebuah file teks catatan cadangan (`_햄순이zip 백업 기록.txt`) disertakan di dalam file cadangan. Catatan itu dapat berisi waktu cadangan, nama jadwal, nama file sebagai jalur relatif terhadap folder yang dicadangkan, dan hasil untuk tiap file; nama pengguna dan nama PC tidak dimasukkan. Catatan hanya disimpan di perangkat Anda atau di lokasi simpan yang Anda pilih, dan penerbit tidak menerima atau mengumpulkannya. Log jadwal di PC ini (`schedule-log.txt`) hanya menyimpan jumlah dan hasil, tanpa nama file. Anda dapat mematikan fitur ini untuk setiap jadwal.

Jika Anda memakai perbaikan ZIP, folder `Hamsooni Zip recovered` dapat muncul di Dokumen hanya ketika ada berkas yang diperbaiki. Folder itu dapat tetap ada setelah aplikasi dicopot.

Arsip yang Anda buat atau ekstrak berada di lokasi yang Anda pilih. Aplikasi tidak mengirimnya ke luar.

Berkas pengaturan menyimpan nilai seperti tema, bahasa, mode (Mudah, Normal, Terperinci), dan pilihan tampilan. Jika Anda menambahkan folder simpan favorit, jalur itu juga disimpan. Log jadwal dapat menyimpan hasil pekerjaan dan jalur. Berkas-berkas ini hanya tetap di PC ini.

## ZIP berindeks dan indeks terjadwal (opsional)

Hanya jika Anda memilih ZIP berindeks, atau menyalakan penyertaan indeks pada cadangan terjadwal, berkas indeks (`AI_INDEX.json` dan sejenisnya) dapat disertakan di dalam arsip. Indeks dapat berisi jalur relatif di dalam arsip, ukuran, jenis, dan catatan yang Anda tulis, dan tergantung pengaturan dapat menyertakan waktu ubah dan sebagian nilai pemeriksaan. Indeks hanya disimpan di dalam arsip yang Anda buat, dan penerbit tidak menerima atau mengumpulkannya. Jika Anda memilih membuat indeks publik, indeks dan catatan dapat dibaca meskipun kata sandi tidak diketahui. Jika Anda mengunggah arsip atau indeks ke layanan AI atau awan, isi itu dapat diteruskan ke layanan tersebut; aplikasi tidak mengunggahnya untuk Anda.

## Catatan mogok

Catatan mogok hanya ditulis ketika program berhenti secara tak terduga, atau ketika Anda memilih untuk menyimpan informasi diagnostik.

Catatan itu berisi nilai untuk mencari penyebab, seperti versi aplikasi, pengenal komit, versi Windows, ukuran memori, nama prosesor, jumlah inti, dan jenis pekerjaan.

Jalur berkas disamarkan. Kata sandi tidak disertakan.

Aplikasi tidak mengirim catatan ini lewat internet. Catatan tetap di PC ini, kecuali Anda menyalin berkasnya sendiri.

## Pemindaian malware (opsional)

Hanya ketika Anda menyalakan fitur ini, isi arsip ditunjukkan ke antarmuka antivirus yang sudah terpasang di PC ini (Windows AMSI).

Berkas tidak diekstrak ke disk terlebih dahulu.

Hamsooni Zip tidak mengirim isi itu lewat internet.

Apa yang dilakukan antivirus menurut aturannya sendiri mengikuti panduan produk itu.

## Anak-anak

Aplikasi ini tidak ditujukan hanya untuk anak-anak.

Aplikasi ini tidak menanyakan usia, tidak membuat akun anak, dan tidak mengumpulkan lokasi atau kontak.

## Kontak

Kontak: email wholog.kr@gmail.com

Nama penerbit: Wholog

## Perubahan

Jika kebijakan ini berubah, tanggal pada dokumen ini diperbarui.

Saat ini tidak ada rancangan untuk menambah fitur jaringan. Jika perubahan seperti itu dibuat, kebijakan ini akan diperbarui lebih dulu.
