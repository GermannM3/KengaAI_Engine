# Архитектура

## Карта крейтов

```
engine_core  ── базовые типы: Mat4, Scene/Node/Mesh, AnimationClip, Assets, AssetRegistry, 2D-физика
   ▲   ▲   ▲
   │   │   └── kengai_physics  — детерминированная 3D-физика твёрдых тел (SAT, импульсы, ragdoll)
   │   └────── asset_gltf      — GLB/GLTF: меши, скелеты (joints/weights/inverse binds), материалы
   ├────────── renderer_gpu    — HDR GPU-рендер (wgpu 29) + offscreen readback + UiBlit
   ├────────── renderer_soft   — CPU-растеризатор (фолбэк), LUT sRGB, туман
   ├────────── animation       — сэмплирование клипов, ClipInstance, Mixer (кроссфейд), AnimGraph
   ├────────── kengai_cloth    — verlet-сетка ткани, коллайдеры/ветер, генерация Mesh
   ├────────── kengai_water    — анимированная водная поверхность: волны, нормали, Mesh(t)
   ├────────── kengai_physics2d — 2D-физика платформера: swept AABB, one-way, движущиеся платформы, триггеры
   ├────────── kengai_sprite    — покадровая 2D-спрайт-анимация: листы, клипы, события, state machine
   ├────────── kengai_audio     — аудио: WAV PCM/float, микшер (64 голоса), шины, кроссфейд, дакинг, вывод waveOut, SFX-синтез
   ├────────── kengai_runtime   — runtime-логика: фиксированный шаг, action-ввод (ремап, мёртвые зоны), конфиг окна
   ├────────── kengai_particles / kengai_decals — CPU-частицы (атлас-ячейки) и декали
   └────────── scene_editor    — FlyCamera, пикинг, Move/Rotate/Scale, undo/redo, JSON сцен
```

## Модель сцены (`engine_core`)

- `Scene { nodes: Vec<Node>, animations, skin_roots, skin_palettes }` — плоский список узлов;
  иерархия через `Node.parent: Option<String>` (id родителя), индексы пересобираются
  `Scene::rebuild_indices()`. `world_matrices()` считает мировые матрицы с кэшем.
- `Node { id, name, parent, t, r, s, mesh, mesh_ref, skin }`: поворот — эйлеры `[pitch, yaw, roll]`
  (композиция `rz * ry * rx`, как в рендере); `mesh` — имя меша в `Assets::meshes`.
- **Стили материалов** кодируются в `id` узла: `K<mat>_<rrggbb>_<name>_<uid>` (или `G…`/`M…`) —
  рендер парсит материал и цвет из id (процедурные материалы 0–16 в шейдере; 16 — вода: слой текстуры 11, mesh-UV, глянец, френель, блики и течение по времени `cam_pos.w`).
- `Assets { meshes: HashMap<String, Mesh> }`: `Mesh { positions, indices, normals, uvs, joints, weights }`.
- `Scene::to_json_string` / `load_json_str` / `validate` — сериализация и проверка графа.

## Конвейер `renderer_gpu`

1. **Shadow map** (2048², Depth32Float): ортопроекция вокруг `GpuConfig::shadow_center`.
2. **Forward HDR-проход** (Rgba16Float + depth):
   - небо (атлас 1280×720, отдельный `sky_layout`/`sky_pl`);
   - инстансы: батчи по имени меша, скиннинг LBS (4 кости на вершину, палитра в storage-буфере);
   - фрагментный шейдер: текстурные массивы albedo/normal/ORM (16 слоёв), планарные UV или
     mesh-UV, PBR-подобное затенение, тени PCF 3×3, до 16 динамических точечных источников
     (`GpuConfig::point_lights`), эмиссия, rim, туман; материал 16 «вода» (слой 11, `rough_b = 0.05`, `spec_scale = 2.6`, френелевское отражение неба и анимированные блики по `frame.cam_pos.w`);
   - отсечения: `cull_distance`, скрытые узлы (`s = 0`), LOD-отсечение мелких инстансов
     (`lod_cull`: радиус < 0.09 м на > 48 м, < 0.20 м на > 85 м).
