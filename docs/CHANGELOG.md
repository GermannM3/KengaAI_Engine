## Не выпущено (`kengai_shell` 0.1.0 — окно winit + wgpu surface, ввод и блит кадра; `hello_nightwatch` v3.7 с `--play`)

- Новый крейт **`kengai_shell` 0.1.0** (`crates/shell`, 9 unit-тестов + 1 doc-тест; P0-1):
  - `run(ShellConfig, Box<dyn FrameSource>) -> Result<(), String>`: окно winit 0.30 (1280×720 по
    умолчанию, минимальный размер 800×450), wgpu-surface с выбором sRGB-формата, `AutoVsync`
    (`vsync = false` → `AutoNoVsync`), `Resized` → переконфигурация surface, `F11` — переключение
    borderless-fullscreen, `Esc` — закрыть окно (`exit_on_escape`), `CloseRequested`, `max_frames`
    для автотестов/бенчмарка, `print_stats`.
  - `FrameSource`: `update(dt, &mut InputState) -> Option<Vec<u32>>` (кадр 1280×720 ARGB, блит на
    surface через `renderer_gpu::UiBlit` с letterbox/pillarbox; `fit_rect` — та же математика
    отдельной функцией), `on_resize`, `shutdown`.
  - `InputState` + `Key` (`input.rs`): клавиши A–Z, Num0–9, стрелки, Enter/Escape/Space/Tab/Backspace,
    Shift/Ctrl/Alt, F1–F12; `is_held`/`was_pressed`/`was_released`, `held_keys`/`pressed_keys`,
    `key_down(k, repeat)` (авто-повтор не плодит фронт), `key_up`, `clear_held` (потеря фокуса),
    `reset`, `end_frame` (сбрасывает фронты, `mouse_delta`, `wheel`, `text`); мышь (позиция в
    физических пикселях, дельта, ЛКМ/ПКМ, колесо), текст; `map_key(KeyCode) -> Option<Key>`.
  - `FpsCounter` (`fps.rs`): окно усреднения 1 с (`FpsReport { fps, worst_dt, frames, total_frames }`),
    `fps()`, `average_fps()`, эпсилон на f32-округление (60 кадров по 1/60 с закрывают окно 1.0 с);
    титул окна обновляется 4 раза в секунду: `<title> — 60 FPS · кадр 1234`; строка
    `[kengai_shell] frame N · 59.9 FPS · worst 16.7 ms` — раз в окно; при закрытии — итог
    `[kengai_shell] closed: N frames in T s, average F FPS`.
  - Тесты: маппинг клавиш, фронты/held/авто-повтор/фокус/сброс дельт, FPS-окно 60 FPS и 30 FPS с
    одним «рывком» 0.1 с, клампы дельты, `fit_rect` (16:9, letterbox, pillarbox, вырожденные размеры),
    конфиг по умолчанию.
- **`hello_nightwatch` v3.7**: `--play` — окно 1280×720 (`kengai_shell`), 60 Гц скрипт-срез
  проигрывается в реальном времени и зацикливается (улица → интерьер → босс), `WASD`/стрелки двигают
  героя поверх скриптового движения (демонстрация `RawInput`), `Space` — пауза, `R` — рестарт,
  `F11` — фуллскрин, `Esc` — выход; в титуле FPS и счётчик кадров; `--play --frames N` закрывает окно
  через N кадров (автотест). Для этого `render_frame` разделён на `render_pixels` (Vec<u32> для окна)
  и `render_frame` (PPM для headless-режима), загрузка сцены вынесена в `load_renderer()`.
  Проверено локально: окно 1280×720 `Bgra8UnormSrgb`, `AutoVsync`, 75.0–75.6 FPS на 75-Гц мониторе,
  `--play --frames 200` — 200 кадров за 2.7 с (75.2 FPS), `Esc` закрывает окно (180 кадров, exit 0);
  headless-сценарий без изменений (`hits=9/9`, `ghouls_down=5/5`, `hp=56%`, 82 события звука).
- Итог по тестам: **16 крейтов, 152/152 unit-теста** (было 15/143: +9 `kengai_shell`); doc-тесты:
  `kengai_audio` 3, `kengai_assets2d` 1, `kengai_shell` 1. CI проверяет `kengai_shell` в check и test.
- Честно: блит принимает кадр 1280×720 (ARGB `u32`, размер зашит в `UiBlit`), произвольные разрешения
  кадра — позже; окно shell и `renderer_2d` используют два разных wgpu-устройства (кадр передаётся
  через CPU-буфер `Vec<u32>`), общий device/прямой GPU-блит — оптимизация следующего шага; `--play`
  пока листает скриптовый таймлайн с ручным смещением героя, полноценного игрового состояния и ИИ
  (P0-2) нет; звук в `--play` не проигрывается (P0-3).

## Не выпущено (`kengai_assets2d` 0.1.0 — загрузчик 2D-ассетов, JSON-манифест и state-machine анимаций; `renderer_2d` 0.4.0 — `Texture::from_rgba`; `hello_nightwatch` v3.6 на манифесте)

- Новый крейт **`kengai_assets2d` 0.1.0** (`crates/assets2d`, 16 unit-тестов + 1 doc-тест, CPU-only):
  - `image_io`: `decode`/`decode_file` (PNG, WebP, JPEG, GIF, BMP… через `image` → RGBA8 `ImageData`),
    `validate`, `downsample` (box 2×2), `build_mip_chain` (цепочка до 1×1); тесты: round-trip PNG и WebP
    (lossless), ошибка на мусорных байтах, мип-цепочка 8×4 → 4×2 → 2×1 → 1×1, усреднение 2×2, валидация буфера.
  - `manifest`: `parse_manifest(&str) -> Result<AnimManifest, String>` — акторы (произвольные ключи
    верхнего уровня; строковые ключи вроде `_comment`/`notes` уходят в `notes`), состояния-объекты
    (`texture`/`textures`, `fps`, `loop`, `hold_s` числом или строкой «0.24 (hit) / 0.5 (ward cast)»,
    `flip_h`, `motion`) и состояния-списки имён (наследуют текстуру актора), `height_m`, `anchor`;
    `parse_motion(&str) -> MotionSpec` разбирает человекочитаемый `motion` на параметры: `bob_m`/`bob_hz`
    («bob 0.09 m @ 9 Hz»), `scale_pulse` («1.14/0.90 -> 1.0»), `hit_flash_gain`/`decay_s`
    («1.0 + 0.22*flash, decay 0.14 s»), `squash` («(1.25, 0.22, 1.0)»), `sink_m`, `rotate_rad`/`rotate_s`;
    запятые внутри скобок не режут клаузу.
  - `anim`: `Clip` (`from_state`, `duration`, `frame_at` с циклом/зажимом последнего кадра, `texture_at`),
    `Library` (`from_manifest`, `actor`, `clip`, `summary`; состояния без текстуры — например `hit` —
    в клипы не попадают, но их `motion` остаётся в `def.states`), `Animator` (`play` не сбрасывает время
    при повторном вызове того же состояния, `tick` с зажимом на длительности нецикличного клипа,
    `finished`, `frame`, `sample` → `(текстура, кадр)`). Тесты: циклы/перенос кадров, hold и финиш,
    нецикличный многокадровый клип, поведение `play`, библиотека и `sample`.
- `kengai_assets2d` 0.1.0 — расширение (19 unit-тестов + 1 doc-тест):
  - метаданные спрайтов в состояниях манифеста: `frame_w`/`frame_h` (размер кадра сетки),
    `anchor` `[x, y]` (нормализованный якорь, `[0.5, 1.0]` = низ-центр), `hitbox` `[x, y, w, h]`,
    `events` (`[{"frame": 2, "name": "hit"}]` или `{"3": "breath"}`) → `StateDef`/`Clip`
    (`frame_size`, `anchor`, `hitbox`, `events`); `Clip::events_for_frame(frame)` и
    `Clip::events_between(prev_time, new_time)` (события, пересечённые при продвижении времени,
    с заворотом для цикличных клипов);
  - горячая перезагрузка манифеста: `hotreload::HotManifest` (`load(path)`, `reload_if_changed()`
    по хешу содержимого FNV-1a; при ошибке чтения/парсинга прежний манифест и библиотека
    сохраняются, возвращается ошибка; `manifest()`, `library()`, `path()`); тесты: перезагрузка
    при изменении файла, no-op без изменений, сохранение состояния при битом JSON, ошибки загрузки.
- **`renderer_2d` 0.4.0**: `Texture::from_rgba(width, height, rgba)` с проверкой размера буфера (для
  загрузки через `kengai_assets2d`); тест `texture_from_rgba_validates_buffers`; всего 8 тестов.
- **`hello_nightwatch` v3.6** (крейты движка: `renderer_2d` 0.4.0, `kengai_assets2d` 0.1.0,
  `kengai_audio` 0.5.0): `assets/anim_manifest.json` разбирается `kengai_assets2d` при старте, все
  тайминги и параметры движения (hero bob/hold, werewolf walk fps/bob/lunge pulse/hit flash/decay/
  squash/sink/rotate, boss pulse/hit) берутся из манифеста (`AnimTune`), ходьба оборотня идёт через
  `Animator`/`Clip` (`werewolf/walk`), спрайты персонажей декодируются `kengai_assets2d::image_io` и
  загружаются `Texture::from_rgba`. Сценарий/звук без изменений: `hits=9/9`, `ghouls_down=5/5`,
  `casts=2`, `hp=56%`, `mana=34%`, `splashes=161`, 82 события звука; в логе печатаются акторы/состояния
  и извлечённые параметры манифеста.
- Итог по тестам: **15 крейтов, 140/140 unit-тестов** (было 14/123: +16 `kengai_assets2d`, +1 `renderer_2d`);
  doc-тестов: `kengai_audio` 3, `kengai_assets2d` 1. CI проверяет `kengai_assets2d` в check и test (Linux и Windows).
- Честно: `motion`-строки разбираются эвристикой (понимаются `bob`, `scale pulse`, `*flash`/`decay`,
  `squash`, `sink`, `rotate`; `lean`, `flip_h`, `dash` и `vfx` остаются текстом/полями без исполнения);
  горячей перезагрузки манифеста и WebP-энкодера/атлас-упаковщика пока нет; `Texture::from_rgba`
  принимает только RGBA8 (декодирование — на стороне `kengai_assets2d`).

## Не выпущено (демо `hello_nightwatch` v3.5 — AI-набор анимаций: оборотни, альфа-босс, позы героя cast_v2/slash_v2/hit_v2/guard по манифесту `anim_manifest.json`)

