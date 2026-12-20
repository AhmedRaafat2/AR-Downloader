# AR-Downloader (Rust)

مدير تحميلات لسطح المكتب مكتوب بالكامل بلغة **Rust** مع إضافة متصفح (Chrome / Edge / Firefox)، تطوير **Ahmed Raafat**.

## هيكل المشروع
```text
├─ crates/ar-engine/   المحرك الأساسي (HTTP متعدد الاتصالات، الاستئناف، HLS، yt-dlp، Grabber، الجدولة، Checksum)
├─ crates/ar-app/      تطبيق سطح المكتب (eframe/egui) + الخادم المحلي للتواصل مع الإضافة
├─ crates/ar-host/     Native Messaging Host لإضافات المتصفح
├─ extension/          إضافة Chrome / Edge / Firefox (Manifest V3)
└─ installer/          ملف إعداد Inno Setup لـ Windows
```

## المزايا
- **تحميل متعدد الاتصالات** (حتى 32 اتصالًا) باستخدام `Range` requests مع Fallback تلقائي.
- **الإيقاف والاستئناف** وحفظ حالة الأجزاء على القرص (`.part` + `.ardl.json`).
- **قوائم الانتظار والجدولة** + إجراءات بعد الانتهاء (`Exit` / `Sleep` / `Shutdown`).
- **تصنيف تلقائي للملفات** (`Videos`, `Music`, `Documents`, `Archives`, `Programs`, `Other`).
- **دعم الفيديو والميديا**:
  - استخراج الجودات وقوائم التشغيل والترجمات عبر `yt-dlp`.
  - دمج الفيديو والصوت وقص مقاطع الفيديو عبر `ffmpeg`.
  - **دعم `HLS / m3u8`** مدمج داخل المحرك.
  - **تثبيت/تحديث `yt-dlp` تلقائيًا** من الإعدادات.
- **تعديلات إضافة المتصفح الخاصة بك**:
  - **اسم الملف نظيف بدون أقواس الدقة** (مثل `Video Title.mp4` مباشرة).
  - **عرض الحجم الفعلي فقط بجانب كل جودة** — لا يعرض `filesize_approx` ولا أي أحجام تقريبية.
- **أدوات إضافية**: `Grabber` لجمع روابط الصفحات، إضافة روابط متعددة دفعة واحدة، استيراد/تصدير القوائم، حد سرعة عام ولكل ملف، دعم البروكسي، وفحص بصمة `SHA-256`.
- **Native Messaging Host** (`ar-host.exe`) للربط المباشر مع المتصفح.

## البناء والاختبار
```bash
cargo test --workspace
cargo build --release --workspace
```
أو عبر **GitHub Actions** تلقائيًا عند كل push إلى `main` (يُبنى `AR-Downloader-Setup.exe` ويُنشر في Releases عند وجود `[release]` في رسالة الـ commit).

## الترخيص
[MIT License](LICENSE) — © 2026 Ahmed Raafat.