3. **Post**: `fs_final` — сглаживание 4 тапами, depth-only SSAO (10 тапов, реконструкция мира
   через `inv_view_proj`, параметры `ssao`/`ssao_radius`), **SSR**: нормаль из соседних
   текселей глубины (`surface_normal`), только восходящие поверхности (`n.y > 0.55`), отражённый
   луч маршируется 24 шагами до `ssr_radius` с проекцией через `view_proj` и сравнением с
   глубиной (толщина растёт с дистанцией), 5-таповый сглаженный gather цвета, затухание у края
   экрана/по дистанции/по Френелю (`post_params.z` = сила, `.w` = радиус); bloom, ACES, виньетка;
   вывод в Bgra8UnormSrgb и readback в `u32` ARGB-пиксели.
4. **Динамические меши:** `GpuRenderer::update_mesh(name, &Mesh)` переиспользует VB/IB через
   `queue.write_buffer` (например, ткань); `UiBlit` рисует кадр 1280×720 в любой surface с
   сохранением 16:9.
5. **FX-проход (`fx.wgsl`)** в конце forward-пасса: сначала alpha-декали (`set_decals`,
   квады по нормали поверхности, depth test LessEqual без записи глубины), затем аддитивные
   билборды частиц (`set_particles`, камера-ориентированные квады; right/up берутся из
   `inv_view_proj`). У каждой частицы — `cell` (ячейка атласа): CPU считает UV-прямоугольник
   ячейки из `set_particle_atlas(&FxTexture, cols, rows)` (bind group: `frame` + `atlas_tex` +
   `atlas_samp`; без атласа — 1×1 белая текстура), `fx.wgsl` сэмплирует ячейку
   (`textureSampleLevel`, LOD 0) и умножает на цвет частицы; `cell = u16::MAX` или отсутствие
   атласа — прежний процедурный радиальный спрайт. Вершины (6 на квад) собираются на CPU и
   загружаются в общий динамический VB; счётчики — `last_particles`, `last_decals`.

Uniform-кадр `FrameUbo` (864 байта): `view_proj`, `light_vp`, `cam_pos/time`, `sun_dir/intensity`,
`sun_color/shadow`, `ambient_top/bot`, `fog_color/near`, `fog_params` (far/exposure/bloom/vignette),
`viewport`, `inv_view_proj`, `post_params` (`[ssao, ssao_radius, ssr, ssr_radius]`), `light_meta`,
`light_pos[16]`, `light_col[16]`; `cam_pos.w` = время кадра (анимация воды).

## Физика (`kengai_physics`)

- Формы: `Sphere`, `Box` (OBB), `Capsule`, `Plane`; SAT + мультиконтакт, последовательные импульсы
  (8 итераций), трение, демпфирование, сон, кинематические тела.
- Шаровые сочленения с порогом разрыва (`add_ball_joint` → `broken_joints`) — ragdoll, отрыв
  конечностей; события контактов/разрывов; детерминизм (без случайности, кроме инициатора).

## Анимация (`animation`)

`AnimationClip` (дорожки `T/R/S`, режимы `Set`/`Add`, ключи `KeyframeVec3`) → `ClipInstance`
(время/скорость/цикл) → `Mixer` (текущий клип + исходящий для кроссфейда, вес smoothstep) →
`AnimGraph` (состояния, переходы по триггеру и/или `exit_time`, `"*"` — из любого состояния) →
`sample(base, index)` → `apply_pose(scene, index, pose)`.

Импорт glTF (`asset_gltf`): `LoadedAnimation { name, length, tracks: Vec<LoadedAnimTrack> }`,
`LoadedAnimTrack { node_index, node_name, path, keys }`. Каналы `translation`/`rotation`/`scale`
сэмплируются с частотой `ANIM_SAMPLE_HZ = 30` Гц: LINEAR (вращения — slerp по кратчайшей дуге),
STEP, CUBICSPLINE (Hermite по касаниям glTF; для вращений с нормализацией). Кватернионы
переводятся в эйлеры `[pitch, yaw, roll]` порядка рендера `Rz*Ry*Rx` (`quat_to_euler`/
`euler_to_quat`) с развёрткой непрерывности между ключами. `LoadedAnimation::to_clip(name,
looping, resolve)` / `LoadedGltf::animation_clips` дают `engine_core::AnimationClip` с `node_id`
по имени узла (или через `resolve(node_index, node_name)`). В игре NEPTUNE клипы
`char_anims.glb` (idle/walk/run/ride/wave) сэмплируются `animation::eval_clip` поверх rest-TRS
скелета (`game/src/anim.rs`) и преобразуются в `skin::Pose`.

