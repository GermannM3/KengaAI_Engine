# Быстрый старт

## Требования

- Rust 1.85+ (edition 2021), Cargo;
- Windows x64 — основная проверенная платформа; `engine_core`, `asset_gltf`, `renderer_soft`,
  `kengai_physics`, `scene_editor`, `animation`, `kengai_cloth`, `kengai_audio` — чистый Rust без ОС-зависимостей;
  `renderer_gpu` требует Vulkan или DirectX 12 (на Linux собирается, но нативно не проверялся);
- для `renderer_gpu` нужны GPU-драйверы с Vulkan/DX12; без GPU автоматически используется
  программный растеризатор `renderer_soft`.

## Проверка репозитория

```bash
cargo check -p engine_core -p asset_gltf -p renderer_soft -p renderer_gpu \
            -p kengai_physics -p scene_editor -p animation -p kengai_cloth -p kengai_water -p kengai_physics2d -p kengai_sprite -p kengai_audio -p kengai_runtime
cargo test  -p asset_gltf -p kengai_physics -p renderer_gpu -p scene_editor -p animation -p kengai_cloth -p kengai_particles -p kengai_decals -p kengai_water -p kengai_physics2d -p kengai_sprite -p kengai_audio -p kengai_runtime -p renderer_2d
```

Ожидаемые результаты тестов: `asset_gltf` 4/4, `kengai_physics` 10/10, `kengai_physics2d` 14/14,
`kengai_sprite` 10/10, `kengai_audio` 20/20, `kengai_runtime` 15/15 (+ 3 doc-теста), `renderer_gpu` 4/4,
`scene_editor` 9/9, `animation` 6/6, `kengai_cloth` 3/3, `kengai_particles` 5/5, `kengai_decals` 3/3,
`kengai_water` 5/5, `renderer_2d` 5/5 (всего 113 тестов в 14 логических крейтах).

## Первый кадр: `hello_kenga`

```bash
cargo run --release -p hello_kenga --offline -- hello_kenga.ppm
```

Программа строит сцену в коде (пол, металлический куб, светящийся маркер), включает точечный
источник света и SSAO, рендерит один кадр 1280×720 через `renderer_gpu` (при отсутствии GPU —
через `renderer_soft`) и сохраняет бинарный PPM. Пример целиком — в
[`demos/hello_kenga/src/main.rs`](../demos/hello_kenga/src/main.rs).

## Первый 2D-кадр: `hello_2d`

```bash
cargo run --release -p hello_2d --offline -- hello_2d.ppm
```

Сцена на `renderer_2d`: пиксель-арт атлас (PNG) и фон-параллакс, тайлмап 22×12 с отсечением,
спрайты героя/слизней/искр, tint и z-порядок; кадр рендерится в виртуальные 640×360 и
масштабируется ×2 (nearest, integer) в 1280×720. Пример — в
[`demos/hello_2d/src/main.rs`](../demos/hello_2d/src/main.rs), ассеты — `demos/hello_2d/gen_assets.py`.

## 2D-платформер: `hello_platformer`

```bash
cargo run --release -p hello_platformer --offline -- hello_platformer.ppm
```

Скриптовый герой (60 Гц, без окна) проходит уровень 36×12 тайлов: прыжок на one-way платформу,
чекпоинт-триггер с attack-клипом и событием кадра, спуск, прыжок на движущийся лифт, подъём на
уступ и финиш. Стек: `renderer_2d` (тайлмап, атласы, спрайты, параллакс), `kengai_physics2d`
(контроллер, one-way, движущиеся платформы, триггеры), `kengai_sprite` (состояния idle/run/jump/
attack). Исходник — [`demos/hello_platformer/src/main.rs`](../demos/hello_platformer/src/main.rs),
ассеты — `demos/hello_platformer/gen_assets.py`.

## Свой проект

1. Скопируйте `demos/hello_kenga` в отдельную папку.
2. Замените зависимости на пути к крейтам движка:

```toml
[package]
name = "my_game"
version = "0.1.0"
edition = "2021"

[dependencies]
engine_core  = { path = "../KengaAI_Engine/crates/engine_core" }
renderer_gpu = { path = "../KengaAI_Engine/crates/renderer_gpu" }
renderer_soft = { path = "../KengaAI_Engine/crates/renderer_soft" }
asset_gltf   = { path = "../KengaAI_Engine/crates/asset_gltf" }
kengai_physics = { path = "../KengaAI_Engine/crates/kengai_physics" }
scene_editor = { path = "../KengaAI_Engine/crates/scene_editor" }
animation    = { path = "../KengaAI_Engine/crates/animation" }
kengai_cloth = { path = "../KengaAI_Engine/crates/cloth" }
kengai_audio = { path = "../KengaAI_Engine/crates/audio" }
kengai_runtime = { path = "../KengaAI_Engine/crates/runtime" }
```

3. Для окна и ввода добавьте `winit = "0.30"` (как в игре NEPTUNE) или используйте offscreen-рендер,
   как в `hello_kenga`.
4. Сцена и меши собираются в коде (`Scene::from_nodes`, `Assets::meshes`) или загружаются из
   glTF/GLB (`asset_gltf::load_gltf_from_path`).

## Как устроен движок

- `engine_core` — типы сцены (`Scene`, `Node`, `Mesh`, `Assets`, `Mat4`), клипы анимации;
- `renderer_gpu` — HDR-рендер (тени PCF, 17 PBR-материалов включая воду, до 16 точечных источников
  света, SSAO, SSR-отражения, атлас частиц и декали, bloom/ACES, LOD-отсечение, скиннинг,
  динамические меши);
- `kengai_water` — анимированные водные поверхности (синусоиды с затуханием, нормали, `mesh(t)`);
- `kengai_physics2d` — 2D-физика платформера (swept AABB, one-way и движущиеся платформы, триггеры,
  контроллер с coyote time/jump buffer);
- `kengai_sprite` — покадровая спрайт-анимация и state machine (листы, клипы, события кадров);
- `kengai_audio` — аудио: WAV PCM/float, микшер до 64 голосов, шины Master/Music/Sfx/Voice,
  кроссфейд, пауза, sidechain-дакинг, позиционные хелперы; вывод на устройство — Windows waveOut
  (`open_output`/`AudioOutput`), на других ОС заглушка; синтез SFX (`tone`/`noise_burst`/`Wave`);
- `kengai_runtime` — runtime-логика: фиксированный шаг с `alpha` (`FixedStep`), action-ввод с мёртвыми
  зонами и ремапом (`RawInput`/`Binding`/`InputMap`/`ActionInput`), конфиг окна (`RuntimeConfig`,
  `WindowMode`, флаги) и фасад `Runtime` (окно/поверхность и опрос устройств — за фронтендом);
- `renderer_soft` — CPU-фолбэк;
- `asset_gltf` — загрузка GLB/GLTF (меши, скелеты, материалы);
- `kengai_physics` — собственная физика твёрдых тел (ragdoll, сочленения, контакты);
- `animation` — сэмплирование клипов, кроссфейд-микшер, граф состояний;
- `kengai_cloth` — verlet-ткань (плащи, флаги, юбки) с генерацией меша;
- `scene_editor` — ядро редактора сцен (камера, пикинг лучом, трансформации с undo/redo, JSON);
- `platform`-подход (в игре — `platform.rs`): динамическая загрузка нативных библиотек с
  заглушками для не-Windows.

Подробнее — [ARCHITECTURE.md](ARCHITECTURE.md) и [COOKBOOK.md](COOKBOOK.md).
