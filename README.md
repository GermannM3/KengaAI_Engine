# KengaAI Engine

Игровой движок на Rust (workspace) для 3D-игр: собственный рендер на `wgpu 29` (Vulkan/DX12) и CPU-фолбэк, скелетная анимация/скиннинг, собственный детерминированный физический движок, загрузчик glTF/GLB, ECS, скрипты на Rhai, ввод и звук.

На этих крейтах построена и выпущена игра **NEPTUNE: BELOW ZERO** (открытый мир, Windows x64): 22-костные персонажи, процедурные районы, HDR-рендер, ragdoll-физика, разрушаемые объекты, входимые интерьеры.

Репозиторий: <https://github.com/GermannM3/KengaAI_Engine> · Лицензия: MIT · CI: ![CI](https://github.com/GermannM3/KengaAI_Engine/actions/workflows/ci.yml/badge.svg)

## Требования

- Rust 1.85+ (edition 2021), Cargo
- Windows x64 (проверено), Linux/macOS — `renderer_soft`, `engine_core`, `asset_gltf`, `kengai_physics` платформонезависимы
- Для `renderer_gpu`: Vulkan или DirectX 12

## Быстрый старт

```bash
cargo check -p engine_core -p asset_gltf -p renderer_soft -p renderer_gpu \
            -p kengai_physics -p scene_editor -p animation -p kengai_cloth -p kengai_particles -p kengai_decals -p kengai_water -p kengai_physics2d -p kengai_sprite -p kengai_audio -p kengai_runtime -p renderer_2d -p kengai_assets2d -p kengai_shell
cargo test  -p asset_gltf -p kengai_physics -p renderer_gpu -p scene_editor -p animation -p kengai_cloth -p kengai_particles -p kengai_decals -p kengai_water -p kengai_physics2d -p kengai_sprite -p kengai_audio -p kengai_runtime -p renderer_2d -p kengai_assets2d -p kengai_shell
cargo run --release -p hello_kenga --offline -- hello_kenga.ppm   # первый 3D-кадр: сцена → PPM (GPU/CPU)
cargo run --release -p hello_2d --offline -- hello_2d.ppm         # первый 2D-кадр: тайлмап + параллакс + спрайты → PPM
cargo run --release -p hello_platformer --offline -- pl.ppm        # 2D-платформер: физика + спрайты + тайлмап → PPM
cargo run --release -p hello_nightwatch --offline -- nw.ppm        # срез «ночной дозор»: ливень, аура, гули, молнии, HUD → PPM   # + `-- --play`: окно 1280×720 (WASD, Space, R, F11, Esc)
```

## Документация

