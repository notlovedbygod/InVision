# InVision

Оверлей для Valorant на Rust: **Alt+F** показывает и скрывает панель с игроками матча, цифры 1–5 / 6–0 открывают
карточку игрока (агент, ник, уровень, ранг + RR, пик-ранг, K/D, коллекция скинов, пати).

<sub>Телеграм-канал: [t.me/NotLovedByGod](https://t.me/NotLovedByGod)</sub>

## Запуск
1. Установи Rust: https://rustup.rs (нужен MSVC toolchain / Build Tools).
2. Запусти `run.bat`: он соберёт и откроет оверлей, а также добавит ярлык InVision в меню «Пуск».
   Если уже собрано, достаточно `start.bat`. Вручную: `cargo build --release`, exe: `target\release\InVision.exe`.
3. Запусти Valorant в режиме **«Окно без рамки» (Windowed Fullscreen)** — в эксклюзивном полноэкранном оверлей не виден.
4. Жми Alt+F в игре, затем цифру игрока. Хоткей, размер (`scale`), прозрачность (`opacity`) — в `config.toml` рядом с exe.
5. Иконка в трее: показать/скрыть, телеграм-канал, выход.

Оверлей просит права администратора: иначе Windows не передаёт ему нажатия клавиш из игры.

## Как это работает
Читает lockfile Riot Client, берёт токены локального API и запрашивает glz/pd эндпоинты.
Память игры не читает и ничего не инжектит. Панель пропускает клики в игру.

InVision не связан с Riot Games и использует неофициальный API клиента — на свой риск.

## Релизы
Готовый `InVision.exe` лежит в [Releases](https://github.com/notlovedbygod/InVision/releases).
Новый релиз: поднять `version` в `Cargo.toml`, закоммитить в `main` и запушить тег с той же версией:
`git tag v0.1.0 && git push origin v0.1.0`. Или на сайте: Releases → Draft a new release → тег `v0.1.0` → Publish release.
GitHub Actions прогонит тесты, соберёт exe и прикрепит его к релизу.

## Тесты логики
`cargo test --release --no-default-features --lib`
