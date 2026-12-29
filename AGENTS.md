# Правила работы с проектом TochkaProduct

## Автообновление и деплой каждого нового билда (Skia)

После любых изменений в приложении `skia_ui` или установщике `installer`, когда собирается новый релиз/билд:

1. **Обнови версию:**
   - Подними `version` (например, patch `0.1.0` -> `0.1.1`) в `skia_ui/Cargo.toml` и синхронизируй отображаемую версию в:
     - `installer/src/skia_main.rs` (`APP_VERSION` и подпись в UI),
     - `site/index.html` (все упоминания `v0.1.x` и `0.1.x (Skia)`).
2. **Пересобери приложение, установщик и метаданные обновления:**
   - Запусти:
     ```powershell
     powershell.exe -NoProfile -ExecutionPolicy Bypass -File "installer\build_skia_installer.ps1"
     ```
   - Скрипт автоматически выставит новый `TOCHKA_BUILD_ID`, соберёт `tochka-skia.exe` и `TochkaProduct-Skia-Setup.exe`, скопирует установщик в `site/downloads/TochkaProduct-Skia-Setup.exe` и обновит `site/version.json` (UTF-8 без BOM).
3. **Задеплой сайт и инсталлер на Railway:**
   - Убедись, что в `PATH` есть `C:\Program Files\nodejs` и `$env:APPDATA\npm`.
   - Выполни из папки `site`:
     ```powershell
     railway up --service 9a1043f8-29ee-4fb5-8b67-1ca23fe8c823 --detach
     ```
   - URL сайта: `https://tochka-product-site-production.up.railway.app`
   - Endpoint проверки обновлений: `/api/version`
   - Админ-панель статистики скачиваний: `/admin` (токен хранится в переменной окружения `ADMIN_TOKEN` на Railway; не коммитить его в файлы).

## Требования к контенту сайта (`site/`)

- Не добавлять на сайт упоминания `aigex`.
- Не добавлять строку «Источники API» в таблицу/список параметров сборки.
- Не добавлять на сайт инструкции по сборке установщика из исходников.
- Все ссылки скачивания должны вести на `downloads/TochkaProduct-Skia-Setup.exe`, чтобы работал трекер скачиваний.