- `demos/hello_nightwatch` v3.5 (крейты движка не менялись; `renderer_2d` 0.3.0, `kengai_audio` 0.5.0):
  - Спрайты-слоты `ghoul_*` заменены AI-оборотнями из набора `D:\NightWatch\assets\sprites\ai`
    (`werewolf_idle/walk/lunge/dead`), `boss.png` — `alpha_boss_cut.png`; герой: `hero_cast.png` ←
    `hero_cast_v2_cut.png` (электрическая рука), `hero_slash.png` ← `hero_slash_v2_cut.png` (синий клинок),
    `hero_hurt.png` ← `hero_hit_v2_cut.png`, новый `hero_guard.png` ← `hero_guard_cut.png` (два синих
    клинка, стойка в сцене босса), `hero_idle.png` пересобран из `hero_idle_cut.png` (306×760). Все
    спрайты обрезаны по альфе и ограничены по высоте (герой 760 px, оборотни/босс 560 px) и
    масштабируются по целевой высоте на экране (205 / 132 / 250 px).
  - `assets/anim_manifest.json` (2017 Б) скопирован в демо и вшит (`include_str!` + assert ключей
    `hero`/`werewolf`/`alpha_boss_cut.png`, лог размера при старте); тайминги и параметры движения
    повторяют манифест константами: герой — idle bob 0.02 м @ 2.2 Гц, hold удара 0.24 с, удар клинком
    0.30 с; оборотни — walk 2 кадра [idle, walk] на 5.9 к/с, bob 0.09 м @ 9 Гц, выпад hold 0.40 с с
    scale pulse 1.14/0.90→1.0, вспышка попадания pulse 1+0.22·flash (спад 0.14 с), смерть — squash до
    (1.25, 0.22), погружение −0.25 м и поворот 0.5 рад за 0.38 с (поворот квада `push_texture_ex` с rot);
    босс — pulse 1.14/0.90 на выпаде и 1+0.22·flash при попадании.
  - Сценарий/звук без изменений: `hits=9/9`, `ghouls_down=5/5`, `casts=2`, `hp=56%`, `mana=34%`,
    `splashes=161`, `rain_drops=140`, звук 82 события, WAV 1 862 444 Б, пик 0.734. Кадры — в отчёте
    фазы 53 (`reports\nightwatch\shot_*.png` обновляются).
  - Честно: `werewolf_dead_cut.png` — лысый оборотень без шерсти (стилистически отличается от
    остальных), после squash 0.22 он читается как тёмный «блин» с поворотом; позы героя v2 в разных
    кадрах чуть различаются лицом/пропорциями (img2img strength 0.85–0.88); `hero_run_a/b`, `hero_cast`
    v1 и `hero_guard` вне сцены босса не используются; окна/интерактива по-прежнему нет.

## Не выпущено (демо `hello_nightwatch` v3.4 — AI-пластина улицы и AI-герой из локального SDXL; спрайты масштабируются по высоте)

- `demos/hello_nightwatch` v3.4 (крейты движка не менялись; `renderer_2d` 0.3.0, `kengai_audio` 0.5.0):
  - `assets/street.png` заменён на фотореалистичную пластину ночного перекрёстка под дождём, сгенерированную
    локально (RealVisXL V5.0 Lightning через stable-diffusion.cpp Vulkan, `D:\NightWatch\tools\gen_ai.py`,
    1344×768, 7–8 шагов, ~108 с; кадрирование в 1280×720 — `prep_ai.py`): мокрый асфальт с отражениями
    фар и розовых витрин, зебры, машины, остановки, тёплые окна, дождь и виньетка.
  - `assets/hero_idle.png` — фотореалистичный герой в чёрном кожаном плаще (SDXL 768×1024, 8 шагов, ~138 с,
    вырезание фона `rembg`, обрезка по альфе, 281×760 RGBA); `panel_inventory.png` перепечён с новым героем.
  - `src/main.rs`: спрайты масштабируются по целевой высоте (`HERO_PX = 205`, `GHOUL_PX = 132`,
    `BOSS_PX = 250`), поэтому AI-спрайты любого разрешения встают в сцену без подгонки констант.
  - Остальные спрайты (каст/удар/урон, гули, босс) и интерьер/босс-пластина — пока Blender-рендеры
    предыдущих фаз; звук — v3.3 (82 события, `delay`/`reverb`). Сценарий без изменений.
  - Честно: AI-пластина и герой — растровые PNG, сгенерированные офлайн (в репозитории лежат готовые файлы,
    модель в репо не входит); смешение фотореалистичной пластины с оставшимися черновыми 3D-спрайтами
    заметно, следующие шаги — AI-спрайты поз/врагов/босса и AI-интерьер через img2img.

## Не выпущено (kengai_audio 0.5.0 — эхо `delay` и реверберация `reverb`; звук `hello_nightwatch` v3.3)

- `crates/audio` 0.5.0 (`kengai_audio`, 28 unit-тестов, было 24; +3 doc-теста; 14 крейтов — 123/123 теста):
  - Новый модуль `effects`:
    - `delay(clip, delay_secs, feedback, mix)` — стерео-эхо с обратной связью: 4 повтора с шагом
      `round(delay_secs·sr)` (правый канал дополнительно задержан на `sr/3000` кадров — лёгкое
      расширение), wet `w[n] = x[n−d] + feedback·w[n−d]`, выход `dry·(1−mix) + wet·mix`, длина
      `clip.frames + 4·delay_frames`; клампы задержки 0..2 с, feedback 0..0.95, mix 0..1, нечисловые
      аргументы → 0.25 / 0.4 / 0.5.
    - `reverb(clip, room_size, damping, mix, tail_secs)` — комнатный ревербератор Шрёдера: 4 параллельных
      комб-фильтра (длины Freeverb 1116/1188/1277/1356 при 44.1 кГц, масштаб по `sr`, правый канал +23
      отсчёта,反馈 `0.70 + 0.28·room_size`, затухание в петле `damping·0.6`) → 2 последовательных
      all-pass (556/441, +23 справа); выход `dry·(1−mix) + wet·mix`, длина `clip.frames + round(tail_secs·sr)`;
      клампы room 0.1..1, damping 0..1, mix 0..1, tail 0..4 с, нечисловые аргументы → 0.6 / 0.4 / 0.3 / 0.6.
    - Оба эффекта детерминированы, нечисловые отсчёты не пропускают (сброс в 0 / dry).
  - Тесты `effects::tests` (4): `delay` на импульсе даёт точные эхо 1.0 / 0.5 / 0.25 / 0.125 на кратностях
    задержки (шаг 2400 кадров + 16 чётных), тишина между ними, feedback 0 — одно эхо, детерминизм;
    `delay` с mix = 0 бит-в-бит равен dry, хвост тихий; `reverb` — хвост затухает по окнам (e1 > e2 > e3),
    больше комната → больше энергии хвоста, сильнее damping → темнее хвост, mix = 0 — dry без хвоста,
    каналы различаются, детерминизм; клампы (NaN/∞/отрицательные/огромные) для обоих эффектов и
    `tail_secs = 0`. Doc-тест `delay` + `reverb` на синусе.
  - Крейт синхронизирован в `game/crates/audio` NEPTUNE (standalone 0.5.0), правки обратно совместимы
    (новые экспорты `delay`, `reverb`).
- `demos/hello_nightwatch` звук v3.3 (82 события, 9,7 с, WAV 1 862 444 Б, пик 0,734 = −2,7 dBFS,
  RMS 0,1194 = −18,5 dBFS; у референса −18,4 / −2,4): гром `reverb(0.78, 0.45, mix 0.45, tail 1.4 с)`,
  «White Lash» — `delay(0.09 с, fb 0.35, mix 0.35)` + `reverb(0.6, 0.3, 0.35, 0.5)`, «Chain Storm» —
  `delay(0.11, 0.35, 0.3)` + `reverb(0.82, 0.3, 0.4, 0.8)`, аккорд добычи — каждый тон через
  `reverb(0.7, 0.3, 0.5, 0.9)`, рык/удар/рёв босса — `reverb(0.75–0.85, 0.35–0.45, 0.4–0.45, 0.7–1.0)`;
  в конце файла добавлен фейд-аут 0,15 с, чтобы хвосты не щёлкали. Спектр почти не изменился:
  суб/бас 52,2 %, низкие средние 25,2 %, середина 13,0 %, присутствие 9,0 %, воздух 0,5 % — реверб/
  эхо дают глубину и хвосты, а не перераспределение спектра.
- Документы движка: COOKBOOK **рецепт 19** «Эхо и реверберация (`delay`/`reverb`)», README (kengai_audio
  0.5.0, 28 тестов), ROADMAP.

## Не выпущено (kengai_audio 0.4.0 — биквад-фильтры `filter`: ФНЧ/ФВЧ/полосовой; `hello_nightwatch` звук 9,7 с пересобран на фильтрах)

- `crates/audio` 0.4.0 (`kengai_audio`, 24 unit-теста, было 20; +1 doc-тест; 14 крейтов — 119/119 тестов):
  - Новый модуль `filter`: `FilterKind::{LowPass, HighPass, BandPass}`, `Biquad` (RBJ cookbook, direct
    form II transposed, `f32` на канал; `new(kind, cutoff_hz, q, sample_rate)` с клампами частоты
    `10 .. 0.45·sr`, `q` `0.1..10`, нечисловые аргументы → безопасные значения по умолчанию;
    `process(x)` — нечисловой вход = тишина, нечисловой выход сбрасывает состояние; `reset()`),
    `apply_filter(clip, kind, cutoff_hz, q)`, `lowpass(clip, cutoff_hz)` (Баттерворт, `q = 0.7071`),
    `highpass(clip, cutoff_hz)`, `bandpass(clip, center_hz, q)` (постоянная полоса, пик 0 дБ).
    Длина, частота дискретизации и каналы клипа сохраняются, к имени добавляется суффикс `-lp/-hp/-bp@частота`.
  - Тесты `filter::tests` (4): ФНЧ 600 Гц пропускает 120 Гц (±6 %) и давит 9 кГц более чем на 35 дБ
    (и детерминирован); ФВЧ 2 кГц убирает DC (< 1e-3), режет 100 Гц и пропускает 6 кГц (±8 %); полосовой
    1 кГц / Q 2 держит центр (0.8..1.25 от входа) и давит 80 Гц и 9 кГц (> 12×); клампы (0, −500, NaN,
    1e9, Q 0/−3, ∞) не дают нечисловых отсчётов, `reset()` возвращает исходное состояние. Doc-тест
    `lowpass` на `AudioClip::noise`.
  - Крейт синхронизирован в `game/crates/audio` NEPTUNE (standalone 0.4.0); игра пересобрана — правки
    обратно совместимы (новые экспорты `apply_filter, bandpass, highpass, lowpass, Biquad, FilterKind`).