Слои (`eval_layers`): `AnimLayer { clip, time, weight }` применяются к базовой позе по порядку:
`Set`-дорожки слоя блендят текущую позу к значению клипа по весу (override: 0 — база, 1 — цель),
`Add`-дорожки добавляют `weight * value` (аддитивный слой), вес 0 — no-op. В NEPTUNE так наложены
оверлеи `aim` (+ `aim_up`/`aim_down` — линейные рампы наклона по pitch), `reload`, `fire`,
`recoil_aim`, `hit`, `knock`, `talk`, `wave`; glTF не хранит признак аддитивности, поэтому
какие кости в оверлейном клипе — Set, а какие Add, задаёт таблица `set_bones_for` в `anim.rs`.
Взгляд головы NPC на игрока остаётся рантайм-оверрайдом (`apply_head_look`).

## Физика 2D (`kengai_physics2d`)

Координаты: X вправо, Y вверх (гравитация отрицательная). `Vec2` (сложение/вычитание/умножение,
`dot`, `length`, `normalize_or_zero`, `min`/`max`, `abs`), `Aabb { min, max }` (`new(center, half)`,
`center`/`half`/`width`/`height`, `overlaps` без касания рёбер, `contains_point`, `translated`).
`sweep_aabb(a, delta, b) -> Option<SweepHit { time, normal, point }>` — расширение Minkowski
(`b` растёт на половинные размеры `a`) и slab-тест луча из центра `a`: возвращает долю движения
`0..=1`, нормаль от препятствия к телу и точку контакта на теле; контакт при движении вдоль
поверхности (касание без проникновения) не считается попаданием, старт внутри объёма даёт
`time = 0` по оси наименьшего проникновения, допуск `-2e-4` гасит дрожание от округления `f32`.
`World2D { colliders, events }`: `Collider2D { aabb, kind, enabled, velocity }` (`solid`,
`one_way`, `trigger`, `.moving(v)`), `add_solid/add_one_way/add_trigger/add_moving`.
`World2D::step(&mut body, &mut state, &cfg, &input, dt)`:
1. кинематические коллайдеры сдвигаются на `velocity·dt`, тело на движущейся платформе
   переносится её дельтой (с учётом столкновений, сама платформа при переносе исключается);
2. таймеры прыжка: `jump_buffer` (нажатие чуть раньше посадки), `coyote` (прыжок после схода с
   края), `drop_through` (drop-through для one-way), обрезка высоты прыжка при отпускании
   (`jump_cut_speed`);
3. горизонтальный разгон/трение (`accel_ground/air`, `friction_ground/air`), гравитация с
   ограничением `max_fall_speed`;
4. swept-движение по X (только `Solid`), затем по Y (`Solid` + `OneWay`, которая ловит тело только
   при движении вниз и если тело было выше её верхней грани); флаги `on_ground`, `ground`,
   `platform`, `hit_wall_left/right`, `hit_ceiling`;
5. триггеры: события `TriggerEvent { collider, entered }` в `world.events` (очищаются каждый шаг),
   память о перекрытых триггерах — в `ControllerState` (`is_inside_trigger`).

## Спрайт-анимация (`kengai_sprite`)

Крейт без зависимостей (только `f32` и `Vec`): `SpriteSheet { frame_w, frame_h, cols, rows }`
(`from_image_size`, `frame_count`, `frame_rect` в пикселях, `uv` — нормализованный прямоугольник
`[u0, v0, u1, v1]` для `renderer_2d::DrawList::push_raw`). `Clip { name, frames, fps, loop_mode,
events }` — список кадров листа (повторы допустимы для тайминга), частота, `LoopMode::{Once, Loop,
PingPong}`, события `FrameEvent { slot, id }` (`with_event`). `ClipPlayer { clip, time, speed }`:
`advance(dt, &mut events)` детерминированно проходит все целые границы кадров (включая слот 0 при
первом шаге), поэтому при большом `dt` события не теряются; Loop зацикливается, PingPong
отражается без повтора крайних кадров, Once останавливается на последнем кадре (`finished()`), после
чего `advance` ничего не делает. `SpriteStateMachine { sheet, clips, states }` (конструктор проверяет
конфигурацию, `validate_config`/`validate`): `State { clip, transitions }` с упорядоченными
переходами `Transition { to, condition }`, `Condition::{Bool(id), NotBool(id), Trigger(id), OnFinish,
Always}` (хелперы `flag`/`not_flag`/`trigger`/`on_finish`/`always`). `set_bool`, `trigger`,
`force_state`, `reset`, `update(dt) -> Vec<u32>` / `update_events`: сначала текущий клип
продвигается на `dt` (события кадров попадают в результат), затем по порядку проверяются переходы
текущего состояния; первый подошедший переключает состояние, расходует триггер (если это Trigger) и
запускает новый клип с нуля; цепочки (например `Always`) разрешаются в том же `update` (не более
`states.len() + 1` шагов); неиспользованные триггеры очищаются в конце шага. `last_transition` —
последний переход, `frame()`/`uv()` — текущий кадр.

