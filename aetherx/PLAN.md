# پلن AetherX (هر قدم = یک چت)

## آنچه در پایه از قبل هست (دوباره ساخته نشود)
TUN ویندوز/لینوکس/مک (`tun.rs`)، FFI و اعلام تغییر شبکه (`ffi.rs`, `context.rs`)، SNI فهرستی و `none`
و `--masque-sni-file` (`sni.rs`)، ECH (`ech.rs`)، انتخاب خودکار (`auto_transport.rs`)، watchdog،
doctor، کنترل HTTP با /status (`control.rs`)، نمونه اندروید و iOS (`aether/examples`).
وجود این‌ها از روی سورس دیده شده؛ درست کارکردنشان هنوز تست نشده.

## بخش الف: هسته و ضد مسدودسازی
| قدم | کار | فایل‌های اصلی | معیار پایان |
|---|---|---|---|
| 01 | سبز شدن build همه سکوها | .github/workflows/aetherx-build.yml | همه job ها سبز |
| 02 | (انجام شد، با هسته واقعی تست نشده) اسکریپت تست | aetherx/tests/ | یک فایل نتیجه برای هر اپراتور |
| 03 | تکمیل تشخیص شکست؛ FailureKind از قبل هست، دلیل‌های ثبت‌نام و قطع داده اضافه و در لاگ نوشته شود | sni.rs (classify_error) | تست واحد برای هر دلیل |
| 04 | فایل SNI قابل ویرایش که خودکار بارگذاری شود | sni.rs, settings.rs | تغییر فایل بدون build اثر کند |
| 05 | build_waves از قبل H3 و H2 با SNI و fragment دارد؛ فقط موج ECH و opener و بدون SNI (اگر نیست) اضافه شود. ادعای گزارش SNI روی 162.159.198.x بررسی شود | auto_transport.rs | با شکست یکی، بعدی امتحان شود |
| 06 | ادامه fallback: WireGuard، بعد Psiphon/Tor | auto_transport.rs, modes/ | همان |
| 07 | تأیید عبور چند ثانیه داده واقعی | watchdog.rs, tunnelping.rs | تونل نیمه‌مرده رد شود |

## بخش ب: سرعت و شبکه
| قدم | کار | فایل‌ها |
|---|---|---|
| 08 | ماژول شناسه شبکه (MCC/MNC یا هش gateway) + تست | netid.rs (جدید) |
| 09 | کش جدا برای هر شبکه، نسخه‌دار و اتمیک | lastconn.rs |
| 10 | تشخیص تغییر شبکه بدون TUN (ویندوز، لینوکس)، debounce ۱ تا ۲ ثانیه، لغو تلاش قبلی، SOCKS باز بماند، Sleep/Resume | context.rs, tun.rs |
| 11 | کنترل JSON با --control stdio (رویداد و دستور) | control.rs |
| 12 | حالت اسکن smart؛ ریکانکت اول با endpoint قبلی، backoff تصادفی، سقف مصرف دیتا | prober.rs, modes/ |
| 13 | --prefer-country | exitloc.rs |
| 14 | امنیت: SOCKS فقط loopback، tls-verify، پنهان‌سازی لاگ | socks.rs, logging.rs |

## بخش ج: برنامه‌ها
| قدم | کار |
|---|---|
| 15 | TUN ویندوز: حلقه ترافیک، نشت DNS و IPv6، kill switch، برگشت بعد از کرش، سرویس با دسترسی بالا و UI بدون آن، دسترسی محدود فایل هویت |
| 16 | رابط ساده ویندوز با یک دکمه |
| 17 | اسکلت اندروید از aether/examples/android؛ minSdk 26 (workflow فعلاً platform 29 می‌سازد، بررسی شود) و addDisallowedApplication |
| 18 | دکمه اتصال و foreground service |
| 19 | NetworkCallback، سیم‌کارت دیتا، Doze |
| 20 | ساخت APK در Actions |
| 21 | بسته‌بندی لینوکس، مک، OpenWrt |
| 22 | تغییر نام، مجوزها، امضای برنامه‌ها، checksum، تست همه اپراتورها و سناریوهای فاز ۹ سند، انتشار با سورس |

مرجع قدم 16 تا 19: ref/android-app/AetherGUI-main (رابط در android/app/src/main/java، به‌خصوص AetherVpnService.java؛
نسخه ویندوزش در src و src-tauri). هسته ما TUN را خودش با fd می‌گیرد (aether/examples/android)، پس hev-socks5-tunnel
فقط اگر آن روش کار نکرد لازم است. minSdk مرجع 26 است.

iOS: هسته قابلیت کتابخانه دارد ولی برنامه VPN به حساب توسعه‌دهنده Apple و Mac نیاز دارد؛ فعلاً خارج از پلن.
اگر قدمی بزرگ بود، به 05a و 05b تقسیم شود.