- `demos/hello_nightwatch` звук v3.2 (82 события, 9,7 с, WAV 1 862 444 Б, пик 0,724 (−2,8 dBFS),
  RMS 0,1206 = −18,4 dBFS — как у референса): шумовые слои прогнаны через фильтры — ливень
  `lowpass(…, 3.2 кГц)` + `bandpass(…, 1.05 кГц, 0.7)` (шорох капель), низкий гул `lowpass(…, 140 Гц)`,
  гром `lowpass(…, 650 Гц)`, рыки `lowpass(Saw, 900 Гц)`, зал и босс `lowpass(…, 480..500 Гц)`, удары и рёв
  `lowpass(…, 1.1–1.6 кГц)`; добавлены общая низко-средняя подложка E-moll (82.4…587.3 Гц) и полосовой
  «городской/комнатный» шум 720 Гц через все три сцены. Спектр против референса: суб/бас 52,0 % (реф
  55,1 %), низкие средние 25,0 % (12,6 %), середина 13,4 % (22,1 %), присутствие 9,0 % (5,5 %), воздух
  0,5 % (3,5 %), RMS −18,4 dBFS (реф −18,4), пик −2,8 dBFS (реф −2,4). Честно: середина всё ещё уже
  референса, низкие средние шире; слух не проводился.
- Документы движка: COOKBOOK **рецепт 18** «Фильтры kengai_audio: lowpass/highpass/bandpass», README
  (kengai_audio 0.4.0, 24 теста), ROADMAP.

## Не выпущено (renderer_2d 0.3.0 — HDR-таргет, bloom и ACES-тонмаппинг; hello_nightwatch включает пост)

- `crates/renderer_2d` 0.3.0 (7 unit-тестов, было 6):
  - Сцена теперь рисуется в **полуплавающий HDR-таргет `Rgba16Float`** (`2D-сцена` больше не клиппится в
    8 бит): аддитивные аура/молнии/дождь/искры накапливаются без насыщения, пайплайны
    `r2d_sprite_pipeline` и `r2d_additive_pipeline` нацелены на `Rgba16Float`.
  - `PostSettings { enabled, threshold, intensity, exposure }` (Default: выключено, 0.75 / 0.9 / 1.0;
    `PostSettings::bloom()`, `sanitized()` — клампы 0..8 / 0..4 / 0.05..8 и замена NaN/∞ на дефолты) —
    новое поле `Config2D.post`.
  - Пост-цепочка при `enabled` (шейдер `post.wgsl`, `r2d_post_layout` с (uniform, tex_a, tex_b, sampler),
    кольцо из 6 юниформ-слотов с шагом 256 байт — требование выравнивания wgpu): 1) bright-pass
    `max(c − threshold, 0)` с мягкой нормировкой `br / (1 + max(br))` в half-res `bloom_a`;
    2) 4 разделимых гауссовых прохода (5-точечный свёрнутый = 9 эффективных отсчётов, шаг 1× и 2×) между
    `bloom_b`/`bloom_a`; 3) composite `scene + bloom * intensity`, `* exposure`, ACES-фит Нарковича
    `x(2.51x+0.03)/(x(2.43x+0.59)+0.14)`, кламп 0..1 → `ldr` (Rgba8Unorm, виртуальное разрешение) →
    прежний блит с letterbox. При `enabled = false` путь прежний (сцена → блит), только исходный
    таргет стал HDR.
  - `pub fn aces_tonemap(x)` — CPU-эквивалент используемого тонмаппинга (для тестов и оффлайн-превью).
  - Тест `post_settings_and_aces_tonemap`: дефолты и `bloom()`, `Config2D::default().post.enabled == false`,
    санитизация (клампы, NaN/∞), ACES: 0 → 0, отрицательное/NaN → 0, 100 → 1, монотонность на 1..199
    шагах, `aces(0.18)` в 0.1..0.5, `aces(2.0)` > 0.8.
  - Все три демо обновлены под новое поле `Config2D.post`: `hello_2d` (2 места) и `hello_platformer` —
    `PostSettings::default()` (выключено, пиксель-арт не меняется), `hello_nightwatch` — включённый
    bloom `{ enabled: true, threshold: 0.68, intensity: 0.95, exposure: 1.12 }` (мягкое свечение фар,
    окон, рекламных панелей, ауры, молний, луча добычи и HUD; кадры v3.1 — `reports/nightwatch/`).
  - Итог: 14 крейтов, **115/115 тестов** (было 114). Проверено запуском на GPU (Vulkan, RTX 1660 SUPER):
    валидация wgpu проходит, кадры `hello_nightwatch` с постом отрендерены (10 ключевых + финальный).
  - Честно: bloom — приближение (bright-pass + размытие половины разрешения), без физически точного
    энергосохранения; тонмаппинг ACES применяется без линейно→sRGB преобразования (цвета сцены
    трактуются как уже линейные, поэтому `exposure` > 1 в демо); при `PostSettings` меняются публичные
    поля `Config2D` (структурные литералы без `..Default::default()` нужно обновить, как сделано в
    трёх демо); `PostSettings` намеренно не влияет на HUD-слой отдельно — тонмаппится весь кадр.

## Не выпущено (hello_nightwatch v3 — три сцены как в референсе: улица → интерьер с лутом и инвентарём → босс; 10 ключевых кадров, звук 9,7 с)

- `demos/hello_nightwatch` v3 (крейты движка не менялись; `renderer_2d` 0.2.0, 14 крейтов, 114/114 тестов):
  - Сценарий расширен с 5,7 до 9,6 с и повторяет структуру референса: **улица** (0–5,7 с, бой с
    гулями — как в v2), жёсткий стык на 5,7 с → **интерьер** (5,7–7,2 с: оранжевый луч добычи растёт и
    мерцает, подпись «Inquisition Blade», искры, лежащий клинок; справа выезжает панель
    «MAGICAL ANOMALY» с рендером героя, слотами экипировки, вкладками INVENTORY/STASH, сеткой 7×3 и
    золотом), стык на 7,2 с → **босс** (7,2–9,6 с: «ALPHA GHOUL» выходит из глубины зала, дышит,
    в 8,2 с бьёт по полу — три расходящихся аддитивных кольца ударной волны, пыль, 12 искр, вспышка
    экрана, тряска, герой получает урон 82 % → 56 % и меняет позу на «урон»; в 9,05 с ревёт —
    красная аддитивная подсветка силуэта и тряска; сверху полоса HP босса с именем).
  - Арт: `blender/blender_interior.py` + `post_interior.py` — тёмный интерьер (плитка с мокрым блеском,
    стена с дверью, плакатами, красными неоновыми рунами и красной подсветкой, скамьи, урна, куча
    битой плитки, потолочные полосы; Cycles/OptiX 1280×720, 72 spp, ~6 с) → `assets/interior.png`
    (1,27 МБ); `blender/blender_chars.py` дополнен позами: герой `hero_slash` 323×342 и
    `hero_hurt` 251×397, гуль `ghoul_c` 265×371 (третий кадр шага) и `ghoul_attack` 321×350 (замах
    с поднятыми когтями); всего 11 спрайтов (80 spp, ~18 с). PIL: `gen_ui_v3.py` — `label_loot.png`,
    `boss_name.png`, `panel_inventory.png` 410×546 (с вставленным `hero_idle.png`).
  - `src/main.rs`: три сцены (`scene 0/1/2` по жёстким стыкам), гули ходят 3-кадровым циклом A/B/C и
    замахиваются перед выпадом, герой в улице меняет позы (стойка/каст/удар/урон), в интерьере —
    стойка и луч добычи, у босса — урон от удара; 10 ключевых кадров (`shot_0_approach` …
    `shot_9_slam`, `SHOT_COUNT = 10`); офлайн-звук расширен до 9,7 с: к прежним 45 событиям улицы
    добавлены стык-«свист», тон зала, слайд панели, аккорд добычи (880/1318.5/1760 Гц), рык и шаги
    босса, удар с обвалом, рев — всего 73 события, WAV 1 862 444 Б; сценарий: `hits=9/9`,
    `ghouls_down=5/5`, `casts=2`, `hp=56%`, `mana=34%`, `splashes=161`, `slam_done`, `roar_done`.
  - Честно: арт по-прежнему черновой 3D (простые формы, процедурные материалы); интерьер светлее и
    проще референса, у босса нет анимации шагов (только масштаб/сдвиг/вспышка), инвентарь — картинка
    без взаимодействия; звук синтезирован и не прослушивался.

## Не выпущено (renderer_2d 0.2.0 — поворот квадов и аддитивный блендинг; `hello_nightwatch` v2 на Blender-ассетах)

- `crates/renderer_2d` 0.2.0 (6 unit-тестов, было 5; примеры `hello_2d`/`hello_platformer` не менялись):
  - `Quad` получил поля `rot: f32` (поворот вокруг центра `dst`, радианы, по часовой на экране; нечисловое → 0)
    и `additive: bool`. Углы поворачиваются на CPU в `build_vertices` (жёсткое движение: центр и длины
    сторон сохраняются); порядок — `(z, additive, tex)`, аддитивные и альфа-квады не смешиваются в одном
    батче (`VertexBatch.additive`).
  - Новые методы `DrawList`: `push_raw_ex(tex, uv, dst, color, parallax, z, rot, additive)`,
    `push_raw_rot`, `push_raw_add`, `push_texture_ex`, `push_atlas_tile_ex`; прежние `push_*` равносильны
    `rot = 0, additive = false`.
  - В `Renderer2D` второй конвейер `r2d_additive_pipeline`: `color = SrcAlpha + One`, `alpha = Zero + One`
    (результат `dst.rgb + src.rgb * src.a`, альфа виртуального кадра сохраняется); в проходе конвейер
    переключается при смене флага батча.
  - Тест `rotated_and_additive_quads`: поворот квадрата 10×10 на +90° даёт углы (10,0)/(10,10)/(0,10)/(0,0),
    произвольный поворот (0.7 рад) сохраняет центр (15,12) и стороны 20/10, аддитивные квады уходят в
    отдельный батч с флагом.