## Runtime (`kengai_runtime`)

Крейт без зависимостей (чистый Rust; окно/поверхность/ввод с устройств остаются за фронтендом).
- **Время** — `FixedStep`: `from_hz(hz)` (шаг `1/hz`, кламп 1..=1000 Гц) или `from_step(sec)`; `with_limits(max_frame,
  max_steps)` (по умолчанию 0.25 с и 8 шагов); `advance(frame_dt) -> steps` (неотрицательный конечный dt, кламп по
  `max_frame`; `steps = floor(acc/step + 1e-4)`, лишние тики сверх `max_steps` отбрасываются и накапливаются в
  `dropped_ticks`, остаток обнуляется; `alpha = acc/step` — доля для интерполяции рендера); `run(frame_dt,
  |dt, tick|)` вызывает замыкание на каждый шаг с глобальным номером тика; `time() = ticks·step + acc`; `reset`
  сбрасывает аккумулятор/alpha, `reset_all` — ещё и счётчики.
- **Ввод** — `RawInput` (клавиши 256, кнопки мыши 8, кнопки геймпада 32, оси 8; `set_key/set_mouse/set_pad_button/
  set_pad_axis/clear`, оси клампятся в −1..1, NaN → 0), `InputCode::{Key(u16), Mouse(u8), PadButton(u8),
  PadAxis(u8)}`, `Binding { code, scale, deadzone }` (`key/mouse/pad_button/pad_axis(axis, positive)`,
  `with_scale/with_deadzone`; цифровые дают 0/1, ось после мёртвой зоны `(|v|−dz)/(1−dz)·sign(v)·scale`; `conflicts_with`
  — одинаковый код и (для цифровых или одинаковый знак оси)); `InputMap` (`define`, `bind` с ошибкой при
  конфликте, `rebind(action, slot, binding)` — заменяет бинд и снимает конфликтующий у другого действия,
  возвращая его имя, `unbind`, `clear_action`, `find_conflict`, `evaluate` — сумма значений биндов, кламп −1..1);
  `ActionInput` (`update(&raw)` считает значения и фронты `pressed`/`held`/`released` по порогу 0.5, `value`,
  `held`, `pressed`, `released`, `axis(negative, positive)`; после ребинда/добавления действий состояние
  подстраивается; `clear` гасит значения и фронты).
- **Конфиг** — `WindowMode::{Windowed, BorderlessFullscreen, ExclusiveFullscreen}` (`is_fullscreen`, `as_str`),
  `RuntimeConfig { title, width, height, mode, vsync, fixed_hz, max_frame, max_steps }` (`validate` — заголовок,
  размеры 1..=16384, частота 1..=1000, `max_frame` (0, 10], `max_steps` 1..=64; `fixed_step()`, `toggle_fullscreen`,
  `parse_flag`/`apply_args`: `--windowed`, `--fullscreen`, `--exclusive`, `--vsync`, `--no-vsync`, `--width=N`,
  `--height=N`, `--hz=N`).
- **Фасад** — `Runtime { config, time, input, frame }`: `new(config, map)` / `new_checked` (валидирует),
  `begin_frame(dt, raw) -> steps` (обновляет ввод, двигает аккумулятор), `for_each_step(dt, raw,
  |input, step_dt, tick|)` (фронтенд вызывает `World2D::step`/игровую логику), `alpha`, `sim_time`, `frame`,
  `input`/`input_mut`/`input_map_mut`, `config`/`set_config` (смена тайминга пересобирает `FixedStep`), `pause_reset`.

## Аудио (`kengai_audio`)

