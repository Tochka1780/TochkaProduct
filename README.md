# TochkaProduct

Нативное десктопное приложение для **STALCRAFT** на **Rust + Skia**: мониторинг аукциона, учёт сделок, выбросы, кланы, профиль игрока, калькуляторы сборок/TTK/модулей/арсенала/заточки и настраиваемый оверлей-прицел.

- **Сайт:** https://tochka-product-site-production.up.railway.app
- **Скачать (Windows 10/11 x64):** [TochkaProduct-Skia-Setup.exe](https://tochka-product-site-production.up.railway.app/downloads/TochkaProduct-Skia-Setup.exe)

## Возможности

- **Мониторинг аукциона (`Лоты`)** — прямой `EXBO API` и пользовательский URL, регионы `RU / EU / NA / SEA`, фильтры по прибыли, выкупу и ликвидности, избранное, чёрный список и звуковые уведомления.
- **Выбросы, кланы и профиль игрока** — актуальный статус выбросов, поиск кланов и просмотр профиля в одном окне.
- **Учёт сделок (`accounting.json`)** — локальный журнал покупок и продаж с расчётом чистой прибыли.
- **Инструменты и сборки** — калькуляторы **Сборок** (на базе `stalzone-database`), **TTK**, **Модулей**, **Арсенала** и **Заточки** (`+1…+15`).
- **Оверлей-прицел** — прозрачный click-through оверлей поверх игры (6 режимов, включая свой PNG/SVG файл, цвет, смещение, пресеты в `crosshair.json`).
- **Автообновление** — проверка новых сборок при запуске и тихое обновление прямо внутри приложения с сохранением локальных настроек.

## Настройка

1. Скопируйте `config.example.json` в `config.json` (рядом с `tochka-skia.exe` или в корне проекта).
2. Укажите `exbo_token` или пару `client_id` / `client_secret` (либо задайте переменные окружения `EXBO_TOKEN`, `EXBO_CLIENT_ID`, `EXBO_CLIENT_SECRET`).
3. Не коммитьте `config.json` и `installer/config.default.json` — они добавлены в `.gitignore`.

## Сборка из исходников

```powershell
# Skia-приложение (release)
cargo build --release --manifest-path skia_ui\Cargo.toml

# Установщик TochkaProduct-Skia-Setup.exe
powershell -NoProfile -ExecutionPolicy Bypass -File "installer\build_skia_installer.ps1"
```

## Участники

- **Tochka1780** — автор и мейнтейнер
- **Antigravity** — разработка, дизайн сайта, автообновления и релизы

## Примечание

Неофициальный инструмент сообщества. Не связан с EXBO.