- `demos/hello_nightwatch` v2 (арт-цель «ночные дозоры»; референс разобран в NEPTUNE `reports/PHASE43_REFERENCE.md`):
  - `blender/blender_street.py` + `blender/post_street.py`: ночной перекрёсток в Blender 5.3
    (Cycles/OptiX, 1280×720, 72 spp, ~46 с) — мокрый асфальт с процедурной шероховатостью и отражениями
    фар/фонарей/окон, зебры, разметка, здания с тёплыми окнами и витринами, две остановки с неоновыми
    рекламными панелями, 6 машин (фары-споты, стопы), 8 фонарей, светофоры, знаки, люки, листва; грейд —
    bloom, холодный сине-серый тон, дымка, запечённый дождь, виньетка, зерно (`assets/street.png` 1,31 МБ).
  - `blender/blender_chars.py`: спрайты с прозрачным фоном (RGBA 512×512, 80 spp, ~12 с) — герой
    (стойка/каст: длинный плащ с синей окантовкой, светящийся клинок), гуль (шаг A/B, выпад, павший),
    босс-зверь; обрезаны по альфа-границе: `hero_idle.png` 253×418, `hero_cast.png` 177×384,
    `ghoul_a.png` 321×327, `ghoul_b.png` 265×371, `ghoul_lunge.png` 381×273, `ghoul_dead.png` 332×211,
    `boss.png` 310×403; `blender/README.md` — как пересобрать.
  - `src/main.rs`: персонажи — `push_texture_ex` (герой 0.50, гули 0.36 от исходника; вспышка попадания —
    аддитивный повтор спрайта); аудио/сценарий/тайминги без изменений (`hits=9/9`, `ghouls_down=5/5`,
    `casts=2`, `hp=82%`, `mana=34%`, `splashes=161`, `rain_drops=140`, звук 45 событий RMS −18,2 dBFS).
    Аддитивными стали аура, разряды вокруг героя (с поворотом), цепные молнии, хлыст (вращающиеся на
    2.4–3.2 рад дуги), полумесяц клинка (поворот −0.9…+1.0), вспышки попаданий, искры, вспышка экрана,
    140 струй дождя и всплески; добавлены пульсирующие блики на рекламных панелях, фонарях и фарах
    пластины, красный ореол головы гулей и кровавая лужа под павшим.
  - Честно: арт — учебный/черновой 3D (простые формы, процедурные материалы), до фотореализма референса
    далеко; это шаг от плоских спрайтов PIL к настоящему свету, отражениям и 3D-персонажам. Движок
    по-прежнему не даёт 3D-среза на `renderer_gpu` под эту сцену — он в планах.

## Не выпущено (фаза 42 движка — демо `hello_nightwatch`: срез «ночных дозоров»)

- `demos/hello_nightwatch` (новый член workspace, собирается в CI на Linux и Windows вместе с
  `hello_platformer`): скриптованный срез ночного патруля по референсу заказчика (4-секундный ролик
  изометрической ARPG: мокрый ночной перекрёсток, герой в плаще с синей электрической аурой,
  серые гули с красными глазами, цепные молнии, HUD со сферами и панелью умений).
  - Сцена: 5,7 с при фиксированных 60 Гц, без окна; офлайн-рендер 1280×720 (`renderer_2d`, Linear,
    1:1). Пластина улицы 1280×720 запечена `gen_assets.py` (мокрый асфальт, зебры, разметка, тени
    зданий с тёплыми окнами, две остановки с неоновыми рекламными панелями, 4 машины с бликами фар
    и мокрыми дорожками отражений, фонари, светофор, люки, листья, виньетка, зерно).
  - Атлас `fx.png` 4×4 из 256×256 (16 ячеек): мягкое свечение, электрическое кольцо ауры, струя
    дождя, искра, круг всплеска, вертикальная молния, герой (стойка/каст), гуль (шаг A/B, выпад,
    павший), красный всплеск удара, электрический хлыст, полумесяц клинка, синяя вспышка каста.
  - Динамика: 140 анимированных струй дождя, детерминированные всплески на земле и круги на лужах,
    аура с пульсацией и мерцающими разрядами, 5 гулей с подходом, выпадом, отбрасыванием, полосами
    здоровья (красные, как в референсе), вспышкой при попадании и падением; «White Lash» (1,95 с,
    цепь по 4 гулям), «Chain Storm» (4,30 с, по 3 гулям), удар клинком (3,25 с, 2 гуля), урон герою
    (1,20 с, HP 82 %), расход и реген маны, тряска камеры, вспышки экрана, покадровые искры.
  - HUD (`hud.png` + `hud_fill.png`): портрет с именем и полосой HP, красная и синяя сферы с
    «жидкостью» (заполнение снизу, обрезка по уровню, блики стекла), панель из 6 слотов с
    клавишами Q W E R 1 2, малые круги баффов, миникарта «NIGHT DISTRICT», виньетка; полосы каста
    `cast_white_lash.png` / `cast_chain_storm.png` с подписью и рамкой (заполнение рисуется под рамкой).
  - Звук (`HELLO_NIGHTWATCH_AUDIO=<file.wav>`): 6,0 с стерео 48 кГц через `kengai_audio`
    (`AudioMixer::render` офлайн, 45 событий из `tone`/`noise_burst`): ливень (ВЧ-шум) + низкий гул
    + суб-дрон E-moll, дальний гром, рык гулей, укус, заряд каста, разряд «White Lash» с четырьмя
    попаданиями, взмах клинка и два разреза, «Chain Storm» с тремя добивающими разрядами, колокол.
    В демо напечатаны события, байты, пик и RMS (`peak 0.792`, `rms 0.1301` — близко к референсу
    `-18.4 dBFS`).
  - Проверка сценария: `hits=9/9`, `ghouls_down=5/5`, `casts=2`, `hp=82%`, `mana=34%`,
    `splashes=161`, `rain_drops=140`; 6 ключевых кадров по `HELLO_NIGHTWATCH_SHOTS`; при провале
    скрипта — код возврата 2.
  - Честно: это **2D-прототип** (плоские спрайты и запечённая пластина), а не целевая 3D-картинка
    референса; в крейтах движка под референс уже есть 3D-рендер (точечные источники, SSAO, SSR,
    вода/материал 16, частицы, декали, скиннинг, ткань), но среза на них и физики/ИИ боя в этом
    демо нет; звук синтезирован без реверберации/фильтров и не прослушивался.

## Не выпущено (фаза 41 — `kengai_runtime`: фиксированный шаг, action-ввод, конфиг окна)

- `crates/runtime` (`kengai_runtime`, новый крейт, 15 unit-тестов + 3 doc-теста, без зависимостей):
  runtime-логика, не требующая окна/GPU (окно, поверхность и опрос устройств остаются за фронтендом).
  - `time::FixedStep`: `from_hz(hz)` (кламп 1..=1000 Гц), `from_step(sec)` (невалидное → 1/60),
    `with_limits(max_frame, max_steps)` (по умолчанию 0.25 с / 8 шагов), `advance(frame_dt) -> u32`
    (отрицательный/NaN dt → 0; кламп по `max_frame`; `steps = floor(acc/step + 1e-4)` — эпсилон
    против f32-округления на точных границах; лишние шаги сверх `max_steps` отбрасываются в
    `dropped_ticks`, остаток обнуляется), `alpha()` (доля для интерполяции рендера), `accumulator()`,
    `time()` (`ticks·step + acc`), `tick_count()`, `dropped_ticks()`, `last_steps()`, `step_seconds()`,
    `hz()`, `max_frame()`, `max_steps()`, `run(frame_dt, |dt, tick|)` (индексы тиков продолжаются
    между вызовами), `reset()` (аккумулятор и alpha), `reset_all()` (+ счётчики).
  - `input`: `RawInput` (клавиши 256, кнопки мыши 8, кнопки геймпада 32, оси 8; `set_*` игнорируют
    выход за диапазон, оси клампятся в −1..1, NaN → 0; `clear`); `InputCode::{Key(u16), Mouse(u8),
    PadButton(u8), PadAxis(u8)}`; `Binding { code, scale, deadzone }` (`key`, `mouse`, `pad_button`,
    `pad_axis(axis, positive)`, `with_scale`, `with_deadzone`; `value()` — цифровые 0/1, ось после
    мёртвой зоны `(|v|−dz)/(1−dz)·sign(v)·scale`, по умолчанию dz = 0.2; `conflicts_with` — один код
    и (цифровой или тот же знак оси), поэтому `pad_axis(0, false)` и `pad_axis(0, true)` не
    конфликтуют); `InputMap` (`define` с заменой и дедупликацией, `bind` с ошибкой при конфликте,
    `rebind(action, slot, binding)` — заменяет бинд, снимает конфликтующий у другого действия и
    возвращает его имя, `unbind`, `clear_action`, `find_conflict`, `bindings`, `contains`,
    `action_names`, `len`, `evaluate` — сумма значений биндов с клампом −1..1); `ActionInput`
    (`update(&raw)` считает значения и фронты `pressed`/`held`/`released` по порогу 0.5, `value`,
    `held`, `pressed`, `released`, `axis(negative, positive)`, `map`/`map_mut`, `clear`; состояние
    подстраивается после ребиндинга и добавления действий).
  - `config`: `WindowMode::{Windowed, BorderlessFullscreen, ExclusiveFullscreen}` (`is_fullscreen`,
    `as_str`); `RuntimeConfig { title, width, height, mode, vsync, fixed_hz, max_frame, max_steps }`
    (`validate` — заголовок, размеры 1..=16384, частота 1..=1000, `max_frame` (0, 10], `max_steps`
    1..=64; `fixed_step()`, `toggle_fullscreen()`, `parse_flag`/`apply_args`: `--windowed`,
    `--fullscreen`, `--exclusive`, `--vsync`, `--no-vsync`, `--width=N`, `--height=N`, `--hz=N`);
    `Runtime` — фасад (`new`/`new_checked`, `config`/`set_config` с пересборкой тайминга при смене
    `fixed_hz`/`max_frame`/`max_steps`, `time`, `input`/`input_mut`/`input_map_mut`, `frame`, `alpha`,
    `sim_time`, `begin_frame(dt, raw) -> steps`, `for_each_step(dt, raw, |input, step_dt, tick|)`,
    `pause_reset`).
  - Тесты (15): `steady_frames_produce_exact_tick_count`,
    `variable_deltas_accumulate_and_alpha_interpolates`, `long_hitch_is_clamped_and_drops_backlog`,
    `run_callback_indices_and_reset`, `raw_input_stores_and_sanitises`,
    `binding_values_deadzone_and_scales`, `map_evaluates_actions_and_clamps`,
    `action_input_reports_edges_and_axis`, `bind_rebind_conflict_and_unbind`,
    `rebinding_while_running_resizes_state`, `default_config_is_valid_and_builds_fixed_step`,
    `validation_rejects_bad_fields`, `flags_apply_in_order_and_ignore_unknown`,
    `runtime_facade_steps_input_and_time`, `runtime_checked_config_and_set_config`; + doc-тесты
    времени, ввода и фасада. Все 14 логических крейтов — **113/113**.
- CI: `-p kengai_runtime` добавлен в `cargo check` и `cargo test` (Ubuntu + Windows).
- Документация движка: README (крейт `runtime`, интеграция фазы 41, счётчики 113), `docs/README.md`,
  `docs/ARCHITECTURE.md` (раздел «Runtime (`kengai_runtime`)», карта крейтов, ограничения),
  `docs/COOKBOOK.md` (рецепт 15 «Runtime: фиксированный шаг и action-ввод»), `docs/ROADMAP.md`
  (runtime-логика — сделано; остаток: окно/поверхность winit в крейтах, адаптер ввода NEPTUNE,
  интеграция в цикл игры, ремап в UI), `GETTING_STARTED`/`CONTRIBUTING` (15 тестов, 113 всего),
  `docs/CHANGELOG.md`.

