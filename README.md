# KengaAI Engine

Современный 3D-игровой движок на Rust и wgpu, созданный для высокой производительности и безопасности.

![KengaAI Engine](assets/logo.svg)

## 🚀 Основные возможности

- **Графика**: рендеринг на wgpu (Vulkan/Metal/DX12/OpenGL), динамическое освещение, PBR-материалы (в разработке).
- **Физика**: интеграция с `rapier3d`.
- **Звук**: пространственный звук через `rodio`.
- **Кроссплатформенность**: поддержка Windows, Linux, macOS.
- **Безопасность**: безопасность памяти благодаря Rust.

## 🛠️ Состав проекта

- `crates/`: исходный код движка, разделенный на модули (крейты).
  - `fps/`: основной модуль рендеринга.
  - `scene_fps/`: загрузка и управление сценами в формате JSON.
  - `model_loader/`: загрузчик 3D-моделей (например, `.obj`).
- `crates_neptune/`: **новое поколение крейтов движка** (Rust, MIT), оттестированное на игре NEPTUNE: BELOW ZERO (Windows x64, 2026). Отдельный workspace (исключён из корневого, собирается сам по себе):
  - `engine_core/`: сцена (`Scene`, `Node`, `Mesh`, `Camera`), математика (`Mat4`), PBR-палитры.
  - `asset_gltf/`: загрузчик glTF/GLB, включая скелеты, `JOINTS_0`/`WEIGHTS_0` и `inverseBindMatrices` (скиннинг).
  - `renderer_soft/`: многопоточный CPU-растеризатор (полосатая раскладка, LUT sRGB/linear, PBR-слои) — аварийный фолбэк.
  - `renderer_gpu/`: GPU-рендер на wgpu 29 (Vulkan/DX12): HDR, тени PCF, ACES-тонмаппинг, bloom, 16 PBR-слоёв текстур, GPU-скиннинг (LBS до 4 костей на вершину в вершинном шейдере), offscreen-рендер и блит UI.
  - `kengai_physics/`: **KengaAI Physics** — собственная детерминированная физика твёрдых тел (без внешних зависимостей): Sphere/Box(OBB)/Capsule/Plane, SAT + мультиконтакт, последовательные импульсы с трением/демпфированием/сном, шаровые сочленения с порогом разрыва (ragdoll, отрыв конечностей), события контактов/разрывов, группы коллизий. 10 unit-тестов.
- `demos/`: примеры использования движка.
  - `kengaai-demo-fps`: демонстрация FPS-механик.
  - `kengaquest`: небольшая демо-игра.
- `studio/`: нативное приложение-редактор уровней на Tauri и React.
- `assets/`: игровые ресурсы (3D-модели, текстуры, уровни).

## 🖥️ Системные требования

### Минимальные:
- **ОС**: ALT Linux 11+, Ubuntu 22.04+, Windows 10/11
- **Процессор**: x86-64 с поддержкой SSE4.2
- **Память**: 8GB RAM
- **Графика**: GPU с поддержкой Vulkan 1.1+ или OpenGL 4.3+ (NVIDIA GTX 1050 / AMD RX 550)

### Рекомендуемые:
- **Графика**: NVIDIA RTX 3060 / AMD RX 6600 или лучше
- **Память**: 16GB+ RAM

## ⚙️ Установка и запуск (ALT Linux)

### 1. Установка системных зависимостей

```bash
# Для движка (wgpu, winit, rodio)
sudo apt-get install -y libX11-devel libXcursor-devel libXi-devel libXrandr-devel libxkbcommon-devel libalsa-devel vulkan-loader-devel

# Для нативной студии (Tauri)
sudo apt-get install -y pkg-config gcc make glib2-devel libgtk+3-devel libwebkit2gtk4.1-devel libjavascriptcoregtk4.1-devel libcairo-devel libpango-devel libgdk-pixbuf-devel libatk-devel libappindicator-devel
```

### 2. Установка Rust
Рекомендуется использовать `rustup`:
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustup component add rust-src # для rust-analyzer
```
Если `rustup` недоступен, установите из репозитория: `sudo apt-get install rust rust-cargo rust-src`.

### 3. Сборка и запуск

```bash
# Клонирование репозитория
git clone https://github.com/your-repo/kengaai-engine.git
cd kengaai-engine

# Сборка проекта
cargo build --release

# Запуск FPS-демо
cargo run --release -p kengaai-demo-fps
```

##  studio: Нативный редактор уровней

Студия — это отдельное десктоп-приложение для создания и редактирования JSON-файлов уровней.

### Запуск в режиме разработки

```bash
# Установка зависимостей и запуск UI
cd studio
npm install

# В первом терминале: запустить Vite dev server
npm run dev

# Во втором терминале: запустить Tauri
npm run tauri:dev
```

## 🤝 Вклад в проект

Мы приветствуем любой вклад! Пожалуйста, ознакомьтесь с `DEVELOPER_GUIDE.md` и создавайте Pull Request'ы.

---
*© 2025 KengaAI Team*

---

## 🧩 Крейты для следующей игры: `crates_neptune/` (KengaAI Engine 2, 2026)

Эти крейты выделены из продакшн-игры **NEPTUNE: BELOW ZERO** (открытый мир, Windows x64) и готовы к переиспользованию в следующем проекте «из коробки».

```bash
cd crates_neptune
cargo check --offline                      # все 5 крейтов (Rust 1.85+, wgpu 29, кэш crates.io)
cargo test  --offline -p kengai_physics    # 10/10 unit-тестов физики
```

> В `crates_neptune/Cargo.lock` зафиксированы проверенные версии зависимостей (`wgpu 29.0.4`, `windows 0.62.2`, `gltf 1.4.1`, `pollster 0.3.0`, `bytemuck 1.25.2`). Для сборки нужен Rust с edition 2021; целевая платформа — Windows x64 (Vulkan/DX12), `renderer_soft` и `kengai_physics` платформонезависимы.

### Подключение в новом проекте

```toml
[dependencies]
engine_core   = { path = "../KengaAI_Engine/crates_neptune/engine_core" }
renderer_gpu  = { path = "../KengaAI_Engine/crates_neptune/renderer_gpu" }
kengai_physics = { path = "../KengaAI_Engine/crates_neptune/kengai_physics" }
```

### KengaAI Physics — мини-пример

```rust
use kengai_physics::{Body, BodyKind, Collider, PhysicsWorld, Shape, Vec3};

let mut world = PhysicsWorld::new();
let ground = world.add_body(Body::new(BodyKind::Static, Shape::Plane { normal: Vec3::Y, offset: 0.0 }, Vec3::ZERO));
let box_body = world.add_body(Body::new(BodyKind::Dynamic, Shape::Box { half: Vec3::new(0.5, 0.5, 0.5) }, Vec3::new(0.0, 2.0, 0.0)));
// шаг симуляции с фиксированным dt, затем чтение позиций/поворотов тел
world.step(1.0 / 60.0);
let p = world.body(box_body).pos;
```

*Что уже проверено в игре на этих крейтах:* скелетная анимация 22-костных персонажей (GPU LBS), процедурные города (≈1200 меш-нод на район), HDR-рендер 1280×720 при 139–166 FPS на GTX 1660 SUPER, ragdoll-физика пешеходов (12 тел), разрушаемые машины/столбы/мебель, входимые интерьеры, 18+ эффекты крови. Подробности — в отчётах игры (`D:\NeptuneDevelopment\reports`).
