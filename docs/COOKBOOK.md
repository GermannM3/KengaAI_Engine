# Cookbook: рецепты кода

Все примеры компилируются в составе workspace-крейтов; полный рабочий минимум —
[`demos/hello_kenga`](../demos/hello_kenga/src/main.rs).

## 1. Сцена из кода и один кадр

```rust
use engine_core::{Assets, Node, Scene};
use renderer_gpu::{GpuConfig, GpuRenderer, PointLight, OUT_W, OUT_H};

let mut assets = Assets::default();
assets.meshes.insert("cube".into(), cube_mesh()); // Mesh { positions, indices, normals, uvs, .. }

let scene = Scene::from_nodes(vec![
    Node { id: "root".into(), name: "root".into(), parent: None, t: [0.0; 3], r: [0.0; 3],
           s: [1.0; 3], mesh: None, mesh_ref: None, skin: None },
    Node { id: "camera".into(), name: "camera".into(), parent: None, t: [4.0, 3.0, 6.0],
           r: [-0.39, 0.588, 0.0], s: [1.0; 3], mesh: None, mesh_ref: None, skin: None },
    Node { id: "light".into(), name: "light".into(), parent: None, t: [0.0, 30.0, 0.0],
           r: [-0.8, 0.5, 0.0], s: [1.0; 3], mesh: None, mesh_ref: None, skin: None },
    Node { id: "K1_d06030_cube_1".into(), name: "cube".into(), parent: None, t: [0.0, 0.4, 0.0],
           r: [0.0, 0.6, 0.0], s: [1.4; 3], mesh: Some("cube".into()), mesh_ref: None, skin: None },
]);

let sky_pixels = vec![0xFF20_3A5Au32; (OUT_W * OUT_H) as usize];
let cfg = GpuConfig::default();
let mut gpu = GpuRenderer::new()?;
let frame_argb: &[u32] = gpu.render(&scene, &assets, /*district*/ 0, &sky_pixels, &cfg)?;
```

Стиль материала задаётся в `Node.id`: `K<mat>_<rrggbb>_<name>_<uid>` (материалы 0–15: палуба,
корпус, стекло, неон, дорога, эмиссия, ткань, металл и т.д.).

## 2. Загрузка GLB/GLTF

```rust
let loaded = asset_gltf::load_gltf_from_path("model.glb")?;
for (name, mesh) in loaded.meshes { assets.meshes.insert(name, mesh); }
for (i, part) in loaded.parts.iter().enumerate() {
    // part.mesh — ключ в loaded.meshes, part.material / base_color / metallic / roughness
}
```

Скелеты: `loaded.skins` (`joints`, `inverse_binds`) — см. как это делает игра NEPTUNE
(`models.rs`, `world.rs`: `add_gltf_skinned`, палитра костей в `Scene::skin_palettes`).

Анимации: `loaded.animations` — `LoadedAnimation { name, length, tracks }`; ключи уже в формате
движка (30 Гц, эйлеры порядка рендера, STEP/CUBICSPLINE пересэмплированы). `to_clip` собирает
`AnimationClip` (node_id = имя узла или результат `resolve`):

```rust
for a in &loaded.animations {
    let clip = a.to_clip(a.name.clone(), /*looping*/ true, |_idx, node| node.to_string());
    // node_id = имя кости скелета; сэмплировать: animation::eval_clip(&clip, t, &rest_trs, &name_to_bone)
}
```

## 3. Свет, SSAO, LOD, динамический меш

```rust
let cfg = GpuConfig {
    point_lights: vec![PointLight { pos: [1.6, 1.6, 1.3], color: [0.4, 0.95, 1.0], intensity: 6.0, radius: 8.0 }],
    ssao: 0.55,          // 0 = выключить
    ssao_radius: 0.85,   // метры
    ssr: 0.7,            // экранные отражения (0 = выключить)
    ssr_radius: 12.0,    // дальность марша отражённого луча, метры
    time: 0.0,           // время кадра, сек (анимация воды в шейдере)
    lod_cull: true,
    ..GpuConfig::default()
};
// Динамическая геометрия (ткань и т.п.): topology постоянна — буферы переиспользуются.
gpu.update_mesh("cloak", &cloth.mesh());
```

## 4. Физика: ящик на плоскости и ragdoll-сустав

```rust
use kengai_physics::{Body, BodyKind, PhysicsWorld, Shape, V3};
let mut world = PhysicsWorld::new();
world.add_plane(V3::new(0.0, 1.0, 0.0), 0.0);
let cube = world.add_body(
    Body::new(BodyKind::Dynamic, Shape::Box { half: V3::new(0.5, 0.5, 0.5) }, V3::new(0.0, 3.0, 0.0))
        .with_mass(2.0).with_restitution(0.2).with_friction(0.6),
);
world.step(1.0 / 60.0);
// Сочленение с порогом разрыва:
let j = world.add_ball_joint(a, b, anchor_a, anchor_b, /*break_impulse*/ 12.0);
```

## 5. Анимация: клип, кроссфейд, граф состояний

```rust
use animation::{AnimGraph, AnimPath, AnimationClip, AnimationTrack, BlendMode, KeyframeVec3};
let clip = |keys: Vec<KeyframeVec3>| AnimationClip {
    name: "clip".into(), length: 1.0, looping: true,
    tracks: vec![AnimationTrack { node_id: "arm".into(), path: AnimPath::T, mode: BlendMode::Set, keys }],
};
let mut graph = AnimGraph::new("idle", clip(vec![KeyframeVec3 { t: 0.0, v: [0.0; 3] }]), true, 1.0);
graph.add_state("run", clip(vec![KeyframeVec3 { t: 0.0, v: [2.0, 0.0, 0.0] }]), true, 1.0);
graph.add_transition("idle", "run", /*fade*/ 0.25, /*exit_time*/ None, /*trigger*/ Some("go"));

graph.set_trigger("go");
graph.update(dt);                       // -> Some(("idle", "run")) уже с кроссфейдом
let index = animation::scene_index(&scene);
let base = animation::scene_base(&scene);
let pose = graph.sample(&base, &index);
animation::apply_pose(&mut scene, &index, &pose);
```

Взвешенные слои поверх базовой позы (`Set` — override-блендинг к цели по весу, `Add` —
аддитивно `weight * value`; вес 0 — no-op):

```rust
use animation::{eval_layers, AnimLayer};
let layers = [
    AnimLayer { clip: &aim_clip, time: 0.0, weight: 0.8 },   // Set-дорожки рук + Add-дорожки корпуса
    AnimLayer { clip: &pitch_clip, time: 0.4, weight: 0.8 }, // Add-рампы наклона от pitch
    AnimLayer { clip: &recoil_clip, time: 0.0, weight: 0.5 }, // Add-отдача
];
let posed = eval_layers(&rest_trs, &name_to_bone, &layers);
```

## 6. Ткань

```rust
use kengai_cloth::{Cloth, ClothConfig};
let mut cloth = Cloth::new(ClothConfig::default()); // 7×10, spacing 0.085
let anchors: Vec<[f32; 3]> = /* точки на плечах */;
cloth.step(dt, &anchors, /*wind*/ [0.6, 0.0, 0.2], &[/*(center, radius)*/ ([0.0, 1.0, 0.0], 0.34)], /*floor*/ 0.03);
let mesh = cloth.mesh();
```

## 7. Редактор сцен и JSON

