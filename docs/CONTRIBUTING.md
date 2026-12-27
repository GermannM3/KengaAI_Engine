# Как участвовать в разработке

## Сборка и тесты

```bash
# быстрый чек основных крейтов
cargo check -p engine_core -p asset_gltf -p renderer_soft -p renderer_gpu \
            -p kengai_physics -p scene_editor -p animation -p kengai_cloth -p kengai_water -p kengai_physics2d -p kengai_sprite -p kengai_audio -p kengai_runtime
# unit-тесты (без GPU)
cargo test -p asset_gltf -p kengai_physics -p renderer_gpu -p scene_editor -p animation -p kengai_cloth -p kengai_particles -p kengai_decals -p kengai_water -p kengai_physics2d -p kengai_sprite -p kengai_audio -p kengai_runtime -p renderer_2d
# минимальный пример (offscreen-рендер, нужен Vulkan/DX12 или сработает CPU-фолбэк)
cargo run --release -p hello_kenga --offline -- hello_kenga.ppm
```

Тесты должны быть зелёными до отправки PR: `asset_gltf` 4, `kengai_physics` 10, `kengai_physics2d` 14,
`kengai_sprite` 10, `kengai_audio` 20, `renderer_gpu` 4, `scene_editor` 9, `animation` 6, `kengai_cloth` 3,
`kengai_particles` 5, `kengai_decals` 3, `kengai_water` 5, `kengai_runtime` 15, `renderer_2d` 5 (всего 113).

## Правила

- **Основные крейты** (`engine_core`, `renderer_gpu`, `renderer_soft`, `asset_gltf`,
  `kengai_physics`, `scene_editor`, `animation`, `kengai_cloth`, `kengai_audio`, `kengai_runtime`) держим без лишних зависимостей:
  чистая логика тестируется unit-тестами, ОС-специфика — за `cfg(windows)`/`platform`-слоем.
- **Новое поведение — с тестом.** При исправлении бага сначала тест, воспроизводящий баг
  (пример: `fade_to` с `duration > 0` в `animation`, жёсткие диагонали в `kengai_cloth`,
  дубли id пропов в `scene_editor`).
- **Совместимость сцен**: `Node`/`Mesh` создаются структуральными литералами — при добавлении
  полей обновляйте все места и `docs/COOKBOOK.md`.
- **Формат коммитов**: `feat(scope): ...`, `fix(scope): ...`, `docs: ...`, `test(scope): ...`
  (одна логическая единица на коммит).
- **Документация**: изменения API/поведения отражайте в `README.md` и `docs/` (архитектура,
  cookbook, roadmap, changelog в `docs/CHANGELOG.md`).
- **Ветка `main`** — стабильная; крупные изменения — отдельной веткой/PR, CI (`.github/workflows/ci.yml`)
  должен пройти.

## Структура

- `crates/` — крейты движка;
- `demos/` — примеры (`hello_kenga` — минимальный, `kengaquest` — мини-игра, `render_offscreen`,
  `ecs_bench`, `engine_soft_demo`);
- `docs/` — документация;
- `demos/hello_kenga` — основа для нового проекта (см. `docs/GETTING_STARTED.md`).

## Сообщения о проблемах

Прикладывайте: ОС/GPU/драйвер, команду запуска, ожидаемое/фактическое поведение, минимальный
воспроизводящий пример (сцену/код), лог с `RUST_BACKTRACE=1`.