## 41de62e — фаза 40: синтез SFX `kengai_audio::synth`, звук в NEPTUNE

- `crates/audio` (`kengai_audio` 0.3.0, +3 unit-теста → 20/20, без новых зависимостей): модуль
  `synth` — процедурные звуковые эффекты без ассетов.
  - `Wave::{Sine, Square, Triangle, Saw}` + `Wave::sample(phase)` (phase 0..1; квадрат ±1,
    треугольник 0..1..0..−1, пила −1..1).
  - `tone(freq_start, freq_end, seconds, sample_rate, amplitude, decay, wave) -> AudioClip` —
    свип частоты (экспоненциальный, пока обе частоты > 0 и в пределах 1e6 отношения, иначе
    линейный), амплитуда `amplitude * exp(-decay * t)` (`decay >= 0`), линейный фейд ≤ 2.5 мс по
    краям (первый сэмпл ровно ноль, хвост гаснет), одинаковые L/R, стерео, детерминизм.
  - `noise_burst(seconds, sample_rate, amplitude, decay, seed, lowpass) -> AudioClip` — два
    независимых xorshift-генератора (стереоширина), однополюсный ФНЧ `y += k·(x − y)` с
    `lowpass` 0.001..1 (малые значения — тёмный рокот, 1.0 — белый шум), то же затухание и фейд,
    детерминизм по `seed`.
  - Крайние случаи: `seconds <= 0`/NaN → пустой клип; NaN-частота/амплитуда/затухание/ФНЧ
    заменяются безопасными значениями; амплитуда ограничена ±1; длительность ≤ 60 с × 192 кГц;
    результат всегда конечный (нет NaN/inf).
  - Тесты (3): `tone_is_deterministic_bounded_and_decays` (детерминизм, границы, фейды, спад
    огибающей head > 5·tail, число пересечений нуля у свипа 880→220 Гц за 0.2 с, все формы волны,
    `Wave::sample`), `noise_burst_is_deterministic_bounded_and_filtered` (детерминизм по seed,
    различие seed, стереоширина, спад, ФНЧ сглаживает соседние сэмплы, энергия падает),
    `synth_edge_cases_stay_safe` (нулевые/отрицательные/NaN аргументы, нулевая амплитуда,
    независимость длительности от частоты дискретизации, отрицательный decay → 0, WAV roundtrip
    синтезированного клипа). Все 13 логических крейтов — 98/98.
- Документация движка: README (крейт 0.3.0, `synth`, интеграция фазы 40), `docs/ARCHITECTURE.md`
  (раздел «Синтез SFX» в «Аудио», карта крейтов), `docs/COOKBOOK.md` (рецепт 14: `tone`/
  `noise_burst` на шине Sfx), `docs/ROADMAP.md` (аудио: синтез SFX — сделано; остаток: OGG/MP3,
  не-Windows бэкенды, стриминг, слоистая музыка, эффекты обработки, громкость озвучки, эмбиент),
  `GETTING_STARTED`/`CONTRIBUTING` (20 тестов, 98 всего), `docs/CHANGELOG.md`.
- NEPTUNE (подробности — в отчёте NEPTUNE): SFX-банк `game/src/sfx.rs` (крейты `kengai_audio::
  synth`, 7 видов / 11 слоёв на шине Sfx, кулдаун на вид), триггеры в `tick_game` (выстрел,
  попадание, уничтожение дрона, взрыв машины, урон, удар на скутере, награда) и UI-блип при
  переключении радио/настроек; громкость радио и эффектов в настройках смартфона (строки 2–3,
  шаг 25 %, `SaveData.radio_vol/sfx_vol` с `serde(default)` 1.0/0.75), `--audiotest` 196/0
  (реальный вывод + радио + SFX-банк + громкости), новый `--settingstest` 30/0 (строки, шаги,
  шины, сохранение, старые сейвы).

## ee9be68 — фаза 39: вывод звука waveOut, радио NEPTUNE на микшере

- `crates/audio` (`kengai_audio` 0.2.0, +3 unit-теста → 17/17, без новых зависимостей): модуль
  `output` — вывод на звуковое устройство.
  - `backend_name()` (`"waveOut"` на Windows, `"null"` иначе), `device_count()` →
    `waveOutGetNumDevs` (0 на других ОС), `pcm16_from_f32(&[f32], &mut [i16]) -> usize`
    (clamp −1..1, NaN → 0, округление).
  - `open_output(Arc<Mutex<AudioMixer>>, sample_rate) -> Result<AudioOutput, String>` — проверяет
    частоту (совпадает с `mixer.sample_rate`), наличие устройств, запускает поток
    `kengai-audio-out`: Windows `winmm` waveOut, 16-бит стерео PCM, `WAVE_MAPPER`, `CALLBACK_NULL`;
    до `BUFFER_COUNT = 3` буферов по `BUFFER_FRAMES = 1024` стерео-кадра в очереди, освободившиеся
    (`WHDR_DONE`) добираются опросом раз в 3 мс; блок рендерится из микшера без удержания мьютекса
    во время FFI; при остановке `waveOutReset` + `waveOutUnprepareHeader` (до 50 попыток при
    `WAVERR_STILLPLAYING`) + `waveOutClose`. Ошибки открытия (`waveOutOpen`, нет устройств, занято)
    возвращаются из `open_output` сразу; потеря устройства — в `last_error()`.
  - `AudioOutput`: `is_running()`, `sample_rate()`, `frames_written()`, `buffers_written()`,
    `last_error()`, `stop()` (и `Drop`), `Debug`. На других ОС — заглушка: `backend_name() == "null"`,
    `device_count() == 0`, `open_output` возвращает ошибку, код собирается и тестируется.
  - Тесты: `pcm16_conversion_scales_and_clamps`, `open_output_validates_arguments` (нулевая частота
    и несовпадение частот отклоняются; при наличии устройства поток отдаёт буферы и чисто
    останавливается, без устройства — понятная ошибка), `backend_probe_is_consistent`; + doc-тест
    модуля (компилируется всегда, `no_run`). Все 13 логических крейтов — 95/95.
- Документация движка: README (крейт `kengai_audio` 0.2.0, вывод waveOut, интеграция фазы 39),
  `docs/ARCHITECTURE.md` (архитектура `output` в разделе «Аудио», карта крейтов, ограничения),
  `docs/COOKBOOK.md` (рецепт 14: `open_output`/`AudioOutput`/`stop`, ограничения), `docs/ROADMAP.md`
  (аудио: вывод waveOut в Windows — сделано; остаток: не-Windows бэкенды, OGG/MP3, стриминг,
  слоистая музыка, эффекты), `GETTING_STARTED`/`CONTRIBUTING` (17 тестов, 95 всего),
  `docs/CHANGELOG.md`.
- NEPTUNE (описано в игре; итоги фазы — в отчёте NEPTUNE): радио переведено с winmm `PlaySoundW`
  и временных WAV в `%TEMP%` на `kengai_audio` + `open_output` (микшер 44.1 кГц, музыка 0.55,
  шина `Voice` с sidechain 0.6, attack 0.08, hold 0.10, release 0.45): 16 встроенных лупов
  декодируются из памяти, смена станции — `crossfade_music` 0.35 с, выключение — фейд-аут 0.35 с,
  реплика NPC/озвучка TTS вызывают `Radio::duck_for(длительность + 0.15 с)` (тихий триггер на шине
  `Voice`), и радио играет приглушённо (40 %), не останавливаясь и не теряя позицию; сам MP3-голос
  NPC по-прежнему идёт через winmm `PlaySoundW` (свой поток, играет поверх приглушённого радио).
  `--audiotest` расширен до 156 проверок: реальный waveOut-поток (устройства, ≥ 8 буферов,
  `last_error == None`, чистый `stop`, микшер пригоден после остановки), `pcm16_from_f32`, сценарий
  `Radio` (выбор станции → кадры в устройстве, переключение, `duck_for` → музыка дакается < 0.55
  при включённом радио, выкл/вкл, восстановление дакинга > 0.95, shutdown закрывает поток и
  повторное открытие работает).

## aace567 — фаза 38: kengai_audio и `--audiotest` в NEPTUNE

- `crates/audio` (`kengai_audio`, новый крейт, 14 unit-тестов, без единой зависимости): аудио
  офлайн-рендером в стерео-буфер `f32` (вывод на устройство — на стороне хоста).
  - `AudioClip { name, sample_rate, frames, samples }`: `from_wav_bytes`/`from_wav_file` —
    RIFF/WAVE PCM 8/16/24/32-бит, IEEE float 32/64-бит, `WAVE_FORMAT_EXTENSIBLE` (сабформат
    PCM), пропуск неизвестных чанков с выравниванием по слову, ошибки на обрезанных/неполных
    файлах; моно дублируется в оба канала; `to_wav_pcm16`, `from_stereo`, `sine`, `noise`
    (xorshift), `duration`.
  - `AudioMixer::new(sample_rate)`: до `MAX_VOICES = 64` голосов (старейший вытесняется),
    `PlayParams { bus, volume, pan, speed, looping, fade_in, start_at }` (`sfx`/`music`/`voice`,
    `with_looping`/`with_speed`/`with_start`), независимые частоты клипов (линейный ресемплинг),
    equal-power pan, фейды in/out, `stop_voice(id, fade_out)`, `stop_bus`, `clear`, `play`/
    `play_sfx`/`play_music`/`play_voice`; `VoiceId`, `active_voices`/`active_bus_voices`.
  - Шины `Bus::{Master, Music, Sfx, Voice}` (`set_bus_volume`/`set_bus_muted`); `crossfade_music`
    (старая музыка гаснет, новая входит за то же время; `None` — только погасить); пауза
    (`set_paused` — тишина, позиции не двигаются, после снятия рендер продолжается бит-в-бит);
    sidechain-дакинг `SidechainConfig { source, target, amount, attack, release, hold }`
    (`set_sidechain`, `duck_level`): пока на шине-источнике есть голос, целевая шина умножается
    на `1 - amount` с линейной атакой, удержанием и релизом.
  - Позиционные хелперы: `distance_gain(distance, ref_distance, max_distance, rolloff)`,
    `pan_from_dir(source_rel, listener_right)`, `spatial_params(source, listener, listener_right,
    ref, max, rolloff, bus) -> PlayParams`, `db_to_linear`.
  - `render(&mut [f32], frames)` — детерминированный микс `frames` стерео-кадров `[L, R]` в
    начало буфера, clamp −1..1; пауза даёт тишину.
  - Тесты (14): roundtrip PCM16; декодирование PCM8/24 и float32/64; EXTENSIBLE + лишние чанки;
    отказ на битых файлах; сумма голосов и шинная громкость; equal-power pan; завершение
    one-shot, цикл и ресемплинг; fade-in/stop fade/stop_bus; кроссфейд музыки; мьют и лимит
    голосов; sidechain-дакинг (атака/удержание/релиз, SFX не дакается); пауза; позиционное
    затухание и pan; детерминизм рендера и синтеза.