Крейт без зависимостей (чистый Rust, офлайн-рендер в стерео-буфер `f32`): `AudioClip { name,
sample_rate, frames, samples }` — `from_wav_bytes`/`from_wav_file` (RIFF/WAVE: PCM 8/16/24/32,
IEEE float 32/64, `WAVE_FORMAT_EXTENSIBLE`; лишние чанки пропускаются с выравниванием по слову;
моно дублируется в оба канала, у многоканальных берутся первые два), `to_wav_pcm16`,
`from_stereo`, `sine`, `noise`, `duration`. `AudioMixer::new(sample_rate)`: голоса `VoiceId`
запускаются через `play(clip: Arc<AudioClip>, PlayParams { bus, volume, pan, speed, looping,
fade_in, start_at })` (хелперы `sfx`/`music`/`voice`, `with_looping`/`with_speed`/`with_start`);
при переполнении `MAX_VOICES = 64` вытесняется самый старый голос. Шины `Bus::{Master, Music,
Sfx, Voice}` — `set_bus_volume`/`set_bus_muted`; `stop_voice(id, fade_out)` (0 — мгновенно),
`stop_bus`, `clear`, `crossfade_music(Option<Arc<AudioClip>>, volume, duration)` (старая музыка
гаснет, новая входит с тем же временем), `set_paused` (вывод — тишина, позиции не двигаются),
`active_voices`/`active_bus_voices`. `SidechainConfig { source, target, amount, attack, release,
hold }`: пока на шине-источнике (например `Voice`) есть активный голос, громкость целевой шины
(например `Music`) умножается на `1 - amount` с линейной атакой/релизом и удержанием `hold`
после замолкания; `duck_level()` — текущий множитель. `render(&mut [f32], frames)` пишет
`frames * 2` отсчётов `[L, R]` в начало буфера: линейный ресемплинг (частота клипа → частота
микшера), интерполяция, equal-power pan (`cos/sin`), фейды, шинные и мастер-громкости, clamp
−1..1; результат детерминирован (побитово одинаков при одинаковой последовательности вызовов).
Позиционные хелперы: `distance_gain(distance, ref, max, rolloff)` (1.0 в пределах `ref`, спад
`ref / (ref + rolloff * (d - ref))` с линейным затуханием до нуля на `max`), `pan_from_dir`
(проекция направления на правый вектор слушателя), `spatial_params(source, listener,
listener_right, ref, max, rolloff, bus) -> PlayParams`, `db_to_linear`.

Вывод на устройство (`kengai_audio::output`): `open_output(mixer: Arc<Mutex<AudioMixer>>, sample_rate)`
проверяет частоту (должна совпадать с `mixer.sample_rate`), наличие устройств (`device_count()`) и
запускает поток `kengai-audio-out`, который держит до `BUFFER_COUNT = 3` буферов по
`BUFFER_FRAMES = 1024` стерео-кадра в очереди устройства и добирает освободившиеся
(`WHDR_DONE`), рендеря очередной блок из микшера и конвертируя `f32 -> i16` (`pcm16_from_f32`,
clamp −1..1, NaN → 0). Windows-бэкенд — `winmm` waveOut: 16-бит стерео PCM, `WAVE_MAPPER`,
`CALLBACK_NULL` и опрос флагов без колбэков (опрос раз в 3 мс, запас очереди ~70 мс при 44.1 кГц),
`waveOutReset` + `waveOutUnprepareHeader` + `waveOutClose` при остановке. `AudioOutput` отдаёт
`is_running()`, `sample_rate()`, `frames_written()`, `buffers_written()`, `last_error()`,
`stop()` (и делает это в `Drop`). На других ОС модуль компилируется-заглушкой: `backend_name()` =
`"null"`, `device_count()` = 0, `open_output` возвращает ошибку. Микшер остаётся доступным
владельцу через `Arc<Mutex<AudioMixer>>`, пока играет поток: смена трека, шины, пауза и
sidechain-дакинг применяются на лету. В NEPTUNE так играет радио (`radio.rs`): клипы
декодируются из встроенных WAV в памяти, станции сменяются кроссфейдом, а реплика NPC
запускает тихий голос-триггер на шине `Voice` на длительность реплики — музыка падает до 40 %
и возвращается после неё.