```rust
use scene_editor::{EditorState, FlyCamera, Mode};

let mut ed = EditorState::new();
ed.snap_on = true;                                  // 0.5 м / 15° / 0.1
let hit = ed.pick(&scene, &assets, cam_eye, cam_rot, 60.0, [1280.0, 720.0], [mx, my]);
if let Some(i) = hit { ed.selected = Some(i); }
ed.snap_step_selected(&mut scene, Mode::Move, /*axis X*/ 0, /*dir*/ 1.0);
let _ = ed.undo(&mut scene);
let n = scene_editor::save_scene(&scene, "saves/scene.json")?;
let _ = scene_editor::load_scene(&mut scene, "saves/scene.json")?;
```

`FlyCamera { pos, yaw, pitch, speed }` — `look(dx, dy, sens)`, `advance(fwd, strafe, up, fast, dt)`,
`sync_to_scene(&mut scene)` пишет узел `camera`.

## 8. Гизмо, иерархия, префабы, горячая перезагрузка

```rust
use scene_editor::{builtin_prefabs, gizmo_drag_delta, gizmo_pick, hierarchy, SceneWatcher};

// Pivot выбранного узла и длина осей по дистанции до камеры.
let origin = scene.world_pos(sel);
let len = scene_editor::gizmo_len(dist(cam_eye, origin));
// Наведение/захват оси под курсором (0=X, 1=Y, 2=Z), порог 14 px.
if let Some(axis) = gizmo_pick(cam_eye, cam_rot, 60.0, [1280.0, 720.0], [mx, my], origin, len, 14.0) {
    // Дельта вдоль оси от точки захвата до текущего курсора (с привязкой).
    let d = gizmo_drag_delta(cam_eye, cam_rot, 60.0, [1280.0, 720.0], origin, axis, len,
                             Mode::Move, start_mouse, [mx, my], /*snap_on*/ true, &ed.snap);
    let tr = scene_editor::apply_delta(&before, Mode::Move, axis, d.unwrap_or(0.0));
    ed.preview_selected(&mut scene, tr);
    // ... на отпускании ЛКМ: ed.commit_selected(&scene, before)
}

// Иерархия depth-first: строки с depth/has_children; Tab / - = листают выбор.
let rows = hierarchy(&scene);
let next = scene_editor::hierarchy_neighbor(&rows, ed.selected, 1);

// Префаб из встроенного каталога — поставить на землю (y = 0), undo-шаг Op::Add.
let prefab = &builtin_prefabs()[0];
let idx = ed.add_prefab(&mut scene, prefab, [2.0, 0.0, 5.0]);

// Горячая перезагрузка: watcher возвращает true один раз на изменение файла.
let mut watcher = SceneWatcher::new("saves/scene.json");
if watcher.poll() {
    let n = scene_editor::load_scene(&mut scene, "saves/scene.json")?;
    ed.reset_history();
}
```

## 9. Платформенный слой

```rust
// В игре (platform.rs): динамическая загрузка XInput/Steam API с заглушками для не-Windows.
let lib = platform::load_library("xinput1_4.dll");        // null на не-Windows / если DLL нет
if !lib.is_null() {
    let p = unsafe { platform::proc_address(lib, "XInputGetState") };
    // transmute к fn-указателю и вызов...
}
```

## 10. Частицы и декали

```rust
use kengai_particles::{Particle, ParticleSystem};
use kengai_decals::{Decal, DecalStore};

let mut particles = ParticleSystem::new(512);
particles.set_seed(12345); // детерминированный burst
particles.burst([0.0, 1.0, 0.0], 40, 3.0, 10.0, 0.4, 1.1, 0.22, 0.02,
                [1.0, 0.72, 0.25, 1.0], [1.0, 0.18, 0.04, 0.0], -9.0, 1.1);
particles.emit(Particle::new([0.0; 3], [0.0, 2.0, 0.0], 0.6, 0.1, 0.0,
                             [0.4, 0.9, 1.0, 1.0], [0.2, 0.4, 0.5, 0.0]).with_drag(1.5));
particles.update(dt);
let inst = particles.instances(); // { pos, size, color }

let mut decals = DecalStore::new(64);
decals.add(Decal::new([0.0, 0.02, 0.0], [0.0, 1.0, 0.0], 3.2, [0.02, 0.02, 0.03, 0.82]));

// Атлас частиц: RGBA8-пиксели, сетка cols×rows (например, 4×4 ячейки 64×64).
let atlas = image::load_from_memory(include_bytes!("fx_atlas.png"))?.to_rgba8();
gpu.set_particle_atlas(&renderer_gpu::FxTexture { width: atlas.width(), height: atlas.height(), rgba: atlas.into_raw() }, 4, 4)?;
// Ячейки: burst_cell(..., cell) или Particle::with_cell(cell); u16::MAX = процедурный спрайт.
particles.burst_cell([0.0, 1.0, 0.0], 42, 3.0, 10.0, 0.45, 1.15, 0.22, 0.02,
                     [1.0, 0.72, 0.25, 1.0], [1.0, 0.18, 0.04, 0.0], -9.0, 1.1, 3 /* flame */);
let pinst: Vec<renderer_gpu::ParticleInstance> = particles.instances().iter()
    .map(|p| renderer_gpu::ParticleInstance { pos: p.pos, size: p.size, color: p.color, cell: p.cell }).collect();

// renderer_gpu: аддитивные билборды + alpha-декали в FX-проходе
gpu.set_particles(&pinst);
gpu.set_decals(&decals.iter().map(|d| renderer_gpu::DecalInstance { pos: d.pos, normal: d.normal, size: d.size, color: d.color }).collect::<Vec<_>>());
```

## 11. 2D-сцена (`renderer_2d`)

```rust
use renderer_2d::{Atlas, Camera2D, Config2D, DrawList, FilterMode, Rect, Renderer2D, TileMap};

let atlas = Atlas::from_grid_png(include_bytes!("atlas.png"), 16, 16)?;
let mut r = Renderer2D::new()?;
let atlas_tex = r.create_texture(&atlas.texture);
let camera = Camera2D::new([300.0, 186.0], 1.0); // центр мира, zoom 1: 1 юнит = 1 виртуальный пиксель

let mut draw = DrawList::new();
// Параллакс-фон: parallax 0.15 — движется медленнее мира; 0 — прибит к экрану, 1 — мир.
draw.push_texture(bg_tex, Rect::new(-24.0, -14.0, 688.0, 388.0), [1.0; 4], [0.15, 0.10], -10.0);
// Тайлмап с отсечением по видимой области (0 = пусто, v > 0 = регион атласа v).
draw.push_tilemap(atlas_tex, &atlas, &map, [32.0, 32.0], [0.0, 40.0], &camera,
                  [640.0, 360.0], [1.0, 1.0], [1.0; 4], 0.0);
// Спрайт из атласа (тайл 8) с tint и z-порядком.
draw.push_atlas_tile(atlas_tex, &atlas, 8, Rect::new(128.0, 232.0, 32.0, 32.0), [1.0; 4], [1.0, 1.0], 2.0);

let cfg = Config2D { virtual_size: [640, 360], output_size: [1280, 720],
                     filter: FilterMode::Nearest, integer_scale: true, clear: [0.02, 0.03, 0.08, 1.0] };
let pixels: &[u32] = r.render(&draw, &camera, &cfg)?; // ARGB 1280×720
```

## 12. Вода и SSR (`kengai_water` + материал 16)

