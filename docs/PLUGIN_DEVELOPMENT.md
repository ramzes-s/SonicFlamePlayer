# Руководство по разработке плагинов для SonicFlame Player (`.sfp`)

Плагины в **SonicFlame Player** поставляются в виде однофайловых сжатых и зашифрованных контейнеров формата `.sfp`. Логика плагина компилируется в песочницу **WebAssembly (`wasmi`)**, а интерфейс работает в изолированном `<iframe sandbox="allow-scripts">` с инжектированным мостом `window.SonicFlamePlugin` и переменными текущей темы плеера.

---

## 1. Структура проекта плагина

Исходный код плагинов размещается в `plugins-src/<plugin_name>/`:

```text
plugins-src/my_plugin/
├── Cargo.toml        # Конфиг Rust-крейта (crate-type = ["cdylib"])
├── manifest.json     # Метаданные, права доступа, размеры окна и слот (ОБЯЗАТЕЛЬНО)
├── ui.html           # Интерфейс плагина (ОБЯЗАТЕЛЬНО для плагинов с UI)
├── ui.css            # Опционально: будет автоматически встроено в <head> ui.html
├── ui.js             # Опционально: будет автоматически встроено перед </body> ui.html
├── secrets.json      # Опционально: приватные ключи/параметры (хранятся только в RAM)
├── plugin.wasm       # Скомпилированный WASM-модуль (либо берётся из target/.../release/*.wasm)
└── src/
    └── lib.rs        # Реализация обработчика plugin_call на базе sfp-sdk
```

> При упаковке через `pack_plugin --dir` обязателен `manifest.json`. `plugin.wasm` подхватывается либо из корня папки плагина, либо из `target/wasm32-unknown-unknown/release/*.wasm`. Файлы `ui.css` и `ui.js`, если присутствуют, автоматически вклеиваются хостом внутрь `ui.html`.