Синтез SFX (`kengai_audio::synth`, без ассетов): `Wave::{Sine, Square, Triangle, Saw}` с
`Wave::sample(phase)`; `tone(freq_start, freq_end, seconds, sample_rate, amplitude, decay, wave)` —
свип частоты (экспоненциальный, пока обе частоты положительны, иначе линейный), амплитуда
`amplitude * exp(-decay * t)` (`decay >= 0`), линейный фейд ≤ 2.5 мс по краям (первый сэмпл — ноль,
без щелчков), одинаковые L/R, имя клипа; `noise_burst(seconds, sample_rate, amplitude, decay,
seed, lowpass)` — два независимых xorshift-генератора (стереоширина), однополюсный ФНЧ с
коэффициентом `lowpass` (0.001..1), то же затухание и фейд, детерминизм по `seed`. Крайние случаи
не паникуют: `seconds <= 0`/NaN → пустой клип, NaN-частота/амплитуда/затухание заменяются
безопасными значениями, длительность ограничена 60 с × 192 кГц. В NEPTUNE `game/src/sfx.rs`
строит из `tone`/`noise_burst` 7 эффектов (11 слоёв: выстрел, попадание, взрыв, урон, удар,
награда, UI) и играет их на шине `Sfx` через тот же микшер и waveOut-поток, что и радио.

## Частицы (`kengai_particles`)

`Particle { pos, vel, age, life, size0, size1, color0, color1, gravity, drag, cell }`;
`ParticleSystem { particles, capacity }`: `emit` (false при заполнении), `burst` (детерминированный
xorshift: равномерное направление на сфере, скорость/время жизни в диапазоне), `burst_cell`
(то же с ячейкой атласа для всех частиц), `Particle::with_cell(cell)` (по умолчанию 0,
`u16::MAX` — процедурный спрайт), `update(dt)` (полунеявный Эйлер: гравитация, экспоненциальное
сопротивление, удаление мёртвых), `instances()` → `ParticleInstance { pos, size, color, cell }`
с линейной интерполяцией по возрасту.

## Вода (`kengai_water`)

`WaterSurface { center, size, subdiv_x, subdiv_z, amplitude, wavelength, speed }` —
прямоугольный бассейн в плоскости XZ (`center.y` — уровень покоя). `height_at(x, z, t)` — сумма
4 направленных синусоид (дисперсия `ω = sqrt(g·k)·speed`, амплитуды в сумме дают `amplitude`) с
затуханием к бортам (12 % пролёта, `smoothstep`): край меша остаётся на уровне покоя и стыкуется
с бортиком. `normal_at` — единичная нормаль из центральных разностей высоты; `mesh(t)` — сетка
`(subdiv_x+1)×(subdiv_z+1)` вершин, UV 0..1, треугольники против часовой сверху. Анимация:
пересобирать `mesh(t)` каждый тик и загружать `GpuRenderer::update_mesh` (как ткань).
Материал 16 в `shader.wgsl` рисует воду (слой 11, глянец, френель, блики, SSR в посте).

## Декали (`kengai_decals`)

`Decal { pos, normal, size, color }` (`new` нормализует нормаль, `center` поднимает квад на
`DECAL_OFFSET = 0.02`, `corners` — 4 угла); `DecalStore::new(max)` — кольцевой буфер: при
заполнении перезаписывается старейшая декаль, `iter()` отдаёт от старых к новым;
`tangent_basis(normal)` — ортонормированный базис (нормаль, касательная, бинормаль), совпадающий
с вычислением в `fx.wgsl`.

## Ткань (`kengai_cloth`)

Verlet-сетка `cols × rows`: верхний ряд закреплён на якорях; структурные связи, мягкие диагонали
и изгиб; гравитация, демпфирование, ветер с турбулентностью, сферические коллайдеры, пол,
ограничение шага, самовосстановление после NaN. `mesh()` возвращает `Mesh` для рендера
(обновляется через `renderer_gpu::update_mesh`).

## Редактор сцен (`scene_editor`)

`FlyCamera` (WASD/QE + обзор, повороты как в рендере), `EditorState` (`mode`, `snap`, `selected`,
`dirty`, история `Op::Transform/Add/Remove`, `add_prefab`, `reset_history`), `pick`/`pick_ray`/
`screen_ray` + `project_screen` (луч против локального AABB меша и обратная проекция), гизмо
трансформаций (`gizmo_len`, `gizmo_axes`, `gizmo_pick` — ближайшая ось X/Y/Z в пикселях,
`gizmo_drag_delta` — дельта вдоль оси через ближайшую точку луча к оси, привязка Move/Rotate/
Scale), иерархия сцены (`hierarchy` — depth-first строки с depth/has_children, сироты и циклы
не теряются; `hierarchy_neighbor` — листание с закольцовыванием), каталог префабов
(`builtin_prefabs` — 8 одномешевых пропов, `prefab_node` — id в стиле
`K<mat>_<rrggbb>_<key>_prefab_<n>` с уникальным суффиксом), `duplicate_selected`/
`delete_selected`, `ray_plane_y` (точка постановки на землю), `save_scene`/`load_scene` (строгий
JSON без паник; повторяющиеся id в группах пропов допускаются), `SceneWatcher` (горячая
перезагрузка: `poll()` возвращает true один раз при смене размера или mtime файла). UI-хост
(окно, оверлей, горячие клавиши, тяга мышью) живёт в игре.