```rust
use kengai_water::WaterSurface;

// Бассейн 5.4×3.4 м: центр = [x, уровень воды, z], размер = [по X, по Z].
let water = WaterSurface::new([24.5, 0.30, 14.5], [5.4, 3.4])
    .with_grid(22, 14)           // сетка ячеек
    .with_waves(0.06, 1.8, 1.0); // амплитуда (м), длина волны (м), скорость
// Меш в Assets под именем, которое указано в узле со стилем G16_<rrggbb>_<name>_<uid>
// (G = mesh-UV; материал 16 = вода: слой 11, глянец, френель, блики, SSR).
assets.meshes.insert("pool_dyn".into(), water.mesh(0.0));
// Каждый тик: пересобрать меш по времени и загрузить в GPU (переиспользует VB/IB).
assets.meshes.insert("pool_dyn".into(), water.mesh(t));
gpu.update_mesh("pool_dyn", assets.meshes.get("pool_dyn").unwrap());

// Кадр: время для анимации бликов/течения + экранные отражения.
let cfg = GpuConfig { ssr: 0.7, ssr_radius: 12.0, time: t, ..GpuConfig::default() };
```

SSR включается только на восходящих поверхностях (нормаль из глубины, `n.y > 0.55`) и
работает по буферу глубины: отражённый луч идёт 24 шагами до `ssr_radius`, поэтому вода,
глянцевые панели и мокрый пол получают отражения сцены без второго прохода. `ssr = 0`
выключает эффект (в NEPTUNE — `NEPTUNE_SSR=0`, радиус — `NEPTUNE_SSR_RADIUS`).

## 13. Свой 3D-конвейер post-эффектов

`post.wgsl` — отдельный шейдер с fullscreen-треугольником (`vs_full`) и общим `PostFrame`
(тот же `FrameUbo`, 864 байта): `world_from_uv(uv, depth)` восстанавливает мировую точку через
`inv_view_proj`, `surface_normal` — нормаль из 4 соседних текселей глубины, `ssr_at` — марш
отражения. По этому же шаблону добавляются новые эффекты (например, SSR на half-res или
отражения для других материалов с маской).

## 14. Аудио: WAV, микшер, шины, кроссфейд и дакинг (`kengai_audio`)

```rust
use std::sync::Arc;
use kengai_audio::*;

// WAV из файла: PCM 8/16/24/32, float 32/64, EXTENSIBLE; моно → стерео.
let radio = Arc::new(AudioClip::from_wav_file("assets/radio/radio_00.wav")?);
let voice_line = Arc::new(AudioClip::from_wav_file("assets/radio/radio_05.wav")?);
let sfx = Arc::new(AudioClip::sine(660.0, 0.15, 44100, 0.4)); // или from_stereo / noise

let mut mixer = AudioMixer::new(44100); // частота вывода (ресемплинг линейный)
mixer.set_bus_volume(Bus::Music, 0.6);
mixer.set_bus_volume(Bus::Voice, 1.0);
// Дакинг: пока играет голос на шине Voice, музыка падает до 40 % (amount 0.6).
mixer.set_sidechain(Some(SidechainConfig {
    source: Bus::Voice,
    target: Bus::Music,
    amount: 0.6,
    attack: 0.02,
    release: 0.35,
    hold: 0.15,
}));

let music_id = mixer.play_music(radio.clone(), 0.8, 0.4); // цикл + fade-in 0.4 с
let params = spatial_params([10.0, 0.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0], 2.0, 30.0, 1.0, Bus::Sfx);
mixer.play(sfx.clone(), params); // затухание по дистанции + pan вправо
mixer.play_voice(voice_line.clone(), 1.0);

// Смена трека с кроссфейдом; None — просто погасить музыку.
mixer.crossfade_music(Some(radio.clone()), 0.8, 0.8);

// Без устройства: отдать буфер вручную (тесты, серверный рендер, свой бэкенд).
let mut buf = vec![0.0f32; 512 * 2]; // 512 стерео-кадров, interleaved [L, R]
mixer.render(&mut buf, 512);
// mixer.set_paused(true) — тишина без сдвига позиций; mixer.stop_voice(music_id, 0.3);

// С реальным устройством (Windows: winmm waveOut; на других ОС open_output вернёт ошибку):
let mixer = std::sync::Arc::new(std::sync::Mutex::new(mixer));
let out = kengai_audio::open_output(mixer.clone(), 44100)?; // поток сам рендерит блоки по 1024 кадра
// ... игра меняет микшер в любой момент: mixer.lock().unwrap().play(...), crossfade_music, ducking ...
std::thread::sleep(std::time::Duration::from_secs(2));
println!("кадров в устройство: {}", out.frames_written());
out.stop(); // остановить поток и закрыть устройство (или просто drop)

// Процедурные SFX без ассетов (kengai_audio::synth): тон-свип и шумовый взрыв.
let shot = std::sync::Arc::new(kengai_audio::tone(920.0, 240.0, 0.13, 44100, 0.34, 16.0, kengai_audio::Wave::Saw));
let boom = std::sync::Arc::new(kengai_audio::noise_burst(0.55, 44100, 0.55, 5.5, 7, 0.22));
mixer.lock().unwrap().play(shot, PlayParams::sfx(0.9, 0.0)); // шина Sfx (по умолчанию у PlayParams::sfx)
mixer.lock().unwrap().play(boom, PlayParams::sfx(0.95, 0.0));
```

`render` детерминирован и работает без звуковой карты (тесты, серверный рендер, офлайн-микс):
буфер `[L, R]` в `-1..1` отдаётся любому бэкенду. `open_output` держит 3 буфера по 1024 кадра в
очереди `winmm` waveOut (16-бит стерео PCM, `WAVE_MAPPER`, опрос `WHDR_DONE` без колбэков; запас
~70 мс при 44.1 кГц) и не блокирует вызывающего; ошибки открытия (`device_count() == 0`, занятое
устройство) возвращаются сразу, а потеря устройства видна в `last_error()`. В NEPTUNE так играет
радио: 16 встроенных WAV декодируются из памяти, смена станции — `crossfade_music` 0.35 с, реплика
NPC ставит на шину `Voice` тихий триггер на длительность реплики и музыка дакается до 40 %;
`--audiotest` (196 проверок) включает реальный вывод, сценарий радио и SFX-банк на шине Sfx.
`synth::tone`/`synth::noise_burst` дают короткие детерминированные эффекты без файлов (свип-тон и
фильтрованный шум с экспоненциальным затуханием; в NEPTUNE из них собраны выстрел, попадание,
взрыв, урон, удар, награда и UI-блип). Ограничения: нет OGG/MP3 (нужен внешний декодер), нет
стриминга длинных треков, слоистой музыки и эффектов обработки (reverb/фильтры); вывод на
устройство — только Windows waveOut (WASAPI/ALSA — задел).

## 15. Runtime: фиксированный шаг и action-ввод (`kengai_runtime`)

