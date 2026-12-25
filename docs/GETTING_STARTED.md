# Быстрый старт

## Требования

- Rust 1.85+ (edition 2021), Cargo;
- Windows x64 — основная проверенная платформа; `engine_core`, `asset_gltf`, `renderer_soft`,
  `kengai_physics`, `scene_editor`, `animation`, `kengai_cloth` — чистый Rust без ОС-зависимостей;
  `renderer_gpu` требует Vulkan или DirectX 12 (на Linux собирается, но нативно не проверялся);
- для `renderer_gpu` нужны GPU-драйверы с Vulkan/DX12; без GPU автоматически используется
  программный растеризатор `renderer_soft`.

## Проверка репозитория

```bash
cargo check -p engine_core -p asset_gltf -p renderer_soft -p renderer_gpu \
            -p kengai_physics -p scene_editor -p animation -p kengai_cloth
cargo test  -p asset_gltf -p kengai_physics -p renderer_gpu -p scene_editor -p animation -p kengai_cloth -p kengai_particles -p kengai_decals
```

Ожидаемые результаты тестов: `asset_gltf` 4/4, `kengai_physics` 10/10, `renderer_gpu` 3/3,
`scene_editor` 9/9, `animation` 6/6, `kengai_cloth` 3/3, `kengai_particles` 4/4, `kengai_decals` 3/3.

## Первый кадр: `hello_kenga`

```bash
cargo run --release -p hello_kenga --offline -- hello_kenga.ppm
```

Программа строит сцену в коде (пол, металлический куб, светящийся маркер), включает точечный
источник света и SSAO, рендерит один кадр 1280×720 через `renderer_gpu` (при отсутствии GPU —
через `renderer_soft`) и сохраняет бинарный PPM. Пример целиком — в
[`demos/hello_kenga/src/main.rs`](../demos/hello_kenga/src/main.rs).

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
```

3. Для окна и ввода добавьте `winit = "0.30"` (как в игре NEPTUNE) или используйте offscreen-рендер,
   как в `hello_kenga`.
4. Сцена и меши собираются в коде (`Scene::from_nodes`, `Assets::meshes`) или загружаются из
   glTF/GLB (`asset_gltf::load_gltf_from_path`).

## Как устроен движок

- `engine_core` — типы сцены (`Scene`, `Node`, `Mesh`, `Assets`, `Mat4`), клипы анимации;
- `renderer_gpu` — HDR-рендер (тени PCF, PBR-материалы, до 16 точечных источников света, SSAO,
  bloom/ACES, LOD-отсечение, скиннинг, динамические меши);
- `renderer_soft` — CPU-фолбэк;
- `asset_gltf` — загрузка GLB/GLTF (меши, скелеты, материалы);
- `kengai_physics` — собственная физика твёрдых тел (ragdoll, сочленения, контакты);
- `animation` — сэмплирование клипов, кроссфейд-микшер, граф состояний;
- `kengai_cloth` — verlet-ткань (плащи, флаги, юбки) с генерацией меша;
- `scene_editor` — ядро редактора сцен (камера, пикинг лучом, трансформации с undo/redo, JSON);
- `platform`-подход (в игре — `platform.rs`): динамическая загрузка нативных библиотек с
  заглушками для не-Windows.

Подробнее — [ARCHITECTURE.md](ARCHITECTURE.md) и [COOKBOOK.md](COOKBOOK.md).