## 2D-слой (`renderer_2d`)

Отдельный крейт для 2D-игр (платформеров/метроидваний), не зависящий от 3D-конвейера
`renderer_gpu`:
- `Camera2D { pos, zoom }` — ортокамера в мировых единицах (y вниз): `view_rect`, `world_to_screen`,
  `screen_to_world`; матрица `world → NDC` строится из центра и zoom виртуального экрана.
- `Texture { width, height, rgba }` (декодирование PNG/JPEG/… через `image`) и `Atlas` — сетка
  тайлов `tile_w×tile_h` (регион по индексу) + именованные регионы.
- `TileMap { cols, rows, tiles }`: `0` — пустая клетка, `v > 0` — регион атласа `v`.
- `DrawList` — список квадов `{ tex, uv, dst, color, parallax, z }`: спрайты, тайлы/регионы,
  полноэкранные фоны, `push_tilemap` с отсечением по видимой области слоя (для параллакса
  видимая область слоя — прямоугольник вокруг `camera.pos * parallax`), параллакс `parallax`
  (`1` — мир, `0` — экран, промежуточное — классический параллакс; в шейдере
  `world = pos + cam * (1 - parallax)`), tint RGBA. Квады сортируются по `(z, текстура)`,
  соседние с одной текстурой объединяются в один draw call.
- `Renderer2D` (wgpu, собственное устройство): спрайты рисуются в текстуру виртуального
  разрешения (`Config2D::virtual_size`, фильтр Nearest/Linear), затем blit-квадом в выходное
  разрешение (`output_size`) с сохранением пропорций (letterbox/pillarbox, опционально
  целочисленный масштаб); readback в ARGB `u32` (`render()` возвращает `&[u32]`).
- Демо `demos/hello_2d`: пиксель-арт сцена 640×360 → 1280×720 (фон-параллакс, тайлмап 22×12,
  герой, слизни, искры, башня), ассеты генерируются `demos/hello_2d/gen_assets.py`.

## Платформы

- `platform`-подход: динамическая загрузка нативных библиотек (`LoadLibraryW`/`GetProcAddress` на
  Windows, заглушки на других ОС), `os_name()`, `has_dynamic_loading()`.
- Аудио (winmm), Steam API и перенаправление лога имеют `cfg(not(windows))`-заглушки; нативная
  Linux-сборка требует Linux-машины и замены XInput → evdev/SDL, winmm → ALSA и т.п.

## Ограничения текущей версии

См. [ROADMAP.md](ROADMAP.md): SSR работает только для восходящих поверхностей (нормаль из глубины,
без G-buffer/roughness-маски; внеэкранные отражения не трассируются), вода — процедурная сетка
(без физики плавучести/взаимодействия с телами), атлас частиц без поворотов и mip-уровней;
нет drag&drop префабов мышью и редактирования свойств материалов/света в редакторе, проекции
декалей на сложную геометрию; 2D-задел: есть `renderer_2d`, `kengai_physics2d` (только AABB-боксы, без SAT/наклонных форм и
слоёв-масок), `kengai_sprite` (покадровая анимация и state machine, без скелетной 2D-анимации/меша
деформаций) и демо `hello_platformer`; есть `kengai_audio` (WAV PCM/float, микшер, шины,
кроссфейд, дакинг; вывод на устройство — winmm waveOut на Windows, на других ОС заглушка; без
OGG/MP3-декодера, стриминга, слоистой музыки и эффектов); есть `kengai_runtime` (фиксированный шаг,
action-ввод, конфиг окна; без окна/winit и поверхности — это делает фронтенд), но нет UI-тулкита
со шрифтами и 2D-редактора; консолей и мобильных платформ нет;
точечные источники без теней; SSAO depth-only.

## 14. 2D-платформер: физика и контроллер (`kengai_physics2d`)