- CI: `cargo check`/`cargo test` включают `-p kengai_audio` (Ubuntu и Windows).
- Документация: README (крейт `audio`, интеграция фазы 38, счётчики 92 теста), `docs/README.md`,
  `docs/ARCHITECTURE.md` (раздел «Аудио», карта крейтов, ограничения), `docs/COOKBOOK.md`
  (рецепт 14 «Аудио: WAV, микшер, шины, кроссфейд и дакинг»), `docs/ROADMAP.md` (аудио-крейт —
  сделано; остаток: OGG/MP3, вывод на устройство, стриминг), `GETTING_STARTED`/`CONTRIBUTING`
  (13 крейтов, 92 теста), `docs/CHANGELOG.md`.
- NEPTUNE: зависимость `kengai_audio` (`game/crates/audio` — копия крейта), самопроверка
  `--audiotest`: декодирование всех 16 `assets/radio/radio_XX.wav`, roundtrip PCM16, шины и мьют,
  кроссфейд, sidechain-дакинг, позиционный звук, детерминированный рендер; `audiotest` добавлен
  в регресс-скрипты (консоль 21 тест, silent 20, soak 25 прогонов).
- Исследование `afterlight-engineering/open-maker`: текстовый AI-CAD для 3D-печати (parametric
  CAD на Python/TypeScript, браузерный UI, экспорт STL/3MF/STEP, AGPL-3.0). Для игровых ассетов
  NEPTUNE не подходит: нет glTF/GLB, UV/текстур, ригов и low-poly-пайплайна, а AGPL-3.0 делает
  встраивание в закрытую игру юридически рискованным. Решение: не внедрять, оставить
  процедурный конвейер `tools/gen_models.py` + `meshgen.rs`; подробности — в отчёте фазы.

# Changelog движка KengaAI Engine

## 15a91ef — фаза 37: kengai_sprite и демо hello_platformer

- `crates/sprite` (`kengai_sprite`, новый крейт, 10 unit-тестов, без зависимостей):
  - `SpriteSheet { frame_w, frame_h, cols, rows }` (`new`, `from_image_size`, `frame_count`,
    `frame_rect` → `[x, y, w, h]`, `uv` → `[u0, v0, u1, v1]`);
  - `Clip { name, frames, fps, loop_mode, events }` (`with_event(slot, id)`, `duration`),
    `LoopMode::{Once, Loop, PingPong}`; `FrameEvent { slot, id }`;
  - `ClipPlayer { clip, time, speed }` (`reset`, `finished`, `slot`, `frame`, `uv(sheet)`,
    `advance(dt, &mut events)`): детерминированно проходит все целые границы кадров (слот 0 — при
    первом шаге), события не теряются при большом `dt` (защита от > 8192 кадров за шаг), Loop
    зацикливается, PingPong отражается без повтора крайних кадров, Once останавливается на последнем
    кадре и выставляет `finished()`;
  - `SpriteStateMachine { sheet, clips, states, last_transition }` (`new`, `validate_config`,
    `validate`, `reset`, `current`, `clip_index`, `frame`, `uv`, `finished`, `player`, `set_bool`,
    `get_bool`, `trigger`, `force_state`, `update(dt) -> Vec<u32>`, `update_events(dt, &mut out)`):
    `State { clip, transitions }` + `Transition { to, condition }`, `Condition::{Bool(id),
    NotBool(id), Trigger(id), OnFinish, Always}` (хелперы `flag`/`not_flag`/`trigger`/`on_finish`/
    `always`). Сначала текущий клип продвигается на `dt` (события кадров — в результат), затем в
    порядке объявления проверяются переходы; первый подошедший переключает состояние, расходует
    триггер (если Trigger) и запускает новый клип с нуля; цепочки (Always/Bool) разрешаются в том же
    `update` (не более `states.len() + 1` шагов); неиспользованные триггеры очищаются в конце шага.
  - Тесты (10): сетка/UV/пиксельные rect; Once (удержание последнего кадра, finished, событие один
    раз); Loop (циклы и повтор событий); PingPong (без повтора крайних кадров, 2- и 1-кадровые
    клипы); большой `dt` (все пересечённые слоты и порядок событий); Bool-переходы; Trigger +
    OnFinish (расход триггера, повторный вход); приоритет переходов, цепочки и отсутствие
    «доводки» нового клипа тем же `dt`; события старого клипа при переходе; детерминизм,
    `speed`, `force_state`, `reset`, `validate_config`.