```rust
use kengai_runtime::*;

// Карта действий: клавиши, мышь, кнопки и оси геймпада (коды — сырые, от фронтенда).
let mut map = InputMap::new();
map.define("jump", &[Binding::key(b' ' as u16), Binding::pad_button(0)]);
map.define("fire", &[Binding::mouse(0), Binding::pad_button(7)]);
map.define("move_left", &[Binding::key(b'a' as u16), Binding::pad_axis(0, false)]);
map.define("move_right", &[Binding::key(b'd' as u16), Binding::pad_axis(0, true)]);
// Ремап: если клавиша занята другим действием, она снимается у него (имя вернётся).
let donor = map.rebind("fire", 0, Binding::key(b'f' as u16))?;

let cfg = RuntimeConfig { fixed_hz: 60, mode: WindowMode::Windowed, vsync: true, ..RuntimeConfig::default() };
let mut rt = Runtime::new_checked(cfg, map)?; // validate() внутри

// Кадр: фронтенд заполняет RawInput из winit/XInput и вызывает for_each_step.
let mut raw = RawInput::new();
raw.set_key(b' ' as u16, true).set_pad_axis(0, 0.9);
rt.for_each_step(frame_dt, &raw, |input, dt, _tick| {
    let jump = input.pressed("jump");          // фронт нажатия (один раз на кадр)
    let move_x = input.axis("move_left", "move_right"); // -1..1 (клавиши + стик, мёртвая зона 0.2)
    // world.step(&mut body, &mut state, &controller, &MoveInput { move_x, jump, ..Default::default() }, dt);
});
// Рендер с интерполяцией: rt.alpha() (0..1 между прошлым и следующим тиком).
// Fullscreen-toggle по F11 и разбор флагов: cfg.toggle_fullscreen(); cfg.apply_args(&args);
let _ = (donor, rt.alpha(), rt.sim_time());
```

`FixedStep`/`Runtime` не зависят от `winit`: окно, поверхность, опрос клавиатуры/геймпада и звук остаются
у фронтенда, а фиксированный шаг, фронты действий, ремап с конфликтами и конфиг окна тестируются без
окна и GPU. Длинные кадры обрезаются по `max_frame`, лишние тики сверх `max_steps` отбрасываются
(`dropped_ticks`), поэтому «спираль смерти» не возникает; `alpha()` даёт плавность рендера при
фиксированной симуляции.


## 16. Срез «ночной дозор»: дождь, аура, цепные молнии и HUD (`renderer_2d` + `kengai_audio`)

Демо `demos/hello_nightwatch` — компактный рецепт ночного изометрического боя под референс
заказчика: запечённая пластина улицы, атлас эффектов, скриптованный бой на 60 Гц и офлайн-звук.

```rust
// 1) Ассеты: пластина 1280x720 + атлас 4x4 из 256x256 + HUD-оверлей с прозрачными «дырами» сфер.
let atlas = Atlas::from_grid_png(include_bytes!("../assets/fx.png"), 256, 256)?;
let street = Texture::from_image_bytes(include_bytes!("../assets/street.png"))?;
let fx_tex = r.create_texture(&atlas.texture);
let street_tex = r.create_texture(&street);

// 2) Параллакс: [0,0] — мир (экран = pos + центр кадра), [1,1] — HUD (экран = pos - cam + центр).
//    Камера в (0,0), тряска добавляется к мировым координатам (cam.pos влияет только на parallax>0).
let wrect = |x: f32, y: f32, w: f32, h: f32| Rect::new(x - 640.0 + shake[0], y - 360.0 + shake[1], w, h);
let hrect = |x: f32, y: f32, w: f32, h: f32| Rect::new(x - 640.0, y - 360.0, w, h);
draw.push_texture(street_tex, wrect(-40.0, -24.0, 1360.0, 768.0), [1.0; 4], [0.0, 0.0], 0.0);
draw.push_atlas_tile(fx_tex, &atlas, AURA, wrect(hx - 150.0, hy - 80.0, 300.0, 142.0), [0.86, 0.94, 1.0, 0.9], [0.0, 0.0], 26.0);

// 3) Сферы HUD: «жидкость» рисуется под оверлеем, UV обрезается по уровню (снизу вверх).
let frac = hp.clamp(0.0, 1.0);                       // 0..1
let h = 118.0 * frac;
draw.push_raw(hud_fill, [0.0, 1.0 - frac, 0.5, 1.0], hrect(342.0 - 59.0, 664.0 + 59.0 - h, 118.0, h), [1.0; 4], [1.0, 1.0], 100.0);
draw.push_texture(hud, hrect(0.0, 0.0, 1280.0, 720.0), [1.0; 4], [1.0, 1.0], 101.0);

// 4) Звук без устройства: микшер рендерит блоки, события ставятся по курсору времени.
let mut mixer = AudioMixer::new(48_000);
let mut out = vec![0.0f32; frames * 2];
let mut cursor = 0usize;
for e in &events {                                  // отсортированы по времени
    let target = (e.t * 48_000.0) as usize;
    while cursor < target { let n = (target - cursor).min(4096);
        mixer.render(&mut buf[..n * 2], n); out[cursor * 2..(cursor + n) * 2].copy_from_slice(&buf[..n * 2]); cursor += n; }
    mixer.play(Arc::new(e.clip.clone()), PlayParams::sfx(e.vol, 0.0));
}
std::fs::write("ambience.wav", encode_wav_pcm16(&out, 48_000))?;
```

Приёмы, которые переносятся в другие 2D-срезы:

- **Вспышки и полосы** — белая текстура `Texture::solid(4, 4, [255, 255, 255, 255])`, цвет задаётся
  вершинным тинтом; так сделаны полосы здоровья, заполнение каста и полноэкранная вспышка молнии.
- **Цепная молния между двумя точками** — 30 шагов интерполяции от руки героя к цели, поперечный
  джиттер по хэшу кадра (`hash(frame + s*7, seed)`), снаружи мягкие `GLOW`-бусины, внутри белые ядра,
  плюс `SPARK`-искры; зеркальные кадры атласа — через `push_raw` с перевёрнутым `uv` (`[u1,v0,u0,v1]`).
- **Дождь** — 140 струй без состояния: `y = (phase*860 + t*speed) % 840 - 60`, наклон `x -= 0.20*y`,
  альфа 0.16–0.40; всплески — пул `Splash { x, y, t0, size }` с детерминированным `Rng` (xorshift32).
- **Скриптованный бой** — таблица `HITS` (`t, ghoul, kind`), обрабатывается по курсору времени; кадры
  для отчёта снимаются при пересечении `shot_times` (6 ключевых кадров), финальный кадр пишется в
  `argv[1]`. Без окна и ввода — удобно для CI и регрессий внешнего вида.
- **Офлайн-звук** — `AudioMixer::render` + `PlayParams::sfx`, клипы `tone`/`noise_burst`; ливень и гул —
  `decay = 0.0` (постоянная амплитуда), удары — большая `decay`, суб-дрон — `tone(41.2, 41.2, ..., Sine)`.

В `renderer_2d` 0.2.0 появились поворот квадов и аддитивный блендинг — срез v2 использует их для
светящихся эффектов и берёт фон и персонажей из Blender:

```rust
// Аддитивный спрайт атласа с поворотом (рад, вокруг центра dst): аура, молнии, хлыст, искры, дождь.
draw.push_atlas_tile_ex(fx_tex, &atlas, WHIP, rect, [0.60, 0.82, 1.0, 0.85], [0.0, 0.0], 28.0, rot, true);
// Спрайт персонажа из Blender (RGBA PNG) с альфа-блендингом; вспышка попадания — тот же спрайт аддитивно.
draw.push_texture_ex(hero_tex, dst, [1.0; 4], [0.0, 0.0], z, 0.0, false);
draw.push_texture_ex(ghoul_tex, dst, [1.0, 0.72, 0.62, 0.55 * k], [0.0, 0.0], z + 0.0003, 0.0, true);
// Сырой квад с поворотом (например, перевёрнутый uv + rot):
draw.push_raw_ex(tex, [0.5, 0.75, 0.25, 1.0], rect, color, [0.0, 0.0], z, rot, false);
```

