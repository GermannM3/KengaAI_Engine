# Документация KengaAI Engine

Движок на Rust для 3D-игр: собственный GPU-рендер (`wgpu 29`, Vulkan/DX12) с CPU-фолбэком,
детерминированная физика, загрузчик glTF/GLB, скелетный скиннинг, анимационный рантайм,
verlet-ткань, аудиомикшер с выводом waveOut, runtime-логика (фиксированный шаг, action-ввод), ядро редактора сцен и платформенный слой. На этих крейтах выпущена игра
**NEPTUNE: BELOW ZERO** (Windows x64).

| Документ | О чём |
|---|---|
| [GETTING_STARTED.md](GETTING_STARTED.md) | требования, быстрый старт, первый проект на `hello_kenga`, тесты |
| [ARCHITECTURE.md](ARCHITECTURE.md) | карта крейтов, модель сцены, конвейер рендера, физика, анимация, ткань, редактор, платформы |
| [COOKBOOK.md](COOKBOOK.md) | рецепты кода: сцена, GLB, кадр, свет/SSAO/LOD/SSR, физика, анимация, ткань, редактор/гизмо/префабы/hot reload, 2D, вода, частицы, аудио (WAV/микшер/шины/кроссфейд/дакинг) |
| [ROADMAP.md](ROADMAP.md) | честный статус относительно Unity-пробелов: что сделано, что осталось |
| [CONTRIBUTING.md](CONTRIBUTING.md) | сборка, тесты, стиль, правила коммитов |
| [CHANGELOG.md](CHANGELOG.md) | история изменений движка |

Быстрые ссылки:

- Репозиторий: <https://github.com/GermannM3/KengaAI_Engine>
- Лицензия: MIT ([LICENSE](../LICENSE))
- Минимальный пример: [`demos/hello_kenga`](../demos/hello_kenga)
- CI: [`.github/workflows/ci.yml`](../.github/workflows/ci.yml)