```rust
use kengai_physics2d::*;

// Мир: пол (верх y = 0), one-way платформа на высоте 2 м, движущийся лифт, триггер-чекпоинт.
let mut world = World2D::new();
world.add_solid(Vec2::new(0.0, -0.5), Vec2::new(20.0, 0.5));      // пол
world.add_one_way(Vec2::new(0.0, 1.9), Vec2::new(3.0, 0.1));      // проход снизу, посадка сверху
let lift = world.add_moving(Vec2::new(8.0, 0.25), Vec2::new(1.5, 0.25), Vec2::new(0.0, 1.5));
let checkpoint = world.add_trigger(Vec2::new(12.0, 1.0), Vec2::new(1.0, 1.0));

let mut body = Body2D::new(Vec2::new(0.0, 1.0), Vec2::new(0.4, 0.5)); // центр и половинные размеры
let mut state = ControllerState::default();
let cfg = Controller2D::default(); // run_speed 9, jump_speed 13.5, gravity -30, coyote 0.08, buffer 0.10

// Каждый кадр (желательно фиксированный шаг 1/60):
let input = MoveInput { move_x: 1.0, jump: true, jump_held: true, drop: false };
world.step(&mut body, &mut state, &cfg, &input, 1.0 / 60.0);
for ev in &world.events {
    if ev.collider == checkpoint && ev.entered {
        // чекпоинт активирован
    }
}
if state.on_ground { /* можно прыгать */ }
if state.platform == Some(lift) { /* тело едет на лифте */ }

// Одиночный sweep (например, для пуль или проверки пути):
let hit = sweep_aabb(&body.aabb(), Vec2::new(5.0, 0.0), &Aabb::new(Vec2::new(6.0, 1.0), Vec2::new(0.5, 2.0)));
```

Клавиши платформера: направление в `move_x`, `jump = true` только в кадр нажатия, `jump_held` — пока
клавиша удерживается (отпускание обрезает прыжок до `jump_cut_speed`), `drop` (вниз + прыжок) роняет
сквозь one-way платформу на `drop_through_time`. Детерминизм: одинаковые мир/тело/ввод дают
бит-в-бит одинаковые позиции, поэтому реплеи и soak-тесты воспроизводимы.

## 15. Спрайт-анимация и state machine (`kengai_sprite`)

```rust
use kengai_sprite::{Clip, Condition, LoopMode, SpriteSheet, SpriteStateMachine, State};

// Лист 8×4 кадров 16×16 (как demos/hello_platformer/assets/hero.png).
let sheet = SpriteSheet::new(16, 16, 8, 4);
let clips = vec![
    Clip::new("idle", vec![0, 1], 4.0, LoopMode::Loop),
    Clip::new("run", vec![2, 3, 4, 5], 10.0, LoopMode::Loop),
    Clip::new("jump", vec![6], 12.0, LoopMode::Loop),
    Clip::new("attack", vec![7, 8, 9], 12.0, LoopMode::Once).with_event(1, 100),
];
// Флаги: 0 = moving, 1 = grounded. Триггер: 10 = attack. Событие кадра: 100 = hit.
let states = vec![
    State::new(0)
        .to(3, Condition::trigger(10))
        .to(2, Condition::not_flag(1))
        .to(1, Condition::flag(0)),
    State::new(1)
        .to(3, Condition::trigger(10))
        .to(2, Condition::not_flag(1))
        .to(0, Condition::not_flag(0)),
    State::new(2)
        .to(3, Condition::trigger(10))
        .to(0, Condition::flag(1)),
    State::new(3).to(0, Condition::on_finish()),
];
let mut anim = SpriteStateMachine::new(sheet, clips, states);

// Каждый кадр после физики:
anim.set_bool(0, moving);
anim.set_bool(1, state.on_ground);
if hit_something { anim.trigger(10); }
for ev in anim.update(dt) {
    if ev == 100 { /* кадр удара */ }
}
let uv = anim.uv().unwrap(); // [u0, v0, u1, v1] → DrawList::push_raw(tex, uv, dst, ...)
```

`ClipPlayer` можно использовать и без state machine (например, для анимированных тайлов или
фонов): `advance(dt, &mut events)` + `frame()`/`uv(&sheet)`. Рабочий пример всего стека
(`renderer_2d` + `kengai_physics2d` + `kengai_sprite`) — `demos/hello_platformer`.