Порядок отрисовки — `(z, additive, tex)`: при равном `z` альфа-квады идут раньше аддитивных, батчи с
разным флагом не смешиваются. Аддитивный блендинг: `dst.rgb + src.rgb * src.a` (альфа кадра не меняется),
поэтому цвет аддитивного квада задаёт яркость (альфа 0.2–0.8), а не перекрытие.

Blender-конвейер ассетов (`demos/hello_nightwatch/blender/`): `blender_street.py` строит сцену
(асфальт с процедурной шероховатостью, зебры, здания, окна-эмиссивы, остановки, машины со
спотами-фарами, фонари) и рендерит ортокамерой в Cycles/OptiX; `post_street.py` добавляет bloom, холодный
грейд, дымку, дождь, виньетку и зерно; `blender_chars.py` рендерит персонажей с `film_transparent`
(RGBA), спрайты обрезаются по `getbbox()` и рисуются как обычные текстуры (`push_texture_ex`).

В v3 срез состоит из трёх сцен с жёсткими стыками (`scene = if t < T_CUT_INTERIOR { 0 } else if
t < T_CUT_BOSS { 1 } else { 2 }`): улица (бой с гулями), интерьер (`blender_interior.py`: оранжевый луч
добычи из аддитивных полос `solid` + `GLOW`, подпись `label_loot.png`, выезжающая панель
`panel_inventory.png` из `gen_ui_v3.py`) и босс (`boss.png` 0.64×, полоса HP из `solid`-квадов, удар по
полу — три расходящихся кольца `SPLASH` с задержкой 0,075 с, пыль `GLOW`, 12 искр `SPARK` с баллистикой,
вспышка и тряска). Кадры героя/гулей — отдельные рендеры Blender (`hero_slash`, `hero_hurt`, `ghoul_c`,
`ghoul_attack`), переключаются по времени; звук — 73 события на 9,7 с (стыки, тон зала, аккорд добычи,
рык, удар, рев).

Ограничения рецепта: нет физики и ИИ (движение — формулы времени), нет скелетной анимации (позы — отдельные
рендеры), арт — учебный/черновой 3D (простые формы, процедурные материалы), звук — только синтез без
фильтров/реверба. Для целевой картинки референса нужен 3D-срез на `renderer_gpu` (свет, тени, SSR,
частицы, скиннинг, ткань) и `kengai_physics` — либо дальнейшее развитие Blender-конвейера.


## 17. HDR, bloom и ACES-тонмаппинг в 2D (`renderer_2d` 0.3.0, `Config2D.post`)

Сцена `renderer_2d` рисуется в полуплавающий таргет `Rgba16Float`, поэтому аддитивные эффекты
(аура, молнии, искры, дождь, луч добычи) накапливаются без клиппинга в 8 бит. Пост-цепочка
включается одним полем `Config2D.post`:

```rust
let cfg = Config2D {
    virtual_size: [1280, 720],
    output_size: [1280, 720],
    filter: FilterMode::Linear,
    integer_scale: true,
    clear: [0.02, 0.03, 0.05, 1.0],
    // bloom: порог яркости (в HDR-единицах сцены), сила добавки и экспозиция до тонмаппинга
    post: PostSettings { enabled: true, threshold: 0.68, intensity: 0.95, exposure: 1.12 },
    // или PostSettings::default() / PostSettings::bloom() — выключено / включено с дефолтами
};
let px = r.render(&draw, &cam, &cfg)?;   // тот же ARGB-readback + letterbox-блит
```

Что происходит на GPU при `enabled = true` (шейдер `post.wgsl`, 6 проходов в одном encoder):

1. **Bright-pass** (full → half-res `bloom_a`): `br = max(c − threshold, 0)`, мягкая нормировка
   `br / (1 + max(br.r, br.g, br.b))`, чтобы очень горячие пиксели не заливали кадр.
2. **Размытие**: 4 разделимых прохода 5-точечного гаусса (линейная выборка даёт 9 эффективных
   отсчётов) между `bloom_a` и `bloom_b`: H/V с шагом 1× и H/V с шагом 2× (широкое свечение).
3. **Composite** (half-res + full → `ldr` Rgba8Unorm виртуального разрешения):
   `c = (scene + bloom * intensity) * exposure`, затем ACES-фит Нарковича
   `x(2.51x + 0.03) / (x(2.43x + 0.59) + 0.14)` с клампом 0..1.
4. Прежний блит растягивает `ldr` в выходное разрешение с letterbox/pillarbox.

Детали реализации, полезные при расширении:

- Все пост-проходы используют одну раскладку bind group: `(uniform, tex_a, tex_b, sampler)`; у
  bright/blur `tex_a` — вход, у composite `tex_a` — сцена, `tex_b` — bloom.
- Параметры 6 проходов лежат в одном uniform-буфере слотами по **256 байт** (`POST_SLOT`): смещение
  привязки uniform-буфера в wgpu обязано быть кратно `min_uniform_buffer_offset_alignment` (256).
- `PostSettings::sanitized()` клампы: порог 0..8, сила 0..4, экспозиция 0.05..8, NaN/∞ → дефолты.
- `aces_tonemap(x)` — CPU-версия кривой для тестов и оффлайн-превью (0→0, 0.18→≈0.27, 2.0→≈0.94).
- При `enabled = false` остаётся прежний путь (сцена → блит) без тонмаппинга; пиксель-арт-демо
  (`hello_2d`, `hello_platformer`) оставляют `PostSettings::default()`.
- Тонмаппинг применяется ко всему кадру, включая HUD-слой; если нужен HUD без тонмаппинга —
  рисуйте его поверх уже готового кадра на стороне хоста.


## 18. Фильтры звука: `lowpass` / `highpass` / `bandpass` (`kengai_audio` 0.4.0)

`kengai_audio::filter` — детерминированные биквады (RBJ cookbook, direct form II transposed,
`f32` на канал) для офлайн-обработки клипов перед сведением: приглушить шипение ливня, сделать гром
глухим, убрать низкий гул, выделить «шорох» полосой.

```rust
use kengai_audio::{lowpass, noise_burst, tone, AudioClip, Wave};

// Ливень: мягкий верх + полоса «шороха капель» вокруг 1 кГц
let hiss  = lowpass(&noise_burst(5.7, 48_000, 0.24, 0.0, 7, 0.58), 3_200.0);
let patter = bandpass(&noise_burst(5.7, 48_000, 0.30, 0.0, 8, 0.60), 1_050.0, 0.7);
// Гром: только глухие низы; рык: Saw, приглушённый до 900 Гц
let thunder = lowpass(&noise_burst(2.4, 48_000, 0.38, 2.0, 31, 0.20), 650.0);
let growl   = lowpass(&tone(150.0, 84.0, 0.55, 48_000, 0.20, 2.6, Wave::Saw), 900.0);
// Тонкий голос по радио: срезать низ и оставить 300..3000 Гц
let voice = lowpass(&highpass(&clip, 300.0), 3_000.0);
```

Что важно знать:

- `lowpass`/`highpass` — Баттерворт 2-го порядка (`q = 0.7071`, спад 12 дБ/окт); `bandpass(clip,
  center_hz, q)` — постоянная полоса с пиком 0 дБ в центре (больше `q` — уже полоса).
- `apply_filter(&clip, FilterKind::{LowPass, HighPass, BandPass}, cutoff_hz, q)` — общий вход.
- Длина, частота дискретизации и число каналов сохраняются; к имени добавляется суффикс `-lp/-hp/-bp@частота`.
- Клампы: частота `10 .. 0.45·sr`, `q` `0.1..10`, нечисловые аргументы → значения по умолчанию (1 кГц, q = 1);
  нечисловой вход считается тишиной, нечисловой выход сбрасывает состояние фильтра.