### Минимальный `Cargo.toml`
```toml
[package]
name = "my_plugin"
version = "1.0.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
sfp-sdk = { path = "../sfp-sdk" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

Также добавьте имя папки плагина в `members` корневого `plugins-src/Cargo.toml`.

---

## 2. Манифест (`manifest.json`)

Пример полного `manifest.json`:

```json
{
  "name": "my_plugin",
  "display_name": "Мой плагин",
  "author": "Автор",
  "version": "1.0.0",
  "entry": "my_plugin",
  "description": "Краткое описание возможностей плагина",
  "settings_page": true,
  "window_width": 800,
  "window_height": 600,
  "sidebar_icon_svg": null,
  "exclusive_audio": false,
  "mount_slot": null,
  "permissions": [
    "db:read",
    "storage:plugin"
  ],
  "requires": []
}
```

### Поля `PluginManifest`

| Поле | Тип | Обяз. | Описание |
| :--- | :--- | :--- | :--- |
| `name` | `string` | Да | Уникальный ID плагина (латиница, цифры, `_`, `-`). Должен совпадать при обновлении `.sfp`. |
| `display_name` | `string` | Нет | Отображаемое название в списке плагинов и заголовке окна. |
| `author` | `string` | Нет | Имя автора. |
| `version` | `string` | Нет | Версия (например, `"1.0.0"`). |
| `entry` | `string` | Нет | Точка входа (обычно равна `name`). |
| `description` | `string` | Нет | Описание плагина в окне **Настройки → Плагины**. |
| `settings_page` | `bool` | Нет | При `true` и наличии `ui.html` в карточке плагина появляется кнопка **«Открыть»**. |
| `window_width` | `u32` | Нет | Ширина окна `PluginHostWindow` (по умолчанию `960`). |
| `window_height` | `u32` | Нет | Высота окна `PluginHostWindow` (по умолчанию `700`). |
| `permissions` | `string[]` | Нет | Список запрашиваемых разрешений (см. раздел 3). |
| `requires` | `string[]` | Нет | Зарезервированный список зависимостей. |
| `sidebar_icon_svg` | `string \| null` | Нет | SVG-строка иконки (с `stroke="currentColor"` / `fill="currentColor"`), добавляющая кнопку в левую панель плеера. |
| `exclusive_audio` | `bool` | Нет | Если `true`, при открытии окна плагина останавливается основное воспроизведение и блокируется главное окно. |
| `mount_slot` | `string \| null` | Нет | Слот встраивания в интерфейс плеера. Поддерживается `"transport-visualization"` (блок в нижней панели управления). |

---

## 3. Разрешения (`permissions`)

Хост проверяет каждое разрешение перед выполнением операции как со стороны WASM, так и со стороны `postMessage` из `ui.html`:

| Разрешение | Что разрешает |
| :--- | :--- |
| `db:read` | Чтение треков из SQLite-библиотеки (`db_query_tracks`, `db_fingerprint`, `library_has_tracks`, `library_get_default_folder`), а также выбор папки в UI. |
| `storage:plugin` | Персистентное key-value хранилище плагина (`storage_get`, `storage_set`), изолированное ключом `plugin_data::<name>::<key>`. |
| `fs:stat` | Получение размеров файлов на диске (`fs_file_sizes`). |
| `fs:reveal` | Открытие папки с файлом в проводнике ОС (`SonicFlamePlugin.host.showInFolder`). |
| `fs:write_library` | Перенос файлов (`fs_move_track`), загрузка во временный файл (`fs_temp_download`), сохранение с тегами (`fs_save_audio_tagged`), удаление временных файлов (`fs_delete_temp`), диалог выбора папки (`fs_pick_folder`, `pickLibraryFolder`). |
| `trash:delete` | Удаление файла в корзину ОС с удалением записи из БД (`trash_delete`). |
| `net:http` | Выполнение HTTP-запросов из WASM (`http_request`) и открытие внешних ссылок. |
| `net:open_external` | Открытие внешних URL в браузере (`SonicFlamePlugin.host.openExternalUrl`). |
| `player:play` | Управление основным плеером из UI (`playTrack`, `playArtist`, `playGenre`, `openFolder`) и песочничное предпрослушивание из WASM (`preview_play`, `preview_control`, `preview_status`). |
| `audio:visualizer` | Подписка на реальный поток FFT-спектра и ритма (`SonicFlamePlugin.visualizer.onFrame`). |

---

## 4. WASM ABI и SDK (`sfp-sdk`)

### Обязательные экспорты WASM
Модуль должен экспортировать:
- `memory` — линейная память WebAssembly;
- `plugin_alloc(size: i32) -> i32` и `plugin_free(ptr: i32, size: i32)` (предоставляются `sfp-sdk` автоматически);
- `plugin_call(action_ptr: i32, action_len: i32, payload_ptr: i32, payload_len: i32) -> i64` — основная точка входа, возвращающая упакованный указатель `(ptr << 32) | len` на UTF-8 JSON (или `{ "error": "..." }`).

Пример `src/lib.rs`:

```rust
use serde::{Deserialize, Serialize};
use sfp_sdk::{pack_error, pack_json, read_str, storage_get, storage_set};

#[derive(Serialize, Deserialize, Default)]
struct MyData {
    value: String,
}

