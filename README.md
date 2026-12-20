# AR-Downloader

مدير تحميلات لسطح المكتب مع إضافة متصفح (Chrome / Edge / Firefox)، تطوير **Ahmed Raafat**.

## المزايا
- **تحميل متعدد الاتصالات**: تقسيم الملفات إلى عدة أجزاء متوازية (حتى 16 اتصالًا) باستخدام `Range` requests، مع الرجوع التلقائي لاتصال واحد إذا لم يدعم السيرفر التقسيم.
- **الإيقاف والاستئناف**: حفظ حالة التحميل والأجزاء على القرص للاستئناف حتى بعد إغلاق البرنامج.
- **إدارة قائمة الانتظار**: تحديد الحد الأقصى للتحميلات المتزامنة والتحكم في الإيقاف/الاستئناف/الحذف.
- **تصنيف تلقائي للملفات**: تنظيم تلقائي داخل مجلدات (`Videos`, `Music`, `Documents`, `Archives`, `Programs`, `Other`).
- **إضافة للمتصفح (Manifest V3)**:
  - زر تحميل عائم فوق الفيديو يعرض الجودات المتاحة.
  - **اسم ملف نظيف بدون أقواس الدقة** (مثل `Video Title.mp4` مباشرة بدلًا من `Video Title [1080p].mp4`).
  - **عرض الحجم الفعلي فقط بجانب كل جودة** — لا يعرض أي أحجام تقريبية أو مُقدَّرة.
- **دعم الفيديو عبر `yt-dlp` و`ffmpeg`**: عند توفرهما على الجهاز أو داخل مجلد `tools/`.
- **تحديد السرعة**: حد اختياري للسرعة العامة (KB/s).
- **مراقبة الحافظة**: خيار لإضافة الروابط المنسوخة بسهولة.
- **واجهة ثنائية اللغة**: العربية والإنجليزية.

## التشغيل من الكود المصدري
```bash
pip install -r requirements.txt
python main.py
```

## تشغيل الاختبارات
```bash
python -m unittest discover -s tests -v
node --check extension/background.js
node --check extension/content.js
node --check extension/popup.js
node extension/test/check.js
```

## تثبيت إضافة المتصفح
1. افتح `chrome://extensions` (أو `edge://extensions`).
2. فعّل **Developer mode**.
3. اضغط **Load unpacked** واختر مجلد `extension/`.

## البناء والتثبيت (Windows Installer)
يعمل workflow البناء في [build.yml](.github/workflows/build.yml) تلقائيًا عند كل push إلى `main` على GitHub Actions لبناء:
- `AR-Downloader.exe` (باستخدام PyInstaller)
- `AR-Downloader-Setup.exe` (باستخدام Inno Setup)

وعند وضع `[release]` في رسالة الـ commit على `main` يتم نشر GitHub Release تلقائيًا بملف التثبيت.

## الترخيص
[MIT License](LICENSE) — © 2026 Ahmed Raafat.