- Фильтры применяются к готовому `AudioClip` (в т.ч. к декодированному WAV) до `AudioMixer::play`,
  поэтому не влияют на производительность микшера и работают одинаково на всех платформах.
- `Biquad::reset()` очищает линию задержки; для смены параметров на лету создавайте новый `Biquad`.
- Проверка: `tests/filter` — ФНЧ давит 9 кГц > 35 дБ и держит 120 Гц ±6 %, ФВЧ убирает DC < 1e-3,
  полосовой держит центр 0.8..1.25 и давит края > 12×, клампы и `reset()` — детерминированы.


## 19. Эхо и реверберация: `delay` / `reverb` (`kengai_audio` 0.5.0)

`kengai_audio::effects` добавляет два офлайн-эффекта для `AudioClip`: стерео-эхо с обратной связью и
комнатный ревербератор Шрёдера. Оба сохраняют dry-сигнал, подмешивают wet по `mix` (`0` = только dry,
`1` = только wet) и дописывают хвост, чтобы повторы/реверб не обрезались.

```rust
use kengai_audio::{delay, lowpass, noise_burst, reverb, tone, AudioClip, Wave};

// Гром: шум lowpass -> большой зал (хвост 1,4 с)
let thunder = reverb(&lowpass(&noise_burst(2.4, 48_000, 0.38, 2.0, 31, 0.20), 650.0), 0.78, 0.45, 0.45, 1.4);
// Разряд: эхо 0,09 с с затуханием 0,35 и лёгкая комната
let lash = reverb(&delay(&lowpass(&noise_burst(0.5, 48_000, 0.24, 6.5, 41, 0.82), 3_800.0), 0.09, 0.35, 0.35), 0.6, 0.3, 0.35, 0.5);
// Аккорд добычи: синус в каменном зале
let chime = reverb(&tone(880.0, 880.0, 0.65, 48_000, 0.13, 3.2, Wave::Sine), 0.7, 0.3, 0.5, 0.9);
```

Что важно знать:

- `delay(clip, delay_secs, feedback, mix)`: 4 повтора с шагом `round(delay_secs·sr)`, правый канал
  дополнительно задержан на `sr/3000` кадров (лёгкое расширение); длина результата
  `clip.frames + 4·delay_frames`. Клампы: задержка 0..2 с, feedback 0..0.95, mix 0..1; нечисловые
  аргументы → 0.25 / 0.4 / 0.5. При `mix = 0` dry бит-в-бит равен входу, хвост нулевой.
- `reverb(clip, room_size, damping, mix, tail_secs)`: 4 параллельных комб-фильтра (длины Freeverb
  1116/1188/1277/1356 при 44.1 кГц, масштабируются на `sr`, правый канал +23 отсчёта; обратная связь
  `0.70 + 0.28·room_size`; в петле однополюсный ФНЧ с коэффициентом `damping·0.6`), затем 2
  последовательных all-pass (556/441, +23 справа). Длина результата `clip.frames + round(tail_secs·sr)`.
  Клампы: room 0.1..1, damping 0..1, mix 0..1, tail 0..4 с; нечисловые аргументы → 0.6 / 0.4 / 0.3 / 0.6.
- Эффекты детерминированы и офлайн: их удобно ставить в пайплайн синтеза/обработки клипов
  (`synth` → `filter` → `effects` → `AudioMixer::play`). На готовом хвосте в конце файла полезно
  сделать фейд-аут (в `hello_nightwatch` — 0,15 с), чтобы обрезанный реверб не щёлкал.
- Проверка: `effects::tests` — эхо на импульсе даёт 1.0 / 0.5 / 0.25 / 0.125 на кратностях задержки;
  `mix = 0` — dry без хвоста; реверб на импульсе затухает по окнам (e1 > e2 > e3), больше комната —
  больше энергии хвоста, сильнее damping — темнее хвост, каналы различаются; клампы NaN/∞/огромных
  значений дают конечные отсчёты. Плюс doc-тест `delay` + `reverb`.

## 20. 2D-ассеты и анимации по манифесту (`kengai_assets2d` 0.1.0)

`kengai_assets2d` — CPU-конвейер 2D-ассетов: декодирование PNG/WebP/… в RGBA8, мип-цепочка,
JSON-манифест анимаций и state-machine кадров.

```rust
use kengai_assets2d::anim::{Animator, Library};
use kengai_assets2d::manifest::parse_manifest;
use kengai_assets2d::image_io;

// 1. Манифест: акторы → состояния (texture/textures, fps, loop, hold_s, motion).
let manifest = parse_manifest(include_str!("../assets/anim_manifest.json")).expect("manifest");
let lib = Library::from_manifest(&manifest);
println!("{}", lib.summary()); // hero(cast,dash,guard_hit,idle,run,slash) werewolf(idle,lunge,walk) ...

// 2. Параметры движения из человекочитаемых строк `motion`.
let walk = lib.clip("werewolf", "walk").unwrap();          // fps = 5.9, текстуры [idle, walk]
let idle = &lib.actor("hero").unwrap().def.states["idle"]; // motion.bob_m / motion.bob_hz
let death = &lib.actor("werewolf").unwrap().def.states["death"];
let squash = death.motion.squash.unwrap_or([1.25, 0.22, 1.0]);
let rot_s = death.motion.rotate_s.unwrap_or(0.38);

// 3. State-machine: play() сбрасывает время только при смене состояния, tick() зажимает hold.
let mut an = Animator::new("werewolf");
an.play("walk");
an.tick(dt, walk);
let (texture_path, frame) = an.sample(&lib).unwrap();
let _ = (idle, squash, rot_s, texture_path, frame);
let mut pose = Animator::new("hero");
pose.play("cast");
let cast = lib.clip("hero", "cast").unwrap(); // hold_s = 0.36, loop = false
pose.tick(dt, cast);
if pose.finished(cast) { /* вернуть idle */ }

// 4. Загрузка изображения и выгрузка в renderer_2d (PNG/WebP → RGBA8 → GPU-текстура).
let img = image_io::decode(include_bytes!("../assets/hero_idle.png")).unwrap();
image_io::validate(&img).unwrap();
let mips = image_io::build_mip_chain(&img); // 760×306 → … → 1×1, box-фильтр
let _tex = renderer_2d::Texture::from_rgba(img.width, img.height, img.rgba).unwrap();
```

Что важно:

- `parse_manifest` принимает манифест формата NightWatch: состояния-объекты и состояния-списки имён
  (наследуют текстуру актора), `hold_s` числом или строкой («0.24 (hit) / 0.5 (ward cast)» → 0.24),
  строковые ключи верхнего уровня (`_comment`, `notes`) уходят в `manifest.notes`.
- `parse_motion` понимает `bob X m @ Y Hz`, `scale pulse A/B -> C`, `scale pulse 1.0 + 0.22*flash,
  decay 0.14 s`, `squash scale -> (x, y, z)`, `sink y V`, `rotate z R over S s`; прочий текст (`lean`,
  `flip_h`, `dash`, `vfx`) сохраняется как поля `StateDef` и не исполняется.
- `Library::from_manifest` пропускает состояния без текстуры (например `werewolf/hit`) — их `motion`
  доступен через `def.states`, а клип можно собрать вручную через `Clip::from_state(def, Some(fallback))`.