- `demos/hello_platformer` (новый пример, `renderer_2d` + `kengai_physics2d` + `kengai_sprite`;
  ассеты — `demos/hello_platformer/gen_assets.py`: `tiles.png` 128×64, `hero.png` 128×64 (16 кадров:
  idle 2, run 4, jump, attack 3, резерв), `bg.png` 320×180): уровень 36×12 тайлов (земля, уступ
  x ≥ 21 высотой 3 м, две one-way платформы, декоративная вода, ящик/лампа, флаги-чекпоинты), лифт
  2.6×0.4 м (1.25 м/с, паузы на концах, верх заподлицо с уступом), два триггера. Скриптовый герой
  (586 шагов по 1/60 с, 9.75 с симуляции) проходит сценарий: бег → прыжок на one-way платформу
  (проход снизу, посадка сверху) → чекпоинт (триггер → attack-клип → событие кадра `hit` #1) →
  спуск на землю → прыжок на лифт → подъём и перенос райдера → шаг на уступ → финиш (attack-клип →
  `hit` #2). Лог: 15 переходов состояний, 2 события `hit`, финал `(29.97, 3.48)` на уступе; рендер
  640×360 nearest ×2 → 1280×720: 144 квада, 3 батча, 1.30 мс (GTX 1660 SUPER, Vulkan); кадры
  `shot_0_idle`, `shot_1_jump`, `shot_2_checkpoint`, `shot_3_lift`, `shot_4_goal`, `shot_5_final`
  (`reports/hello_platformer/*.png` в NEPTUNE). Пример самопроверяемый: без достижения финала
  завершается с кодом 2.
- `kengai_physics2d` (14 тестов, было 12): исправлены два дефекта, найденные при прогоне демо:
  (1) контакт «гранью» — тело, стоящее на полу/верхней кромке плитки и движущееся вбок, больше не
  считается столкновением со стеной (проверка нулевой площади контакта по другой оси в
  `sweep_aabb`); (2) sweep-запросы X/Y фильтруются по оси нормали — пыль-проникновение (2e-6) при
  покое на движущейся платформе не блокирует ходьбу и не выставляет `hit_wall_right`. Новые тесты:
  `grazing_along_an_edge_is_not_a_hit`,
  `resting_dust_penetration_does_not_block_horizontal_walking`.
- CI: `cargo check`/`cargo test` включают `-p kengai_sprite`; примеры собираются с `hello_platformer`
  (Ubuntu и Windows).
- Документация: README (крейт `sprite`, пример `hello_platformer`, счётчики тестов, интеграция фазы
  37), `docs/ARCHITECTURE.md` (раздел «Спрайт-анимация», ограничения 2D), `docs/COOKBOOK.md` (рецепт
  15 «Спрайт-анимация и state machine»), `docs/ROADMAP.md` (2D-задел: `kengai_sprite` + демо —
  сделано; остаток обновлён), `GETTING_STARTED`/`CONTRIBUTING` (14 и 10 тестов, раздел про
  `hello_platformer`), `docs/CHANGELOG.md`.

## bac57a8 — фаза 36: kengai_physics2d, 2D-физика платформера

- `crates/physics2d` (`kengai_physics2d`, новый крейт, 12 unit-тестов, без зависимостей): X вправо,
  Y вверх (гравитация отрицательная).
  - `Vec2` (`new`, `splat`, `dot`, `length`, `length_sq`, `normalize_or_zero`, `abs`, `min`, `max`,
    операторы `+ - * /`, `Neg`, `AddAssign/SubAssign`), `Aabb { min, max }` (`new(center, half)`,
    `from_min_max`, `center`, `half`, `width`, `height`, `overlaps` строго без касания рёбер,
    `contains_point`, `translated`).
  - `sweep_aabb(&Aabb, delta, &Aabb) -> Option<SweepHit { time, normal, point }>` — расширение
    Minkowski + slab-тест: доля движения `0..=1`, нормаль от препятствия к телу, точка контакта на
    теле; движение вдоль поверхности (касание без проникновения) не считается попаданием; старт
    внутри даёт `time = 0` по оси наименьшего проникновения; допуск `-2e-4` по входному времени
    гасит дрожание от округления `f32` (тело не «проваливается» на кадр после посадки).
  - `Collider2D { aabb, kind, enabled, velocity }` (`solid`, `one_way`, `trigger`, `.moving(v)`),
    `ColliderKind::{Solid, OneWay, Trigger}`; `World2D { colliders, events }` с `add_collider`,
    `add_solid`, `add_one_way`, `add_trigger`, `add_moving`, `collider`/`collider_mut`.
  - `Body2D { pos, vel, half, on_ground, hit_wall_left, hit_wall_right, hit_ceiling }`,
    `ControllerState { on_ground, hit_wall_left/right, hit_ceiling, ground, platform, ... }`
    (`is_inside_trigger`, `dropping`, `reset`), `Controller2D` (гравитация −30, `max_fall_speed` 26,
    `run_speed` 9, `accel_ground/air` 70/40, `friction_ground/air` 60/8, `jump_speed` 13.5,
    `jump_cut_speed` 4.5, `coyote_time` 0.08, `jump_buffer` 0.10, `drop_through_time` 0.22),
    `MoveInput { move_x, jump, jump_held, drop }`.
  - `World2D::step(&mut Body2D, &mut ControllerState, &Controller2D, &MoveInput, dt)`:
    перенос кинематическими платформами (райдер едет с платформой по X и Y, сама платформа при
    переносе исключается), таймеры coyote/buffer/drop-through, обрезка прыжка при отпускании,
    разгон/трение, гравитация, swept-X (только `Solid`), swept-Y (`Solid` + `OneWay`: платформа
    ловит только при движении вниз и если тело было выше её верхней грани), флаги on_ground/ground/
    platform/стен/потолка, события триггеров `TriggerEvent { collider, entered }` (без повторов,
    повторный вход — новое событие). Полностью детерминирован (побитово одинаковые позиции).
  - Тесты (12): Vec2/Aabb; sweep (пол/стена/промах/касание/старт внутри); посадка и устойчивый
    покой; стена и отсутствие туннелирования за один кадр; прыжок переменной высоты и потолок;
    запрет двойного прыжка, coyote time, jump buffer; one-way (проход снизу, посадка сверху,
    ходьба по платформе); drop-through; движущиеся платформы (горизонтальная и лифт); триггеры
    enter/exit/повторный вход; детерминизм, трение, сход с края; отключённые/не-триггеры.
- CI: `cargo check`/`cargo test` включают `-p kengai_physics2d` (Ubuntu и Windows).
- Документация: README (крейт, интеграция фазы 36), `docs/ARCHITECTURE.md` (раздел «Физика 2D»,
  ограничения), `docs/COOKBOOK.md` (рецепт 14 «2D-платформер: физика и контроллер»),
  `docs/ROADMAP.md` (2D-задел: `kengai_physics2d` — сделано; остаток обновлён),
  `GETTING_STARTED`/`CONTRIBUTING` (12 тестов), `docs/CHANGELOG.md`.

## 4ee2102 — фаза 35: вода, SSR, атлас частиц

- `crates/water` (`kengai_water`, новый крейт, 5 unit-тестов): анимированная водная поверхность
  `WaterSurface { center, size, subdiv_x, subdiv_z, amplitude, wavelength, speed }` —
  `with_grid`, `with_waves`, `max_height`, `height_at(x, z, t)` (4 направленные синусоиды с
  дисперсией `sqrt(g·k)` и затуханием к бортам — край меша на уровне покоя), `normal_at`
  (единичная нормаль из центральных разностей), `mesh(t) -> engine_core::Mesh` (`(sx+1)×(sz+1)`
  вершин, UV 0..1, треугольники против часовой сверху, детерминирован). Зависимость только
  `engine_core`.
- `renderer_gpu` (4 unit-теста):
  - **SSR** в `post.wgsl::fs_final`: `surface_normal` (нормаль из 4 соседних текселей глубины,
    ориентация к камере), `world_to_screen`, `ssr_at` — только восходящие поверхности
    (`n.y > 0.55`), отражённый луч 24 шагами до `ssr_radius`, попадание по глубине с растущей
    толщиной, 5-таповый gather цвета, затухание у края экрана/по дистанции/по Френелю.
    `GpuConfig::ssr` (0.7), `ssr_radius` (12 м), `time` (пишется в `cam_pos.w`),
    `GpuConfig::post_params() -> [ssao, ssao_radius, ssr, ssr_radius]`; `FrameUbo` по-прежнему
    864 байта (`frame_ubo_layout_matches_wgsl`).
  - **Материал 16 «вода»** в `shader.wgsl`: слой текстуры 11, mesh-UV с течением по времени
    `cam_pos.w`, `rough_b = 0.05`, `spec_scale = 2.6`, френелевское отражение неба и
    анимированные блики; массивы `mat_inv_tile`/`mat_normal_strength` расширены до 17.
  - **Атлас частиц**: `FxTexture { width, height, rgba }`, `set_particle_atlas(&FxTexture, cols,
    rows)` (валидация размеров/сетки), `particle_atlas() -> Option<(w, h, cols, rows)>`,
    `ParticleInstance::cell: u16`; FX bind group — `frame` + `atlas_tex` + `atlas_samp`
    (по умолчанию 1×1 белая текстура, Linear/ClampToEdge); вершина частицы получила
    `rect: vec4` (UV-ячейка; `x < 0` — процедурный спрайт); `fx.wgsl` сэмплирует ячейку
    (`textureSampleLevel`, LOD 0) и умножает на цвет частицы. Декали не изменились.
  - Тест `fx_layout_and_post_params` (размеры вершин 56/52 байта, `post_params`, `FxTexture`).
- `crates/particles` (`kengai_particles`, 5 unit-тестов): `Particle::cell` (по умолчанию 0),
  `Particle::with_cell`, `ParticleSystem::burst_cell(..., cell)` (обычный `burst` делегирует с
  ячейкой 0), `ParticleInstance::cell`; тест `atlas_cell_propagates_to_instances`.
- CI: `cargo check`/`cargo test` включают `-p kengai_water`; примеры собираются как раньше.
- Документация: README (крейт `water`, SSR/атлас/материал 16 в `renderer_gpu`, 5 тестов
  `kengai_particles`, интеграция фазы 35), `docs/ARCHITECTURE.md` (раздел «Вода», SSR и атлас в
  конвейере, ограничения), `docs/COOKBOOK.md` (рецепты 3, 10 с атласом, 12 «Вода и SSR»,
  13 «Свой post-эффект»), `docs/ROADMAP.md` (SSR/вода/атлас — сделано; остаток обновлён),
  `GETTING_STARTED`/`CONTRIBUTING` (счётчики тестов), `docs/CHANGELOG.md`.

## e7a65cc — фаза 34: renderer_2d, 2D-слой движка

- `crates/renderer_2d` (новый, 5 unit-тестов): 2D-слой для платформеров/метроидваний:
  - `Camera2D { pos, zoom }` — ортокамера (y вниз), `view_rect`, `world_to_screen`,
    `screen_to_world`, матрица `world → NDC`; `Rect` (пересечение/точка);
  - `Texture` (RGBA8, декодирование PNG/JPEG/… через `image`, `from_image_bytes`,
    `from_png_path`, `solid`) и `Atlas` — сетка тайлов `tile_w×tile_h` (`region(index)`,
    `tile_count`) + именованные регионы (`add_region`/`named_region`), `from_grid_png`;
  - `TileMap { cols, rows, tiles }` (0 = пусто, `v > 0` = регион атласа `v`);
  - `DrawList` / `Quad { tex, uv, dst, color, parallax, z }`: `push_raw`, `push_sprite`,
    `push_atlas_tile`, `push_atlas_region`, `push_texture`, `push_tilemap` (отсечение по
    видимой области слоя; для параллакса — `layer_view_rect` вокруг `camera.pos * parallax`,
    `parallax` 1 = мир, 0 = экран); сортировка по `(z, текстура)`, батчинг соседних квадов
    одной текстуры;
  - `Renderer2D` (wgpu, собственное устройство, `quad.wgsl` + `blit.wgsl`): рендер в текстуру
    виртуального разрешения (`Config2D::virtual_size`, фильтр Nearest/Linear), upscale
    прямоугольным блитом в `output_size` с сохранением пропорций (letterbox/pillarbox,
    `integer_scale`), `create_texture`, readback ARGB `u32`, счётчики `last_quads`/`last_batches`/
    `last_ms`.
  - Тесты: проекция/конверсии камеры; PNG-декодирование и сетка/имена атласа; отсечение
    тайлмапа и параллакс-области; сортировка/батчинг и геометрия квадов; UV-хелперы спрайтов.
- `demos/hello_2d` (новый пример): пиксель-арт атлас 128×64 (PNG) и фон 320×180 (PNG,
  генератор `demos/hello_2d/gen_assets.py`), сцена 22×12 тайлов (трава/земля/камень/вода/
  платформы/кирпич/лампа/лиана), герой с tint-двойником, слизни, искры; 640×360 → 1280×720
  nearest ×2, 105 квадов, 2 батча; проверен запуском (скриншот `reports/hello_2d.png` в
  NEPTUNE), letterbox на 1000×700 — чёрные поля.
- CI: `cargo check`/`cargo test` включают `-p renderer_2d`, примеры собираются с `hello_2d`.
- Документация: README (крейт, пример, интеграция), `docs/ARCHITECTURE.md` (раздел «2D-слой»),
  `docs/COOKBOOK.md` (рецепт 11), `docs/ROADMAP.md` (задел под 2D-метроидванию: renderer_2d
  и hello_2d — сделано; остальное в списке), `GETTING_STARTED`/`CONTRIBUTING` (5 тестов
  renderer_2d), `docs/CHANGELOG.md`.

## 1a5b093 — фаза 33: частицы и декали

- `crates/particles` (`kengai_particles`, новый): `Particle { pos, vel, age, life, size0, size1,
  color0, color1, gravity, drag }` (+ `new`, `with_gravity`, `with_drag`, `t`, `is_alive`),
  `ParticleSystem { particles, capacity }` (`new`, `emit`, детерминированный `burst` на xorshift
  с равномерным направлением на сфере, `update` — полунеявный Эйлер с гравитацией и
  экспоненциальным сопротивлением, `instances()` → `ParticleInstance { pos, size, color }`).
  4 unit-теста.
- `crates/decals` (`kengai_decals`, новый): `Decal { pos, normal, size, color }` (`new`,
  `center` с подъёмом на `DECAL_OFFSET`, `corners`), `tangent_basis(normal)` (ортонормированный
  базис), `DecalStore::new(max)` — кольцевой буфер с перезаписью старейших и `iter()` от старых
  к новым. 3 unit-теста.
- `crates/renderer_gpu`: FX-проход `fx.wgsl` — `ParticleInstance`/`DecalInstance`,
  `set_particles`/`set_decals`/`clear_fx`, аддитивные камера-ориентированные билборды частиц
  (right/up из `inv_view_proj`) и alpha-декали по нормали (depth test LessEqual, без записи
  глубины), общий динамический VB, счётчики `last_particles`/`last_decals`; тесты 3/3.
- CI: `cargo check`/`cargo test` включают `-p kengai_particles -p kengai_decals`.
- Документация: README (таблица крейтов, renderer_gpu, интеграция), `docs/ARCHITECTURE.md`
  (FX-проход, разделы частиц и декалей), `docs/COOKBOOK.md` (рецепт 10), `docs/ROADMAP.md`
  (частицы и декали ✅; SSR/вода/атласы — в остатке), `GETTING_STARTED`/`CONTRIBUTING`
  (4 + 3 теста), `docs/CHANGELOG.md`.
- Игра NEPTUNE (в составе rc21): `game/src/fx.rs` (`WorldFx`: взрывы машин — искры, дым,
  подпалина-декаль; вспышки дула; искры урона; выхлоп скутера), `PhysEvent::Explosion`,
  `Renderer.fx` + загрузка в `renderer_gpu` каждый кадр, `--fxtest` (20 проверок: частицы,
  декали, WorldFx, GPU-проход — кадр светлеет, счётчики > 0; скриншот `reports/fx_shot/fx.png`).

## 8e79db1 — фаза 32: слои анимации, оверлеи персонажей на клипах

- `crates/animation`:
  - `AnimLayer { clip, time, weight }` и `eval_layers(base, index, layers) -> Vec<Trs>`:
    слои применяются по порядку; `BlendMode::Set` — блендинг текущей позы к значению клипа по
    весу (override), `BlendMode::Add` — аддитивно `weight * value`; вес 0 — no-op; веса
    клампятся в 0..1.
  - Тест `layers_blend_override_and_scale_additive`: override 0.5, аддитивный слой с весом 0.4,
    порядок слоёв, нулевой вес и пустой список. Тесты 5 → 6.
- Документация: README (описание слоёв), `docs/ARCHITECTURE.md` (слои и таблица Set/Add для
  оверлейных клипов), `docs/COOKBOOK.md` (рецепт 5 — пример `eval_layers`), `docs/ROADMAP.md`
  (анимация: оверлеи на клипах-слоях; остались look-at головы NPC, IK, blend trees),
  `GETTING_STARTED`/`CONTRIBUTING` (6 тестов animation), `docs/CHANGELOG.md`.
- Игра NEPTUNE (в составе rc20): `tools/gen_anim_glb.py` дополнен 10 оверлейными клипами
  (`aim`, `reload`, `fire`, `recoil_aim`, `hit`, `knock`, `aim_up`, `aim_down`, `talk`, `wave`),
  всего 14 клипов (319 496 байт); `game/src/anim.rs` — `apply_layers`, `smooth`, таблица
  `set_bones_for` (Set-кости для `aim`/`reload`/`wave`, остальные дорожки Add); `hero_pose`,
  `world.rs` (reload/knock/wave героя, talk/wave NPC) используют клипы-слои вместо
  процедурных оверлеев; процедурные функции `skin.rs` остались запасным путём и эталоном для
  `--skintest` (86 проверок: 14 клипов, сверка базовых поз и 11 сценариев слоёв с эталоном).

## 442bcaa / 85e4d8e — фаза 31: импорт glTF-анимаций, клипы персонажей

- `crates/asset_gltf`:
  - `LoadedGltf::animations: Vec<LoadedAnimation>`; `LoadedAnimation { name, length, tracks }`;
    `LoadedAnimTrack { node_index, node_name, path: AnimPath, keys: Vec<KeyframeVec3> }`.
  - Разбор `gltf::animations()`: каналы `translation`/`rotation`/`scale` пересэмплируются с
    частотой `ANIM_SAMPLE_HZ = 30` Гц: LINEAR (вращения — slerp по кратчайшей дуге), STEP
    (держит предыдущий ключ), CUBICSPLINE (Hermite по касаниям glTF, вращения с нормализацией).
  - Кватернионы → эйлеры `[pitch, yaw, roll]` порядка рендера `Rz*Ry*Rx` (`quat_to_euler`,
    `euler_to_quat`) с развёрткой непрерывности между ключами (без скачков ±2π).
  - `LoadedAnimation::to_clip(name, looping, resolve)`, `to_clip_default(looping)`,
    `LoadedGltf::animation_clips(looping)` → `engine_core::AnimationClip` (`node_id` = имя узла
    glTF или результат `resolve(node_index, node_name)`).
  - Unit-тесты: 1 → 4 (`animation_channels_resampled_to_linear_euler_keys`,
    `cubic_spline_channel_is_hermite_evaluated`, `euler_quat_roundtrip_renderer_order`).
- `crates/animation`: `sample_keys` ищет окружающую пару ключей бинарным поиском
  (`partition_point`) вместо линейного прохода по окнам — важно для клипов с сотнями ключей
  (idle 8 с × 30 Гц = 241 ключ × 23 дорожки). API и результаты тестов (5/5) не изменились.
- CI: `cargo test` теперь включает `-p asset_gltf` (ubuntu + windows).
- Документация: README (описание крейта и интеграции), `docs/ARCHITECTURE.md` (импорт и
  сэмплирование), `docs/COOKBOOK.md` (рецепт 2 — анимации из glTF), `docs/ROADMAP.md`
  (скелетная анимация ✅ с оговоркой про оверлеи; импорт ассетов; следующий шаг по анимации),
  `docs/GETTING_STARTED.md`/`docs/CONTRIBUTING.md` (4 теста asset_gltf).
- Игра NEPTUNE (в составе rc19): `tools/gen_anim_glb.py` собирает `assets/models/char_anims.glb`
  (клипы idle/walk/run/ride/wave, 30 Гц, вращения-кватернионы + корневая трансляция);
  `game/src/anim.rs` грузит GLB через `asset_gltf`, сэмплирует `animation::eval_clip` поверх
  rest-TRS скелета; `skin::hero_pose`, пешеходы и NPC переведены на клипы (оверлеи —
  процедурные); `--skintest` 54 → 67 проверок (сверка клипов с эталонными позами, loop-wrap,
  hero_pose на клипе).

## 99c1b15 / bf94708 — фаза 30: расширение редактора сцен

- `crates/scene_editor`:
  - проекция и гизмо: `project_screen` (обратная к `screen_ray`), `gizmo_len`, `gizmo_axes`,
    `gizmo_pick` (ближайшая ось X/Y/Z в пикселях, порог), `gizmo_drag_delta` (дельта вдоль
    мировой оси через ближайшую точку луча к оси: метры / радианы / относительный масштаб,
    квантование по `Snap` или сырая дельта), `ray_plane_y` (точка постановки на землю);
  - иерархия: `HierarchyRow { index, depth, has_children, id, name }`, `hierarchy(scene)`
    (depth-first, сироты и циклы поднимаются на depth 0, каждый узел ровно один раз),
    `hierarchy_neighbor(rows, current, step)` (листание с закольцовыванием);
  - каталог префабов: `Prefab { key, name, mesh, style, scale, lift }`, `builtin_prefabs()`
    (8 пропов: ящик, бочка, колонна, фонарь, неон-маяк, голо-кольцо, конус-маркер, купол),
    `prefab_node()` (id `K<mat>_<rrggbb>_<key>_prefab_<n>`, уникальный в сцене, подъём на
    `lift`), `EditorState::add_prefab` (undo-шаг `Op::Add`, выбирает новый узел);
  - `EditorState::reset_history` (после замены сцены с диска);
  - `SceneWatcher` (наблюдатель файла для горячей перезагрузки: `new`, `arm`, `poll` —
    одно срабатывание на изменение размера или mtime).
  - Unit-тесты: 5 → 9 (`projection_gizmo_pick_and_drag`, `hierarchy_order_and_neighbor`,
    `prefab_catalog_and_add`, `watcher_detects_external_edits`).
- Документация: README (описание крейта и интеграции), `docs/ARCHITECTURE.md`,
  `docs/ROADMAP.md` (статус редактора, оставшиеся пункты и раздел «Задел под 2D-метроидванию» —
  список отсутствующих крейтов/слоёв для будущей 2D-игры), `docs/COOKBOOK.md`
  (рецепт 8 «Гизмо, иерархия, префабы, горячая перезагрузка»), `docs/GETTING_STARTED.md`
  и `docs/CONTRIBUTING.md` (9 тестов scene_editor).

## 0aebfa8 / 20a1700 — фаза 29: экосистема и документация


- `docs/`: `README.md` (индекс), `GETTING_STARTED.md`, `ARCHITECTURE.md`, `COOKBOOK.md`,
  `ROADMAP.md`, `CONTRIBUTING.md`, этот `CHANGELOG.md`.
- `demos/hello_kenga`: минимальный пример (сцена в коде → кадр 1280×720 через `renderer_gpu`
  с точечным светом и SSAO, CPU-фолбэк `renderer_soft`, запись PPM). Проверен запуском.
- `demos/render_offscreen`: добавлены недостающие зависимости (`image`, `serde`, `serde_json`) —
  снова компилируется (`cargo check -p render_offscreen`).
- `.github/workflows/ci.yml`: check основных крейтов + unit-тесты логических крейтов + сборка
  примеров.
- README: раздел «Документация», обновлённые команды быстрого старта и структура репозитория.

## f5ee56d — фаза 28: анимация, ткань, динамические меши

- `crates/animation` (новый): `sample_keys`, `clip_length`, `smoothstep`, `blend_trs`, `eval_clip`,
  `ClipInstance`, `Mixer` (кроссфейд), `AnimGraph` (триггеры, `exit_time`, `"*"`), `scene_index`,
  `scene_base`, `apply_pose`; 5 unit-тестов.
- `crates/cloth` (`kengai_cloth`, новый): verlet-сетка (якоря, структурные/мягкие диагональные и
  изгибные связи, гравитация, ветер, сферы-коллайдеры, пол, NaN-самовосстановление), `mesh()`;
  3 unit-теста.
- `renderer_gpu::update_mesh(name, mesh)` + `pack_mesh`: переиспользование VB/IB через
  `write_buffer` для динамических мешей.

## a3bf323 — фаза 27: ядро редактора сцен

- `crates/scene_editor` (новый): `FlyCamera`, `EditorState` (режимы Move/Rotate/Scale, привязка,
  undo/redo `Op::Transform/Add/Remove`, дубль/удаление), пикинг `pick`/`pick_ray`/`screen_ray`
  по локальному AABB меша, `save_scene`/`load_scene`/`parse_scene_json`/`validate_nodes`
  (строгий JSON без паник; повторяющиеся id в группах пропов допускаются); 5 unit-тестов.

## e1e3f63 / f5f1481 — фаза 26: свет, SSAO, LOD

- `renderer_gpu`: `PointLight` + `GpuConfig::point_lights` (до 16 источников, диффуз+блик,
  квадратичное затухание), depth-only SSAO в `post.wgsl` (10 тапов, `inv_view_proj`, параметры
  `ssao`/`ssao_radius`), LOD-отсечение мелких инстансов (`lod_cull`, `last_lod_culled`),
  `FrameUbo` 864 байта; unit-тесты `matrix_inverse_roundtrip_and_unproject`,
  `frame_ubo_layout_matches_wgsl`.

## 38e9114 — пропуск узлов с нулевым масштабом

- `renderer_gpu` пропускает инстансы с `s = [0,0,0]` (скрытые оружия, спящие оболочки боссов).

## e948a45 — камера и блит UI

- `renderer_gpu`: порядок поворотов камеры pitch→yaw (`apply_rot`), `UiBlit::draw` вписывает
  кадр 1280×720 в любой surface без растяжения/обрезки.

## 144992a — лицензия MIT

## 0072a15 — интеграция улучшений NEPTUNE: BELOW ZERO

- `engine_core`: `Node.skin`, `Scene::skin_roots`/`skin_palettes`, `Mesh::joints`/`weights`,
  `Scene::from_nodes`, оценка размера меша со скиннингом.
- `renderer_soft 0.2.0`: LUT sRGB, `RenderConfig`, `render_scene_argb_over`.
- `asset_gltf`: скелеты и веса вершин (`LoadedJoint`, `LoadedSkin`, `GltfPart`).
- `kengai_physics`: собственная физика (SAT, импульсы, сочленения с разрывом, события).

## 0774be0 — начальная публикация крейтов

- `engine_core`, `renderer_soft`, `renderer_gpu`, `asset_gltf`, `kengai_physics` + README.