#[no_mangle]
pub extern "C" fn plugin_call(
    action_ptr: i32,
    action_len: i32,
    payload_ptr: i32,
    payload_len: i32,
) -> i64 {
    let action = unsafe { read_str(action_ptr, action_len) };
    let payload = unsafe { read_str(payload_ptr, payload_len) };

    match action.as_str() {
        "ping" => pack_json(&serde_json::json!({ "ok": true, "echo": payload })),
        "save" => match storage_set("key", &payload) {
            Ok(()) => pack_json(&serde_json::json!({ "saved": true })),
            Err(e) => pack_error(&e),
        },
        "load" => match storage_get("key") {
            Ok(val) => pack_json(&serde_json::json!({ "value": val })),
            Err(e) => pack_error(&e),
        },
        _ => pack_error(&format!("Unknown action: {}", action)),
    }
}
```

### Методы `sfp-sdk` и поддерживаемые `host_request` операции

| Функция в `sfp_sdk` | `op` в `host_request` | Описание |
| :--- | :--- | :--- |
| `query_tracks()` | `db_query_tracks` | Возвращает список `HostTrack` из библиотеки. |
| `db_fingerprint()` | `db_fingerprint` | Отпечаток текущего состояния таблицы треков (для инвалидации кеша). |
| `file_sizes(&paths)` | `fs_file_sizes` | Размеры файлов в байтах. |
| `storage_get(key)` | `storage_get` | Чтение значения из хранилища плагина. |
| `storage_set(key, value)` | `storage_set` | Запись значения в хранилище плагина. |
| `trash_delete(filepath)` | `trash_delete` | Перемещение файла в корзину и удаление из БД. |
| `http_request(method, url, headers, body)` | `http_request` | HTTP-запрос из WASM (возвращает `HttpResponse`). |
| `now_unix_secs()` | `now_unix_secs` | Текущее время Unix (секунды). |
| `library_get_default_folder()` / `library_get_folder_info()` | `library_get_default_folder` | Путь к основной папке библиотеки. |
| `fs_move_track(filepath, dest_dir, auto_rename)` | `fs_move_track` | Безопасный перенос трека с обновлением пути в БД. |
| `library_has_tracks(&items)` | `library_has_tracks` | Поиск совпадений в локальной библиотеке по артисту и названию. |
| `fs_temp_download(url, headers, name)` | `fs_temp_download` | Скачивание аудио во временный файл с анализом кодека (`TempAudioProbe`). |
| `fs_delete_temp(filepath)` | `fs_delete_temp` | Удаление временного файла. |
| `fs_pick_folder(title, start_dir)` | `fs_pick_folder` | Нативный диалог выбора папки. |
| `fs_file_exists(filepath)` | `fs_file_exists` | Проверка существования файла. |
| `fs_save_audio_tagged(&req)` | `fs_save_audio_tagged` | Сохранение аудио в библиотеку с записью тегов и обложки. |
| `preview_play(filepath)` | `preview_play` | Воспроизведение файла во встроенном превью-плеере плагина. |
| `preview_control(cmd, pos_ms)` | `preview_control` | Команды `"pause"`, `"resume"`, `"stop"`, `"seek"`. |
| `preview_status()` | `preview_status` | Состояние превью-плеера (`PreviewStatus`). |
| `parse_and_normalize_genres(raw)` | *(локально)* | Разбор и нормализация строки жанров. |

> Ограничение песочницы `wasmi`: на один вызов `plugin_call` выделяется `MAX_WASM_FUEL = 25_000_000_000`.

---

## 5. JavaScript API в `ui.html` (`window.SonicFlamePlugin`)

Хост автоматически инжектирует объект `window.SonicFlamePlugin` и переменную `window.__SFP_MOUNT_SLOT__` внутрь `<head>` плагина.

### Определение режима запуска (окно или встроенный слот)
```js
const isEmbedded = window.__SFP_MOUNT_SLOT__ === "transport-visualization";
// То же значение доступно в SonicFlamePlugin.mountSlot
```
Один `ui.html` может одновременно служить и окном настроек (`__SFP_MOUNT_SLOT__ === null`), и встроенным виджетом в слоте (`__SFP_MOUNT_SLOT__ === "transport-visualization"`).

### Вызов WASM-действий
```js
const result = await window.SonicFlamePlugin.call("get_settings", { /* payload */ });
```

### Поток аудио-спектра и ритма (`audio:visualizer`)
```js
const unsubscribe = window.SonicFlamePlugin.visualizer.onFrame((frame) => {
  // frame.bands: number[48] — логарифмические полосы (~32 Гц .. 15.5 кГц), 0..1
  // frame.bass: number      — энергия низких частот, 0..1
  // frame.mid: number       — энергия средних частот, 0..1
  // frame.high: number      — энергия высоких частот, 0..1
  // frame.rms: number       — общий уровень громкости, 0..1
  // frame.beat: number      — импульс удара/ритма (spectral flux + bass onset), 0..1
  // frame.playing: boolean  — активен ли сейчас звук
});
```

### Синхронизация событий между окном плагина и встроенным слотом
```js
// Отправка из окна настроек плагина:
window.SonicFlamePlugin.events.emit("visualizer-settings-changed", settings);