- `Clip::frame_at` для цикличных клипов заворачивает кадр, для нецикличных — зажимает последний;
  `Animator::tick` зажимает время на `duration()` (`hold_s` или `кадры / fps`).
- Тесты: `cargo test -p kengai_assets2d --offline` — 16 unit-тестов + 1 doc-тест (PNG/WebP round-trip,
  мип-цепочка, парсинг манифеста и motion-строк, кадры/перенос/hold/финиш/`play`/`sample`).

### Метаданные спрайтов и горячая перезагрузка манифеста

```rust
use kengai_assets2d::hotreload::HotManifest;

// В состоянии манифеста можно задать сетку/якорь/хитбокс/события кадров:
// "slash": {"texture":"slash.png","frame_w":64,"frame_h":64,"anchor":[0.5,1.0],
//           "hitbox":[0.1,0.2,0.8,0.8],"hold_s":0.30,
//           "events":[{"frame":0,"name":"swing"},{"frame":2,"name":"hit"}]}
let mut hot = HotManifest::load("assets/anim_manifest.json")?;
let slash = hot.library().clip("hero", "slash").unwrap();
let _size = slash.frame_size;      // Some([64, 64])
let _anchor = slash.anchor;        // Some([0.5, 1.0])
let _hit = slash.hitbox;           // Some([0.1, 0.2, 0.8, 0.8])
let _events = slash.events_for_frame(0);          // ["swing"]
let _crossed = slash.events_between(0.0, 0.25);   // события, пересечённые за шаг

// Раз в кадр (или при получении фокуса окном): перечитать файл, если он изменился.
match hot.reload_if_changed() {
    Ok(true) => { /* манифест и библиотека обновлены */ }
    Ok(false) => {}
    Err(e) => eprintln!("манифест не перечитан (оставлен прежний): {e}"),
}
```

- `HotManifest` сравнивает содержимое файла по FNV-1a хешу (не зависит от гранулярности mtime);
  при ошибке чтения/парсинга прежние `manifest()`/`library()` сохраняются.
- `Clip::events_between(prev_time, new_time)` возвращает имена событий, пересечённых при
  продвижении времени (для цикличных клипов с заворотом); полезно для звука/урона на кадре.

## 21. Окно, ввод и блит 2D-кадра (`kengai_shell` 0.1.0)

`kengai_shell` открывает окно winit 0.30 с wgpu-surface, собирает `InputState` и показывает кадр
1280×720 ARGB, который возвращает ваш `FrameSource` (хост рисует его через `renderer_2d` или свой код).

```rust
use kengai_shell::{run, FrameSource, InputState, Key, ShellConfig};

struct Game { x: f32 }

impl FrameSource for Game {
    fn update(&mut self, dt: f32, input: &mut InputState) -> Option<Vec<u32>> {
        if input.is_held(Key::D) || input.is_held(Key::Right) { self.x += 150.0 * dt; }
        if input.is_held(Key::A) || input.is_held(Key::Left)  { self.x -= 150.0 * dt; }
        if input.was_pressed(Key::Space) { /* пауза */ }
        // здесь: draw.push_* + renderer_2d::Renderer2D::render(&draw, &cam, &cfg) -> &[u32]
        Some(vec![0xFF10_1828; 1280 * 720])
    }
    fn shutdown(&mut self) { println!("offset x = {}", self.x); }
}

let cfg = ShellConfig {
    title: "My Kenga Game".into(),
    ..Default::default() // 1280×720, vsync, Esc закрывает, F11 — фуллскрин
};
run(cfg, Box::new(Game { x: 0.0 })).expect("window");
```

- `ShellConfig`: `title`, `width/height` (окно, по умолчанию 1280×720), `min_width/min_height`,
  `vsync`, `fullscreen` (borderless), `exit_on_escape`, `max_frames: Option<u64>` (автотест/бенчмарк),
  `print_stats`.
- `InputState`: `is_held(k)`, `was_pressed(k)` (без авто-повтора), `was_released(k)`,
  `held_keys()`/`pressed_keys()`, `mouse` (физ. пиксели), `mouse_delta`, `wheel`, `mouse_left/right`,
  `text` (набранные символы); фронты чистятся после `update`. Клавиши — `kengai_shell::Key`
  (A–Z, Num0–9, стрелки, Enter/Escape/Space/Tab/Backspace, Shift/Ctrl/Alt, F1–F12).
- Титул окна обновляется 4 раза в секунду: `<title> — 60 FPS · кадр 1234`; раз в секунду в stdout:
  `[kengai_shell] frame N · 59.9 FPS · worst 16.7 ms`; при выходе: `closed: N frames in T s, average F FPS`.
- `fit_rect(src_w, src_h, dst_w, dst_h)` — та же letterbox-математика, что у блита, если хотите
  рисовать оверлеи в координатах кадра.
- Ограничения: кадр — 1280×720 ARGB (`UiBlit`), размер зашит; shell и `renderer_2d` используют разные
  wgpu-устройства, кадр передаётся через `Vec<u32>` (CPU); `FrameSource::update` вызывается из
  `about_to_wait` с `ControlFlow::Poll`, `dt` ограничен 0.1 с.

## 22. Интерактивный игровой цикл: фиксированный шаг, `InputState` → ввод игры, детерминированный реплей

Схема из `demos/hello_nightwatch/src/interactive.rs`: окно `kengai_shell` даёт `dt` и `InputState`,
игра живёт на фиксированном шаге 1/60 с и принимает нейтральный `Pad` — поэтому один и тот же код
работает и в окне (живой ввод), и в headless-автотесте (бот + реплей).

```rust
#[derive(Clone, Copy, Default, PartialEq)]
struct Pad { mv: [f32; 2], aim: [f32; 2], attack: bool, shield: bool, dash: bool, restart: bool }

impl Game {
    fn step(&mut self, pad: Pad) { /* 1/60 с: движение, щит, рывок, выстрелы, ИИ, волны, исход */ }
    fn state_hash(&self) -> u64 { /* FNV-1a по квантованному состоянию (позиции, hp, враги, снаряды) */ }
}

// Окно: копим dt и крутим фиксированные шаги; фронты (dash/restart) — только на первом шаге кадра.
fn update(&mut self, dt: f32, input: &mut InputState) -> Option<Vec<u32>> {
    let pad = Pad {
        mv: [held(input, Key::D) - held(input, Key::A), held(input, Key::S) - held(input, Key::W)],
        aim: [input.mouse[0] - self.hero_screen_x, input.mouse[1] - self.hero_screen_y],
        attack: input.mouse_left || input.is_held(Key::F),
        shield: input.is_held(Key::Space),
        dash: input.was_pressed(Key::Shift),
        restart: input.was_pressed(Key::R),
        ..Default::default()
    };
    self.acc += dt.min(0.1);
    while self.acc >= STEP { let mut p = pad; if !first { p.dash = false; p.restart = false; } self.game.step(p); self.acc -= STEP; }
    Some(render(&mut self.r, &self.assets, &self.game)) // renderer_2d → Vec<u32> 1280×720
}

// Автотест: бот пишет Pad-ы, затем свежий Game повторяет их и сверяет state_hash() каждый кадр.
let mut g = Game::new(SEED, &tune);
let mut pads = Vec::new();
while g.steps < MAX { let p = bot_pad(&g); pads.push(p); g.step(p); }
let mut g2 = Game::new(SEED, &tune);
for p in &pads { g2.step(*p); }
assert_eq!(g.state_hash(), g2.state_hash());
```

