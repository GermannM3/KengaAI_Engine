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
   └────────── scene_editor    — FlyCamera, пикинг, Move/Rotate/Scale, undo/redo, JSON сцен
```

## Модель сцены (`engine_core`)

- `Scene { nodes: Vec<Node>, animations, skin_roots, skin_palettes }` — плоский список узлов;
  иерархия через `Node.parent: Option<String>` (id родителя), индексы пересобираются
  `Scene::rebuild_indices()`. `world_matrices()` считает мировые матрицы с кэшем.
- `Node { id, name, parent, t, r, s, mesh, mesh_ref, skin }`: поворот — эйлеры `[pitch, yaw, roll]`
  (композиция `rz * ry * rx`, как в рендере); `mesh` — имя меша в `Assets::meshes`.
- **Стили материалов** кодируются в `id` узла: `K<mat>_<rrggbb>_<name>_<uid>` (или `G…`/`M…`) —
  рендер парсит материал и цвет из id (процедурные материалы 0–15 в шейдере).
- `Assets { meshes: HashMap<String, Mesh> }`: `Mesh { positions, indices, normals, uvs, joints, weights }`.
- `Scene::to_json_string` / `load_json_str` / `validate` — сериализация и проверка графа.

## Конвейер `renderer_gpu`

1. **Shadow map** (2048², Depth32Float): ортопроекция вокруг `GpuConfig::shadow_center`.
2. **Forward HDR-проход** (Rgba16Float + depth):
   - небо (атлас 1280×720, отдельный `sky_layout`/`sky_pl`);
   - инстансы: батчи по имени меша, скиннинг LBS (4 кости на вершину, палитра в storage-буфере);
   - фрагментный шейдер: текстурные массивы albedo/normal/ORM (16 слоёв), планарные UV или
     mesh-UV, PBR-подобное затенение, тени PCF 3×3, до 16 динамических точечных источников
     (`GpuConfig::point_lights`), эмиссия, rim, туман;
   - отсечения: `cull_distance`, скрытые узлы (`s = 0`), LOD-отсечение мелких инстансов
     (`lod_cull`: радиус < 0.09 м на > 48 м, < 0.20 м на > 85 м).
3. **Post**: `fs_final` — сглаживание 4 тапами, depth-only SSAO (10 тапов, реконструкция мира
   через `inv_view_proj`, параметры `ssao`/`ssao_radius`), bloom, ACES, виньетка; вывод в
   Bgra8UnormSrgb и readback в `u32` ARGB-пиксели.
4. **Динамические меши:** `GpuRenderer::update_mesh(name, &Mesh)` переиспользует VB/IB через
   `queue.write_buffer` (например, ткань); `UiBlit` рисует кадр 1280×720 в любой surface с
   сохранением 16:9.
5. **FX-проход (`fx.wgsl`)** в конце forward-пасса: сначала alpha-декали (`set_decals`,
   квады по нормали поверхности, depth test LessEqual без записи глубины), затем аддитивные
   билборды частиц (`set_particles`, камера-ориентированные квады; right/up берутся из
   `inv_view_proj`). Вершины (6 на квад) собираются на CPU и загружаются в общий динамический
   VB; счётчики — `last_particles`, `last_decals`.

Uniform-кадр `FrameUbo` (864 байта): `view_proj`, `light_vp`, `cam_pos/time`, `sun_dir/intensity`,
`sun_color/shadow`, `ambient_top/bot`, `fog_color/near`, `fog_params` (far/exposure/bloom/vignette),
`viewport`, `inv_view_proj`, `post_params` (SSAO), `light_meta`, `light_pos[16]`, `light_col[16]`.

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

## Частицы (`kengai_particles`)

`Particle { pos, vel, age, life, size0, size1, color0, color1, gravity, drag }`;
`ParticleSystem { particles, capacity }`: `emit` (false при заполнении), `burst` (детерминированный
xorshift: равномерное направление на сфере, скорость/время жизни в диапазоне), `update(dt)`
(полунеявный Эйлер: гравитация, экспоненциальное сопротивление, удаление мёртвых),
`instances()` → `ParticleInstance { pos, size, color }` с линейной интерполяцией по возрасту.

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

См. [ROADMAP.md](ROADMAP.md): нет SSR/отражений и воды как систем движка, drag&drop префабов мышью и
редактирования свойств материалов/света в редакторе, текстурных атласов частиц и проекции декалей
на сложную геометрию; 2D-слой (`renderer_2d`) есть, но нет 2D-физики, аудио-крейта, runtime окна/ввода,
UI-тулкита со шрифтами, спрайт-анимации и 2D-редактора; консолей и мобильных платформ нет;
точечные источники без теней; SSAO depth-only.