// Приём во встроенном слоте:
window.SonicFlamePlugin.events.on("visualizer-settings-changed", (nextSettings) => {
  // мгновенное применение без перезагрузки
});
```

### Управление плеером и хостом
- `SonicFlamePlugin.player.playTrack(track)` *(нужен `player:play`)*
- `SonicFlamePlugin.player.playArtist(artist)` *(нужен `player:play`)*
- `SonicFlamePlugin.player.playGenre(genre)` *(нужен `player:play`)*
- `SonicFlamePlugin.player.openFolder(folderPath, folderName)` *(нужен `player:play`)*
- `await SonicFlamePlugin.player.getCurrentTrack()` — возвращает данные текущего играющего трека.
- `SonicFlamePlugin.host.showInFolder(filepath)` *(нужен `fs:reveal`)*
- `SonicFlamePlugin.host.openExternalUrl(url)` *(нужен `net:http` или `net:open_external`)*
- `await SonicFlamePlugin.host.pickLibraryFolder({ title, initialFolderPath })` *(нужен `fs:write_library` или `db:read`)*
- `SonicFlamePlugin.host.close()` — закрывает окно плагина.

---

## 6. Стили, классы и CSS-переменные темы

Хост автоматически синхронизирует цвета и переменные текущей темы плеера (включая адаптивный акцент обложки) при загрузке и каждом изменении темы.

### Основные CSS-переменные
- **Акцент и схема:** `--accent-color`, `--accent-color-rgb` (удобно для `rgba(var(--accent-color-rgb), 0.2)`), `color-scheme` (`dark` / `light`).
- **Фоны:** `--sf-bg-base`, `--sf-bg-panel`, `--sf-bg-surface`, `--sf-bg-elevated`, `--sf-bg-input`, `--sf-bg-hover`, `--sf-bg-active`, `--sf-bg-overlay`, `--sf-bg-card`, `--sf-dropdown-bg`, `--sf-card-bg`.
- **Текст:** `--sf-text-primary`, `--sf-text-secondary`, `--sf-text-muted`, `--sf-text-dim`, `--sf-text-on-accent`, `--sf-text-danger`, `--sf-text-success`.
- **Границы и скругления:** `--sf-border-subtle`, `--sf-border-default`, `--sf-border-strong`, `--sf-radius-xs`, `--sf-radius-sm`, `--sf-radius-md`, `--sf-radius-lg`, `--sf-radius-pill`.
- **Тени и эффекты:** `--sf-card-border`, `--sf-card-shadow`, `--sf-backdrop-blur`, `--sf-shadow-card`, `--sf-shadow-modal`.
- **Плашки и статусы:** `--sf-pill-bg`, `--sf-pill-border`, `--sf-pill-text`, `--sf-pill-lossless-bg`, `--sf-pill-lossless-border`, `--sf-pill-lossless-text`, `--sf-danger`, `--sf-danger-bg`, `--sf-danger-border`.
- **Виджеты и скроллбар:** `--sf-widget-bg`, `--sf-widget-card-bg`, `--sf-widget-card-border`, `--sf-widget-card-shadow`, `--sf-widget-card-radius`, `--sf-widget-control-bg`, `--sf-widget-control-border`, `--sf-widget-control-radius`, `--sf-widget-btn-bg`, `--sf-widget-btn-hover-bg`, `--sf-widget-btn-border`, `--sf-widget-btn-text`, `--sf-widget-transition`, `--sf-scrollbar-thumb`, `--sf-scrollbar-thumb-hover`, `--sf-loader-track`, `--sf-loader-highlight`.

### Встроенные CSS-классы хоста
В любой плагин автоматически инжектируются стандартизированные классы:
- `.sf-card` — карточка/панель с фоном, рамкой, тенью и blur текущей темы.
- `.sf-input`, `.sf-select` — поля ввода и выпадающие списки.
- `.sf-btn` — стандартная кнопка.
- `.sf-btn-primary` — акцентная кнопка действия (`--accent-color` + `--sf-text-on-accent`).
- `.sf-badge` — компактный бейдж.

> **Важно для `mount_slot`:** в режиме встроенного слота `html, body` принудительно получают `background: transparent !important`, чтобы виджет органично ложился поверх панели управления. Для рисования используйте `<canvas>` с учётом `window.devicePixelRatio`.

---

## 7. Сборка и упаковка в `.sfp`

1. Соберите WASM-модуль (требуется target `wasm32-unknown-unknown`):
   ```powershell
   cargo build --manifest-path plugins-src/Cargo.toml --package my_plugin --target wasm32-unknown-unknown --release
   ```
2. Скопируйте скомпилированный `.wasm` (при необходимости) и упакуйте плагин утилитой `pack_plugin`:
   ```powershell
   Copy-Item -Force "plugins-src/target/wasm32-unknown-unknown/release/my_plugin.wasm" "plugins-src/my_plugin/plugin.wasm"
   cargo run --manifest-path src-tauri/Cargo.toml --bin pack_plugin -- --dir plugins-src/my_plugin plugins-dist/my_plugin.sfp
   ```
3. Установите полученный `my_plugin.sfp` в плеере через **Настройки → Плагины → Добавить плагин** (или замените существующую версию кнопкой **Обновить**).