- `Pad` — единственный вход симуляции: живой `InputState` (`is_held`/`was_pressed`/`mouse_left`/`mouse`)
  маппится в него в `FrameSource::update`; бот в `--autotest` строит `Pad` по состоянию `Game`.
- Фронты (рывок, рестарт) применяются один раз за кадр, а не на каждом фиксированном шаге.
- `state_hash()` включает время, героя, hp/ману, волну, исход, врагов (позиции, hp, состояние, таймеры)
  и снаряды; сравнение хешей на каждом событии (каждые 60 кадров + финал) ловит любое расхождение.
- Рендер `--play` и headless-рендер кадров автотеста используют одну функцию `render_game`,
  поэтому кадры детерминированного прогона совпадают с окном.
- Проверка: `cargo run -p hello_nightwatch --offline -- --autotest` (добавлено в CI) —
  `outcome=win frames=1160 hash_match=true`, `lose-check: outcome=lose frames=651 ok=true`.

## 23. Живой звук в интерактивном цикле (`kengai_audio` 0.5.0: микшер, шины, петли, кроссфейд, пауза)

Схема из `demos/hello_nightwatch/src/live_audio.rs`: один `AudioMixer` (48 кГц) + `open_output`
(waveOut), эмбиент на шине `Music`, эффекты на шине `Sfx`, события игры — отдельный список, который
не входит в `state_hash`.

```rust
use std::sync::{Arc, Mutex};
use kengai_audio::*;

let sr = 48_000u32;
let mixer = Arc::new(Mutex::new(AudioMixer::new(sr)));
{
    let mut m = mixer.lock().unwrap();
    m.set_bus_volume(Bus::Master, 0.9);
    m.set_bus_volume(Bus::Music, 0.85);
    m.set_bus_volume(Bus::Sfx, 0.95);
}
let output = open_output(mixer.clone(), sr)?; // waveOut, 3 буфера по 1024 кадра

// Зацикленный дождь без щелчка: декорелированный стерео-шум, затем «сшивка» петли
// equal-power кроссфейдом головы и хвоста (make_seamless в примере).
let rain = Arc::new(seamless_noise_clip(sr, 4.0, 0.35));
let pad = Arc::new(pad_loop_clip(sr, 6.0)); // частоты кратны периоду петли -> фаза непрерывна

let mut m = mixer.lock().unwrap();
let rain_voice = m.play(rain.clone(), PlayParams::music(0.34, 0.8).with_looping(true));
m.crossfade_music(Some(pad.clone()), 0.42, 0.6);

// SFX по событиям игры (вызывается после каждого шага симуляции).
for ev in game.sfx_events.drain(..) {
    match ev {
        SoundEvent::Shot => { m.play(shot.clone(), PlayParams::sfx(0.34, 0.0)); }
        SoundEvent::Hit => { m.play(hit.clone(), PlayParams::sfx(0.42, 0.0)); }
        SoundEvent::Growl(boss) => { m.play(if boss { roar.clone() } else { growl.clone() }, PlayParams::sfx(0.34, 0.0)); }
        _ => {}
    }
}

// Пауза: симуляция стоит, микшер глушится.
m.set_paused(true);

// Победа/поражение: остановить дождь и кроссфейдом сменить музыку + стинг.
m.stop_voice(rain_voice, 0.6);
m.crossfade_music(Some(win_amb.clone()), 0.5, 0.9);
m.play(victory_sting.clone(), PlayParams::sfx(0.55, 0.0));

// Выход: остановить шины и корректно закрыть waveOut.
m.stop_bus(Bus::Music, 0.05);
m.stop_bus(Bus::Sfx, 0.05);
drop(m);
output.stop();
```

- `AudioClip` — всегда стерео (интерлев `L,R`), 48 кГц; `from_stereo(name, sr, samples)`.
- Петли: либо периодический сигнал (частоты = целое число циклов на длину петли), либо явный
  equal-power кроссфейд головы с хвостом (`make_seamless`); `PlayParams::music(v, fade).with_looping(true)`.
- Кроссфейд: `AudioMixer::crossfade_music(Some(clip), volume, duration)`; остановка с затуханием:
  `stop_voice(id, fade_out)`, `stop_bus(bus, fade_out)`.
- Пауза: `AudioMixer::set_paused(bool)`; позиционный звук: `PlayParams::sfx(vol, pan)` (pan −1..+1).
- События звука держите отдельно от состояния симуляции, чтобы детерминированный `state_hash()` и
  реплей не зависели от аудио.

## 24. Атласы и горячая перезагрузка изображений (`kengai_assets2d` 0.2.0: `atlas`, `hotimage`)

Упаковка набора спрайтов в один RGBA-атлас + JSON-манифест и загрузка его в рантайме с перезагрузкой
на лету (так сделано в `demos/hello_nightwatch/src/atlas_pack.rs`, режим `--atlas [outdir] [--watch]`).

```rust
use kengai_assets2d::atlas;
use kengai_assets2d::hotimage::HotAtlas;
use kengai_assets2d::image_io;

// 1) Упаковка (сборка/CLI): картинки уже декодированы в RGBA8.
let images: Vec<(String, image_io::ImageData)> = load_sprites();
let built = atlas::build(&images, 1024, 2, true)?; // max_width, padding, pow2
let mut layout = built.layout;
layout.set_anchor("hero_idle", [0.5, 1.0])?;        // якорь 0..=1 (по умолчанию [0.5, 1.0])
assert!(layout.overlaps().is_none());
std::fs::write("sprites_atlas.png", image_io::encode_png(&built.image)?)?;
std::fs::write("sprites_atlas.json", layout.to_json())?;

// 2) Рантайм: загрузка манифеста + PNG и горячая перезагрузка при правке любого файла.
let mut hot = HotAtlas::load("sprites_atlas.json", "sprites_atlas.png")?;
let uv = hot.uv("hero_idle").unwrap();               // [u0, v0, u1, v1], v растёт вниз
let anchor = hot.layout().anchor("hero_idle");       // [0.5, 1.0]
// каждый кадр: если файлы изменились — перечитать; при ошибке остаётся прежний атлас
match hot.reload_if_changed() {
    Ok(true) => { /* перезалить hot.image() в renderer_2d::Texture::from_rgba */ }
    Ok(false) => {}
    Err(e) => eprintln!("atlas reload failed, keeping previous: {e}"),
}

// 3) Папка спрайтов, которая переупаковывается сама (add/remove/edit).
let mut packed = kengai_assets2d::hotimage::HotPackedAtlas::load_dir("sprites/", 1024, 2, true)?;
if packed.reload_if_changed()? {
    // packed.layout().uv(name), packed.image()
}

// 4) Один файл изображения (например, фон или портрет).
let mut img = kengai_assets2d::hotimage::HotImage::load("bg.png")?;
if img.reload_if_changed()? { /* img.image() */ }
```

- `atlas::pack(&[(name, w, h)], max_width, padding)` — только раскладка (без картинок); `round_pow2(&mut layout)`
  округляет размеры до степеней двойки; `atlas::blit(&mut dst, dx, dy, &src, flip_h)` — копирование с
  отражением и отсечением.
- `AtlasLayout::from_json` проверяет, что кадры внутри атласа и не пересекаются; `HotAtlas` дополнительно
  сверяет размеры PNG с манифестом.
- Все горячие ручки сравнивают FNV-1a content-hash (работает при грубой гранулярности mtime), а при
  ошибке чтения/декодирования сохраняют последнее удачное состояние.
- Тесты: `cargo test -p kengai_assets2d --offline` — 28 unit-тестов + 1 doc-тест.