- [`docs/README.md`](docs/README.md) — индекс документации;
- [`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md) — быстрый старт, первый проект, тесты;
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — карта крейтов, сцена, конвейер рендера, физика, анимация, ткань, редактор, платформы;
- [`docs/COOKBOOK.md`](docs/COOKBOOK.md) — рецепты кода (сцена, GLB, кадр, свет/SSAO/LOD, физика, анимация, ткань, редактор/гизмо/префабы/hot reload, JSON);
- [`docs/ROADMAP.md`](docs/ROADMAP.md) — честный статус относительно Unity-пробелов (что сделано, что осталось);
- [`docs/CONTRIBUTING.md`](docs/CONTRIBUTING.md) — сборка, тесты, стиль, коммиты;
- [`docs/CHANGELOG.md`](docs/CHANGELOG.md) — история изменений движка;
- минимальные примеры: [`demos/hello_kenga`](demos/hello_kenga/src/main.rs) (3D: сцена в коде → кадр 1280×720 с точечным светом, SSAO и CPU-фолбэком) и [`demos/hello_2d`](demos/hello_2d/src/main.rs) (2D: тайлмап, параллакс, атлас, спрайты через `renderer_2d`), [`demos/hello_platformer`](demos/hello_platformer/src/main.rs) (2D-платформер: `renderer_2d` + `kengai_physics2d` + `kengai_sprite`), [`demos/hello_nightwatch`](demos/hello_nightwatch/src/main.rs) (срез «ночной дозор» под референс: ночной перекрёсток под дождём, электрическая аура героя, гули, цепные молнии, HUD на `renderer_2d` + офлайн-звук на `kengai_audio`);
- CI: [`.github/workflows/ci.yml`](.github/workflows/ci.yml) (check основных крейтов + unit-тесты + сборка примеров).

Подключение в новом проекте (пути относительно папки движка):

```toml
[dependencies]
engine_core    = { path = "../KengaAI_Engine/crates/engine_core" }
renderer_gpu   = { path = "../KengaAI_Engine/crates/renderer_gpu" }
renderer_soft  = { path = "../KengaAI_Engine/crates/renderer_soft" }
asset_gltf     = { path = "../KengaAI_Engine/crates/asset_gltf" }
kengai_physics = { path = "../KengaAI_Engine/crates/kengai_physics" }
kengai_audio   = { path = "../KengaAI_Engine/crates/audio" }
kengai_runtime = { path = "../KengaAI_Engine/crates/runtime" }

wgpu = "29"
pollster = "0.3"
bytemuck = { version = "1", features = ["derive"] }
```

## Крейты

### Основные (проверены сборкой и игрой NEPTUNE: BELOW ZERO)

| Крейт | Версия | Назначение |
|---|---|---|
| `crates/engine_core` | 0.1.2 | Математика (`Mat4`), `Scene`/`Node`/`Mesh`, анимационные клипы (`AnimationClip`, `AnimationTrack`, `BlendMode`), скелеты (`Node.skin`, `Scene::skin_roots`/`skin_palettes`, `Mesh::joints`/`weights`), `Assets`/`AssetRegistry`, 2D-физика. |
| `crates/renderer_2d` | 0.4.0 | 2D-слой движка: ортокамера `Camera2D` (y вниз, zoom, `world_to_screen`/`screen_to_world`/`view_rect`), `Texture` (PNG/… через `image`, RGBA8; `from_rgba` с проверкой буфера), `Atlas` (сетка тайлов + именованные регионы), `TileMap` (0 = пусто), `DrawList` (спрайты, тайлы/регионы, тайлмапы с отсечением по видимой области, параллакс-слои `parallax` 0..1, tint, поворот квадов `rot` вокруг центра и аддитивный блендинг `additive` через `push_raw_ex`/`push_raw_rot`/`push_raw_add`/`push_texture_ex`/`push_atlas_tile_ex`, сортировка по `(z, additive, текстура)` и батчинг), `Renderer2D` на wgpu: рендер в HDR-виртуальное разрешение `Rgba16Float` (nearest/linear), пост-цепочка `PostSettings`/`Config2D.post` (bright-pass → 2× разделимое гауссово размытие half-res → composite + ACES-тонмаппинг, по умолчанию выключена), upscale с сохранением пропорций (letterbox/pillarbox, целочисленный масштаб), readback ARGB. Всё офлайн, без окна. 7 unit-тестов. |
| `crates/assets2d` | 0.1.0 | 2D-ассеты движка (`kengai_assets2d`): загрузчик изображений PNG/WebP/JPEG… → RGBA8 (`image_io::decode`), box-фильтр и мип-цепочка (`build_mip_chain`), JSON-манифест анимаций (`manifest::parse_manifest`: акторы, состояния, текстуры, `fps`, `hold_s`, `loop`, `motion` → `MotionSpec`), клипы и frame-accurate state-machine (`anim::Library`/`Clip`/`Animator`), метаданные спрайтов (кадр, якорь, хитбокс, события кадров) и горячая перезагрузка манифеста (`hotreload::HotManifest`); 19 тестов + 1 doc-тест |
| `crates/shell` | 0.1.0 | Оконная оболочка движка (`kengai_shell`): winit 0.30 + wgpu surface (vsync/fullscreen/resize), RawInput (`InputState`: клавиатура/мышь/колесо/текст), `FpsCounter` (титул с FPS и счётчиком кадров, лог раз в секунду), блит кадра 1280×720 ARGB через `renderer_gpu::UiBlit` (`FrameSource`); 9 тестов + 1 doc-тест |
| `crates/renderer_gpu` | 0.1.0 | GPU-рендер на `wgpu 29`: HDR-таргет, карта теней с PCF, процедурный PBR-шейдинг (17 материалов: 0–15 + вода 16), GPU-скиннинг (LBS до 4 костей на вершину в вершинном шейдере), до 16 динамических точечных источников, SSAO, экранные отражения SSR для восходящих поверхностей (`GpuConfig::ssr`/`ssr_radius`, `post_params.zw`: марш отражённого луча 24 шагами по буферу глубины, нормали из глубины), FX-проход (`fx.wgsl`: аддитивные билборды частиц `set_particles` с атласом `set_particle_atlas(&FxTexture, cols, rows)` / `ParticleInstance::cell`, процедурный спрайт при `cell = u16::MAX`, alpha-декали `set_decals`, счётчики `last_particles`/`last_decals`), ACES-тонмаппинг, bloom, виньетка, туман, offscreen-рендер и блит UI с сохранением пропорций 16:9 (letterbox/pillarbox). Камера: порядок поворотов pitch→yaw (как в `render.rs::cam_forward`, без крена/переворота при ненулевом yaw). Узлы с нулевым масштабом (`s = [0,0,0]`) пропускаются — так скрываются невыбранные оружия и спящие оболочки боссов. |
| `crates/renderer_soft` | 0.2.0 | Многопоточный CPU-растеризатор: LUT sRGB↔linear, PBR-слои, настраиваемый туман/дальность (`RenderConfig`), `render_scene_argb_over` (сцена поверх готового фона), а также прежний API (`render_scene`, `render_scene_rgb*`, `render_scene_argb_into*`). Аварийный фолбэк без GPU. |
| `crates/asset_gltf` | 0.1.0 | Загрузчик glTF/GLB: узлы, меши, материалы, скелеты (`JOINTS_0`/`WEIGHTS_0`, `inverseBindMatrices`), сборка `Scene`; **анимации** (`animations`): каналы T/R/S → `LoadedAnimation`/`LoadedAnimTrack` с ключами 30 Гц (LINEAR со slerp, STEP, CUBICSPLINE по Hermite; кватернионы → эйлеры порядка рендера `Rz*Ry*Rx` с развёрткой), `LoadedAnimation::to_clip` → `engine_core::AnimationClip`. 4 unit-теста. |
| `crates/animation` | 0.1.0 | Skeletal animation runtime на клипах `engine_core` (`AnimationClip`/`AnimationTrack`/`KeyframeVec3`/`Trs`): сэмплирование ключей (`sample_keys`), длина клипа, `ClipInstance` (цикл/зажим, скорость), `Mixer` с кроссфейдом на smoothstep (`fade_to`/`update`/`sample`/`weight`), граф состояний `AnimGraph` (состояния, переходы по триггеру и/или `exit_time`, расход триггера), `apply_pose` в сцену, `Set`/`Add`-дорожки, взвешенные слои `eval_layers`/`AnimLayer` (Set — override-блендинг к цели по весу, Add — аддитивно с весом). 6 unit-тестов. |
| `crates/cloth` (`kengai_cloth`) | 0.1.0 | Verlet-сетка ткани: закреплённый верхний ряд (якоря), структурные/диагональные/изгибные связи (диагонали и изгиб мягкие, чтобы сетка не была жёсткой пластиной), гравитация, демпфирование, ветер с турбулентностью, сферические коллайдеры, пол, ограничение шага, самовосстановление после NaN; `mesh() -> engine_core::Mesh` (позиции, нормали, UV, индексы). 3 unit-теста. |
| `crates/scene_editor` | 0.1.0 | Ядро редактора сцен: свободная камера `FlyCamera` (соглашение поворотов рендера pitch→yaw), выбор объектов лучом мыши (`EditorState::pick`: луч против локального AABB меша с кэшем границ и мировыми матрицами узлов), редактирование Move/Rotate/Scale с привязкой (`Snap`, `apply_delta`, `snapped_step`), дублирование и удаление узлов, стек отмены/повтора (`Op::Transform/Add/Remove`), строгая загрузка/сохранение JSON сцены без паник (`save_scene`/`load_scene`, `parse_scene_json`, `validate_nodes`), гизмо трансформаций (`project_screen`, `gizmo_len`, `gizmo_axes`, `gizmo_pick`, `gizmo_drag_delta` — ось под курсором и дельта вдоль оси с привязкой), иерархия сцены (`hierarchy`, `hierarchy_neighbor`), каталог префабов (`builtin_prefabs`, `prefab_node`, `EditorState::add_prefab`), `ray_plane_y` и наблюдатель файла для горячей перезагрузки (`SceneWatcher`). 9 unit-тестов. |
| `crates/particles` (`kengai_particles`) | 0.1.0 | CPU-система частиц без зависимостей: пул фиксированной ёмкости (`ParticleSystem::new`), `emit`, детерминированный `burst` (xorshift, одинаковый seed → одинаковые частицы), `update` (гравитация, экспоненциальное сопротивление, время жизни), `instances()` (размер и цвет интерполируются по возрасту, `ParticleInstance::cell` — ячейка атласа; `Particle::with_cell`, `burst_cell`). 5 unit-тестов. |
| `crates/decals` (`kengai_decals`) | 0.1.0 | Декали на поверхностях: `Decal { pos, normal, size, color }`, `DecalStore` — кольцевой буфер с перезаписью старейших, `tangent_basis` (ортонормированный базис, как в `fx.wgsl`), `Decal::corners` (4 угла квада). 3 unit-теста. |
| `crates/water` (`kengai_water`) | 0.1.0 | Анимированная водная поверхность без зависимостей кроме `engine_core`: `WaterSurface { center, size, subdiv_x, subdiv_z, amplitude, wavelength, speed }` — сумма 4 направленных синусоид (дисперсия `sqrt(g·k)`) с затуханием к бортам (`height_at`), нормали конечными разностями (`normal_at`), `mesh(t) -> engine_core::Mesh` (позиции, нормали, UV, треугольники против часовой сверху) — пересобирается по времени и загружается через `GpuRenderer::update_mesh`. В `renderer_gpu` материал 16 — вода (слой текстуры 11, глянец, френель, блики, анимация по времени в `cam_pos.w`). 5 unit-тестов. |
| `crates/sprite` (`kengai_sprite`) | 0.1.0 | Покадровая 2D-спрайт-анимация без зависимостей: `SpriteSheet` (сетка кадров → пиксельный rect и UV `[u0,v0,u1,v1]`), `Clip` (кадры листа, fps, `LoopMode::{Once, Loop, PingPong}`, события кадра `with_event(slot, id)`), `ClipPlayer` (детерминированное время, скорость, все пересечённые слоты и события даже при большом `dt`, удержание последнего кадра и `finished()` для Once), `SpriteStateMachine` (состояния → клипы, переходы по порядку: `Bool`/`NotBool`, одноразовые `Trigger`, `OnFinish`, `Always`, цепочки переходов за один `update`, расход неиспользованных триггеров, `force_state`, `reset`, `last_transition`, `validate`). 10 unit-тестов. |
| `crates/audio` (`kengai_audio`) | 0.5.0 | Аудио без зависимостей (чистый Rust, офлайн-рендер в буфер): `AudioClip` — декодер WAV из памяти/файла (RIFF/WAVE PCM 8/16/24/32-бит, IEEE float 32/64-бит, `WAVE_FORMAT_EXTENSIBLE`, пропуск лишних чанков, моно дублируется в стерео) и кодировщик `to_wav_pcm16`, синтез `sine`/`noise`; `AudioMixer` — до 64 голосов (старейший вытесняется), независимые частоты (линейный ресемплинг), скорость, цикл, equal-power pan, фейды in/out, `start_at`; шины `Bus::{Master, Music, Sfx, Voice}` с громкостью/мьютом; `crossfade_music`, пауза без сдвига позиции, sidechain-дакинг (`SidechainConfig`: source/target/amount/attack/release/hold, `duck_level`); `PlayParams` (`sfx`/`music`/`voice`/`with_looping`/`with_speed`/`with_start`), `VoiceId`, `play`/`play_sfx`/`play_music`/`play_voice`/`stop_voice`/`stop_bus`/`clear`, детерминированный `render(&mut [f32], frames)` (межкадровый буфер `[L, R]`, clamp −1..1); позиционные хелперы `distance_gain`, `pan_from_dir`, `spatial_params`; `db_to_linear`. Синтез SFX — модуль `synth`: `Wave::{Sine, Square, Triangle, Saw}`, `tone(freq_start, freq_end, seconds, sample_rate, amplitude, decay, wave)` (свип частоты — экспоненциальный при положительных частотах, экспоненциальное затухание `exp(-decay·t)`, линейный фейд ≤ 2.5 мс по краям, стерео), `noise_burst(seconds, sample_rate, amplitude, decay, seed, lowpass)` (детерминированный xorshift-шум с независимыми L/R каналами, однополюсный ФНЧ, затухание); безопасные крайние случаи (NaN/0/отрицательные аргументы). Вывод на устройство — модуль `output`: `open_output(Arc<Mutex<AudioMixer>>, rate)` / `AudioOutput` (поток рендерит блоки `BUFFER_FRAMES = 1024` стерео-кадра, до `BUFFER_COUNT = 3` буферов в очереди; `is_running`, `frames_written`, `buffers_written`, `last_error`, `stop`), `device_count()`, `backend_name()`, `pcm16_from_f32` — на Windows это `winmm` waveOut (16-бит стерео PCM, WAVE_MAPPER, опрос `WHDR_DONE` без колбэков), на других ОС заглушка (`null`, ошибка открытия); модуль `filter` (`Biquad`, `FilterKind`, `apply_filter`, `lowpass`/`highpass`/`bandpass` — RBJ-биквады direct form II transposed с клампами); модуль `effects` (`delay` — стерео-эхо с обратной связью до 4 повторов, `reverb` — комнатный ревербератор Шрёдера: 4 комб-фильтра + 2 all-pass на канал, `room_size`/`damping`/`mix`/`tail_secs`); 28 unit-тестов (+3 doc-теста). |
| `crates/runtime` (`kengai_runtime`) | 0.1.0 | Runtime-логика без зависимостей (без окна/winit — его даёт фронтенд): `FixedStep` — аккумулятор фиксированного шага (`from_hz`/`from_step`, `with_limits(max_frame, max_steps)`, `advance(dt) -> steps`, `alpha` для интерполяции рендера, `run(dt, f(dt, tick))`, `tick_count`/`dropped_ticks`/`last_steps`/`time()`, `reset`/`reset_all`; клип длинных кадров и отбрасывание просроченных тиков, эпсилон 1e-4 против f32-округления); `RawInput` (клавиши 256, мышь 8, кнопки геймпада 32, оси 8; `set_*`/`clear`, NaN→0, кламп осей); `InputCode`/`Binding` (`key`/`mouse`/`pad_button`/`pad_axis(axis, positive)`, `with_scale`/`with_deadzone`, `value` с мёртвой зоной 0.2, `conflicts_with` — ось с противоположным знаком не конфликтует); `InputMap` (`define`, `bind`, `rebind` с удалением конфликтующего бинда у другого действия, `unbind`, `clear_action`, `find_conflict`, `evaluate`); `ActionInput` (значения, `pressed`/`held`/`released` по порогу 0.5, `axis(neg, pos)`, авто-подстройка после ребинда); `WindowMode::{Windowed, BorderlessFullscreen, ExclusiveFullscreen}`, `RuntimeConfig` (`validate`, `fixed_step`, `toggle_fullscreen`, `parse_flag`/`apply_args`: `--windowed`/`--fullscreen`/`--exclusive`/`--vsync`/`--no-vsync`/`--width=N`/`--height=N`/`--hz=N`); `Runtime` (фасад: `new`/`new_checked`, `begin_frame`, `for_each_step(dt, raw, f)`, `pause_reset`, `alpha`, `sim_time`, `config`/`set_config`). 15 unit-тестов + 3 doc-теста. |
| `crates/physics2d` (`kengai_physics2d`) | 0.1.0 | Детерминированная 2D-физика платформера (X вправо, Y вверх, без зависимостей): `Vec2`, `Aabb`, `sweep_aabb` (Minkowski + slab-тест, не проваливается сквозь тонкие стены), `World2D` с коллайдерами `Solid` / `OneWay` (проход снизу, посадка сверху, drop-through) / `Trigger` (события входа/выхода в `World2D::events`), движущиеся платформы с переносом райдера (`velocity`), контроллер `Body2D` + `ControllerState` + `Controller2D` + `MoveInput`: разгон/трение по земле и в воздухе, гравитация, прыжок переменной высоты, coyote time, jump buffer, потолок/стены, детерминизм (бит-в-бит); контакт «гранью» (скольжение по полу/краю плитки) не считается ударом, sweep-запросы X/Y фильтруются по оси нормали (покой на платформе с пылью-проникновением не блокирует ходьбу). 14 unit-тестов. |
| `crates/kengai_physics` | 0.1.0 | **KengaAI Physics** — собственная детерминированная физика твёрдых тел без внешних зависимостей: `Sphere` / `Box` (OBB) / `Capsule` / `Plane`, SAT + мультиконтакт, последовательные импульсы (8 итераций), трение, демпфирование, сон, шаровые сочленения с порогом разрыва (ragdoll, отрыв конечностей), события контактов и разрывов, кинематические тела. 10 unit-тестов. |

### Прочие крейты workspace

| Крейт | Состояние |
|---|---|
| `crates/engine_ecs`, `crates/script_rhai`, `crates/input` | Компилируются (`cargo check`). |
| `crates/audio_rodio`, `crates/physics_rapier`, `crates/renderer_wgpu` | Устаревшие версии (написаны под старые API `rodio`/`rapier3d`/`wgpu 0.20`); требуют миграции на актуальные зависимости workspace. В NEPTUNE не используются (вместо них — `kengai_audio` — новый крейт без зависимостей, `kengai_physics` и `renderer_gpu`). |
| `demos/hello_kenga`, `demos/hello_2d`, `demos/engine_soft_demo`, `demos/kengaquest`, `demos/ecs_bench`, `demos/render_offscreen` | Компилируются (`cargo check`); `hello_kenga` — минимальный 3D-пример для нового проекта, `hello_2d` — минимальный 2D-пример (тайлмап, параллакс, атлас, спрайты `renderer_2d`, проверен запуском), `render_offscreen` — CPU-рендер сцены в PNG; `hello_platformer` и `hello_nightwatch` собираются в CI (`cargo build -p hello_platformer -p hello_nightwatch`). |

## Пример: физика (`kengai_physics`)

```rust
use kengai_physics::{Body, BodyKind, PhysicsWorld, Shape, V3};

let mut world = PhysicsWorld::new();
world.add_plane(V3::new(0.0, 1.0, 0.0), 0.0); // пол: y >= 0
let cube = world.add_body(
    Body::new(
        BodyKind::Dynamic,
        Shape::Box { half: V3::new(0.5, 0.5, 0.5) },
        V3::new(0.0, 3.0, 0.0),
    )
    .with_mass(2.0)
    .with_restitution(0.2)
    .with_friction(0.6),
);

world.step(1.0 / 60.0);
let body = &world.bodies[cube];
let (pos, rot) = (body.pos, body.rot);
```

Рагdoll-конечности и разрушаемые объекты — это обычные тела + `world.add_ball_joint(a, b, anchor_a, anchor_b, break_impulse)`; при превышении импульса сочленение рвётся и попадает в `world.broken_joints`.

## Пример: кадр через `renderer_gpu`

```rust
use engine_core::{Assets, Scene};
use renderer_gpu::{GpuConfig, GpuRenderer};

let mut gpu = GpuRenderer::new()?;               // adapter + device + queue (wgpu 29)
// scene/assets наполняются из asset_gltf или процедурно (engine_core::Scene::from_nodes)
let cfg = GpuConfig { quality: 2, ..GpuConfig::default() };
let frame_argb: &[u32] = gpu.render(&scene, &assets, /*district*/ 0, &sky_pixels, &cfg)?;
```

Полный рабочий пример интеграции всех крейтов — игра NEPTUNE: BELOW ZERO (отдельный репозиторий проекта).

## Пример: программный рендер (`renderer_soft`)

```rust
use renderer_soft::{render_scene_argb_over, RenderBuffers, RenderConfig};

let mut buffers = RenderBuffers::new();
let cfg = RenderConfig::default();
let mut out = vec![0u32; (w * h) as usize];
render_scene_argb_over(&scene, &assets, w, h, /*ssaa*/ 2, &background, &mut out, &mut buffers, &cfg);
```

## Что изменилось (интеграция NEPTUNE: BELOW ZERO)

- Runtime (фаза 41): новый крейт `kengai_runtime` (15 тестов + 3 doc-теста, без зависимостей) — фиксированный шаг `FixedStep` (аккумулятор, alpha, лимиты и отброшенные тики), action-ввод `RawInput`/`Binding`/`InputMap`/`ActionInput` (мёртвые зоны, `pressed`/`held`/`released`, `axis`, ремап с разрешением конфликтов), конфиг `RuntimeConfig`/`WindowMode` (валидация, флаги, fullscreen-toggle) и фасад `Runtime` (`begin_frame`/`for_each_step`/`pause_reset`). Все 14 логических крейтов — **113/113**. В NEPTUNE: мировая карта 6 островов на `[M]` (Tab переключает вид, стрелки/WASD выбирают остров, Enter — быстрый перелёт 25 кр. с теми же ограничениями, что в смартфоне), `--maptest` расширен.
- Аудио-эффекты (фаза 48): `kengai_audio` 0.5.0 — модуль `effects`: `delay(clip, delay_secs, feedback, mix)` (4 повтора, правый канал +`sr/3000` кадров, хвост `4·delay_frames`) и `reverb(clip, room_size, damping, mix, tail_secs)` (Шрёдер: комбы 1116/1188/1277/1356 и all-pass 556/441 при 44.1 кГц, правый канал +23, затухание в петле, хвост `tail_secs`); клампы и защита от нечисловых аргументов; +4 unit-теста (итого 28; все 14 крейтов — 123/123); в `hello_nightwatch` звук v3.3: реверб грома/лашей/шторма/аккорда добычи/босса, эхо лашей, фейд-аут 0,15 с (RMS −18,5 dBFS).
- Аудио-фильтры (фаза 47): `kengai_audio` 0.4.0 — модуль `filter`: `Biquad` (RBJ, direct form II transposed: ФНЧ/ФВЧ/полосовой, клампы частоты 10..0.45·sr и Q 0.1..10, нечисловые аргументы → дефолты), `apply_filter`, `lowpass`/`highpass` (Баттерворт), `bandpass(center, q)`; +4 unit-теста (итого 24; все 14 крейтов — 119/119); в `hello_nightwatch` звук пересобран на фильтрах (82 события, RMS −18,4 dBFS = как у референса, суб/бас 52 %).
- Аудио-SFX (фаза 40): `kengai_audio` 0.3.0 — модуль `synth` (`tone`, `noise_burst`, `Wave`: свип-осциллятор и фильтрованный шум с экспоненциальным затуханием, детерминированные, без ассетов), +3 unit-теста (итого 20; все 13 логических крейтов — 98/98). В NEPTUNE: SFX-банк `game/src/sfx.rs` на шине Sfx (выстрел, попадание, взрыв, урон, удар, награда, UI — 7 видов, 11 слоёв, кулдаун на вид), громкость радио и эффектов в настройках смартфона (шаг 25 %, сохраняется в сейве, старые сейвы получают 100 % / 75 %), самопроверка `--settingstest` (30/0), `--audiotest` 196/0.
- Аудио-вывод (фаза 39): `kengai_audio` 0.2.0 — модуль `output` (Windows `winmm` waveOut: поток-стример `AudioOutput`, блоки по 1024 стерео-кадра, 3 буфера в очереди, `open_output`/`device_count`/`backend_name`/`pcm16_from_f32`, на других ОС заглушка), +3 unit-теста (итого 17; все 13 логических крейтов — 95/95). В NEPTUNE радио переведено на `kengai_audio` + waveOut: 16 встроенных WAV декодируются из памяти (без временных файлов), смена станции — кроссфейд 0.35 с, реплики NPC приглушают музыку через sidechain (0.4) вместо остановки, `--audiotest` 156/0 (включая реальный вывод: 3 устройства, 8192 кадра за 8 буферов, стоп без ошибок).
- Аудио (фаза 38): новый крейт `kengai_audio` (14 тестов, без зависимостей) — WAV-декодер (PCM 8/16/24/32, float 32/64, EXTENSIBLE) и кодировщик PCM16, микшер до 64 голосов с независимыми частотами/скоростью/циклом/equal-power pan/фейдами, четыре шины (Master/Music/Sfx/Voice) с громкостью и мьютом, кроссфейд музыки, пауза без сдвига позиции, sidechain-дакинг (Voice → Music), позиционные хелперы (`distance_gain`/`pan_from_dir`/`spatial_params`), детерминированный `render` в стерео-буфер; вывод на устройство остаётся хосту. В NEPTUNE: зависимость `kengai_audio`, самопроверка `--audiotest` (декодирование всех 16 `assets/radio/radio_XX.wav`, шины/мьют, кроссфейд, дакинг, позиционный звук, детерминизм, roundtrip PCM16); в регресс-скриптах `audiotest` добавлен (консоль 21 тест, silent 20, soak 25 прогонов).
- `engine_core`: добавлены поля скиннинга — `Node.skin`, `Scene::skin_roots`, `Scene::skin_palettes`, `Mesh::joints`, `Mesh::weights`, конструктор `Scene::from_nodes`, учёт скиннинга в оценке размера меша. **Совместимость:** если вы создаёте `Node { .. }` / `Mesh { .. }` структуральными литералами, добавьте `skin: None` и `joints: Vec::new(), weights: Vec::new()` (пример — `demos/kengaquest`).
- `renderer_soft 0.2.0`: LUT-преобразования sRGB, `RenderConfig` (туман/дальность отсечения), рендер поверх фона (`render_scene_argb_over`), ускорение; старые функции сохранены как обёртки.
- `asset_gltf`: загрузка скелетов и весов вершин (`LoadedJoint`, `LoadedSkin`, `GltfPart`).
- `renderer_gpu`: новый крейт (выделен из рендера NEPTUNE): исправлен порядок поворотов камеры (`apply_rot`: pitch→yaw, unit-тест `camera_basis_matches_yaw_pitch_convention`), блит UI `UiBlit::draw(..., target_w, target_h)` вписывает кадр 1280×720 в любой surface без растяжения и обрезки текста.
- `renderer_gpu` (фаза 26): динамические точечные источники света (до 16: `GpuConfig.point_lights: Vec<PointLight>` — позиция, линейный цвет, интенсивность, радиус; диффуз + блик с квадратичным затуханием в forward-шейдере), SSAO по буферу глубины в финальном посте (`GpuConfig.ssao`, `ssao_radius`, 10 тапов, реконструкция мира через `inv_view_proj`, небо исключено), рендер-side LOD-отсечение мелких инстансов на дистанции (`GpuConfig.lod_cull`, поле `last_lod_culled`), юнит-тесты `matrix_inverse_roundtrip_and_unproject` и `frame_ubo_layout_matches_wgsl`.
- `kengai_physics`: новый крейт — собственная физика вместо `physics_rapier`.
- `scene_editor` (фаза 27): новый крейт — ядро встроенного редактора сцен (камера, пикинг лучом, трансформации с привязкой, undo/redo, дубль/удаление, строгая загрузка/сохранение JSON сцены). Хост-интерфейс (F2 / `--editor`) живёт в игре.
- `scene_editor` (фаза 30): расширение — гизмо мышью (наведение/захват осей X/Y/Z в экранных пикселях, дельта вдоль мировой оси через ближайшую точку луча, привязка Move/Rotate/Scale), иерархия сцены depth-first (`hierarchy`, `hierarchy_neighbor`), встроенный каталог из 8 префабов с уникальными id в стиле рендера (`builtin_prefabs`, `prefab_node`, `add_prefab`), `project_screen`/`ray_plane_y`, `SceneWatcher` для горячей перезагрузки; 9 unit-тестов.
- `animation` и `kengai_cloth` (фаза 28): новые крейты — рантайм скелетной анимации (сэмплирование, кроссфейд-микшер, граф состояний) и verlet-ткань (сетка с ограничениями, ветром, коллайдерами и генерацией меша). `renderer_gpu::update_mesh(name, mesh)` переиспользует буферы через `write_buffer` для динамических мешей.
- Экосистема (фаза 29): `docs/` (старт, архитектура, cookbook, roadmap, contributing, changelog), минимальный пример `demos/hello_kenga`, починен `demos/render_offscreen` (`image`/`serde`/`serde_json`), CI `.github/workflows/ci.yml`, README с разделом «Документация».
- Импорт glTF-анимаций (фаза 31): `asset_gltf` читает `animations` (LINEAR/STEP/CUBICSPLINE → линейные эйлеровы ключи 30 Гц, `quat_to_euler`/`euler_to_quat` в порядке рендера, `to_clip`/`animation_clips`), 4 unit-теста (CI теперь гоняет и `asset_gltf`); в игре NEPTUNE герой, пешеходы и NPC переведены на клипы `idle/walk/run/ride/wave` из `char_anims.glb` (генератор `tools/gen_anim_glb.py`), сэмплирование через `animation::eval_clip`.
- 2D-слой (фаза 34; 0.2.0 — поворот квадов и аддитивный блендинг; 0.3.0 — HDR-таргет `Rgba16Float`, `PostSettings`/`Config2D.post`: bloom + ACES-тонмаппинг, 7 тестов): новый крейт `renderer_2d` (ортокамера, PNG-атласы, тайлмапы с отсечением, параллакс, батчинг по текстурам, виртуальное разрешение + letterbox, readback) и демо `demos/hello_2d` (пиксель-арт сцена 640×360 → 1280×720: фон-параллакс, тайлмап 22×12, герой, слизни, искры, башня; `reports/hello_2d.png` в NEPTUNE); CI гоняет тесты `renderer_2d` и собирает `hello_2d`.
- Частицы и декали (фаза 33): новые крейты `kengai_particles` (CPU-пул, детерминированный `burst`, гравитация/сопротивление, интерполяция размера/цвета; 4 теста) и `kengai_decals` (кольцевой буфер, `tangent_basis`, углы квада; 3 теста); `renderer_gpu` — FX-проход `fx.wgsl` (аддитивные билборды частиц и alpha-декали, `set_particles`/`set_decals`, `last_particles`/`last_decals`); CI гоняет тесты новых крейтов. В NEPTUNE: `game/src/fx.rs` (взрывы машин, вспышки дула, искры урона, выхлоп скутера, подпалины-декали), `--fxtest` 20/0.
- Спрайт-анимация и 2D-платформер (фаза 37): новый крейт `kengai_sprite` (10 тестов) — `SpriteSheet` (UV/пиксельные rect кадров), `Clip` (Once/Loop/PingPong, fps, события кадра), `ClipPlayer` (детерминированный просмотр, события при больших `dt`), `SpriteStateMachine` (Bool/NotBool/Trigger/OnFinish/Always, приоритет, цепочки, одноразовые триггеры); пример `demos/hello_platformer` (36×12 тайлов, скриптовый герой на 586 шагов 60 Гц: прыжок на one-way платформу, чекпоинт-триггер + attack-клип с событием hit, спуск, прыжок на движущийся лифт, подъём на уступ, финиш; рендер 640×360 → 1280×720 nearest ×2, 144 квада, 3 батча, 1.30 мс; кадры `reports/hello_platformer/shot_*.png` в NEPTUNE); `kengai_physics2d` 14 тестов (исправлены скольжение по ребру и блокировка ходьбы пылью-проникновением на платформе); CI собирает `hello_platformer`. В NEPTUNE: кэш статического слоя миникарты (RefCell-кэш по району/размеру: статика рисуется один раз, каждый кадр — блит + динамические метки; `--maptest` 41/0).
- 2D-физика (фаза 36): новый крейт `kengai_physics2d` (12 тестов) — `Vec2`/`Aabb`/`sweep_aabb` (Minkowski expansion + slab-тест, контактная точка и нормаль), `World2D` с коллайдерами `Solid`/`OneWay`/`Trigger`, движущиеся платформы с переносом райдера, платформенный контроллер (`Body2D`, `ControllerState`, `Controller2D`, `MoveInput`: разгон/трение, гравитация, прыжок переменной высоты, coyote time, jump buffer, drop-through, флаги стен/потолка), события триггеров enter/exit, детерминизм; CI гоняет `-p kengai_physics2d`. В NEPTUNE: миникарта с навигатором и метками (HUD + полноэкранная карта по `M`, `--maptest` 37/0).
- Вода, SSR и атлас частиц (фаза 35): новый крейт `kengai_water` (анимированная водная поверхность: `height_at`, `normal_at`, `mesh(t)`, 5 тестов); `renderer_gpu` — материал 16 «вода» (слой 11, френель, блики, течение по времени в `cam_pos.w`), экранные отражения SSR в `post.wgsl::fs_final` (нормали из глубины, только восходящие поверхности `n.y > 0.55`, 24 шага луча до `ssr_radius`, затухание у края экрана и по френелю; `GpuConfig::ssr`/`ssr_radius`, `post_params = [ssao, ssao_radius, ssr, ssr_radius]`), атлас частиц (`FxTexture`, `set_particle_atlas(tex, cols, rows)`, `particle_atlas()`, `ParticleInstance::cell`; `fx.wgsl` сэмплирует ячейку атласа через bindings 1/2, по умолчанию 1×1 белая текстура и процедурный спрайт); `kengai_particles` — `Particle::cell`, `with_cell`, `burst_cell` (5 тестов); `renderer_gpu` 4 теста (`fx_layout_and_post_params`). В NEPTUNE: 2 бассейна в каждом районе (парковые бассейны с каменным бортиком, подсветкой, коллайдером; динамические меши `water_<di>_<wi>_dyn`), атлас `assets/fx_atlas.png` 4×4 (256×256, генератор `tools/gen_fx_atlas.py`) в ячейках взрывов/дыма/дула/искр/выхлопа, `--fxtest` 34/0 (SSR A/B и анимация воды на GPU), `NEPTUNE_SSR`/`NEPTUNE_SSR_RADIUS`/`NEPTUNE_WATER_SHOT`/`NEPTUNE_WATER_SHOT_OFF`.
- Слои анимации (фаза 32): `animation::eval_layers` + `AnimLayer { clip, time, weight }` — Set-дорожки слоя блендят текущую позу к цели по весу, Add-дорожки добавляют `weight * value`; 6 unit-тестов. В NEPTUNE оставшиеся оверлеи героя и NPC (aim + pitch-рампы aim_up/aim_down, reload, fire, recoil_aim, hit, knock, talk, wave) перенесены в клипы-слои `char_anims.glb` (14 клипов, 319 496 байт), процедурные веса и look-at головы NPC остались в игре.

## Структура репозитория

- `crates/` — крейты движка (см. таблицы выше)
- `docs/` — документация: старт, архитектура, cookbook, roadmap, contributing, changelog
- `demos/hello_kenga` — минимальный 3D-пример (основа для нового проекта: `docs/GETTING_STARTED.md`)
- `demos/hello_2d` — минимальный 2D-пример: тайлмап + параллакс + атлас + спрайты на `renderer_2d`
- `demos/hello_platformer` — 2D-платформер: `renderer_2d` + `kengai_physics2d` + `kengai_sprite` (36×12 тайлов, one-way платформа, движущийся лифт, триггеры, state machine героя; ассеты — `demos/hello_platformer/gen_assets.py`)
- `demos/hello_nightwatch` — срез «ночной дозор» (арт-цель следующей игры по референсу заказчика), v3.9: `renderer_2d` 0.4.0, `kengai_assets2d` 0.1.0, `kengai_shell` 0.1.0, `kengai_audio` 0.5.0 (HDR + bloom + ACES, поворот квадов, аддитивный блендинг) + `kengai_audio` 0.5.0, 9,6 с при 60 Гц без окна, три сцены с жёсткими стыками как в референсе: улица (герой против 5 оборотней: AI-позы героя idle/cast/slash/hit, werewolf idle/walk/lunge/dead, «White Lash» и «Chain Storm» с цепными молниями, вращающийся хлыст, полумесяц клинка), интерьер (оранжевый луч добычи «Inquisition Blade», панель «MAGICAL ANOMALY») и босс «ALPHA GHOUL» (альфа-оборотень, полоса HP, удар по полу с кольцами ударной волны, пылью, искрами, тряской; герой в стойке guard, 56 % HP, рёв). Арт: AI-пластина улицы и AI-герой (локальный SDXL RealVisXL V5.0 Lightning), AI-набор анимаций NightWatch (`D:\NightWatch\assets\sprites\ai`, манифест `assets/anim_manifest.json`, разбираемый `kengai_assets2d` при старте — тайминги и движение берутся из него, а не из констант: частоты 5.9 к/с, hold 0.30/0.36/0.24 с, bob, scale pulse 1.14/0.90, hit 1+0.22·flash, death squash/sink/rotate 0.38 с), интерьер — `blender/blender_interior.py`, атлас эффектов/HUD/панель — `gen_assets.py` + `gen_ui_v3.py`; офлайн-звук 9,7 с (82 события, delay/reverb) в WAV PCM16; 10 ключевых кадров — `HELLO_NIGHTWATCH_SHOTS=<dir>`, звук — `HELLO_NIGHTWATCH_AUDIO=<file.wav>`; `--play` — интерактивный эпизод в окне 1280×720 через `kengai_shell` (WASD — движение, мышь — прицел, ЛКМ/F — выстрел, Пробел — щит, Shift/E — рывок, P — пауза, R — рестарт, F11 — фуллскрин, Esc — выход; две волны оборотней и альфа-босс, HP/мана, победа/поражение, камера за героем; живой звук через `kengai_audio` + waveOut: зацикленный дождь без щелчка, пэд, 11 SFX/стингов по событиям, кроссфейд при победе/поражении, пауза микшера); `--autotest [--frames N]` — headless-бот с детерминированным реплеем и проверкой хешей состояния
- `demos/` — другие примеры: `kengaquest` (мини-игра на `engine_core` + `renderer_soft`), `engine_soft_demo`, `ecs_bench`, `render_offscreen`
- `.github/workflows/ci.yml` — CI: check + unit-тесты логических крейтов + сборка примеров
- `studio/` — нативное приложение-редактор (`kenga_studio`, `wry`/`tao`)
- `assets/`, `screenshots/` — ресурсы и материалы
- `app/`, `components/`, `public/`, `styles/` — веб-витрина движка (Next.js)

## Лицензия

MIT — см. [LICENSE](LICENSE).
