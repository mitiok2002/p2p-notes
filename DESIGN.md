---
name: Notes P2P
description: Локальный, спокойный и быстрый P2P-блокнот и трекер задач с нативным ощущением на macOS, Windows и Android.
colors:
  light-bg: "#ffffff"
  light-bg-list: "#f7fafa"
  light-bg-side: "#f2f5f5"
  light-bg-elevated: "#ffffff"
  light-bg-hover: "rgba(15, 45, 45, 0.055)"
  light-bg-sel: "#d9ecea"
  light-sel-fg: "#0d5c56"
  light-fg: "#142020"
  light-fg-dim: "#4e5f5f"
  light-border: "rgba(15, 45, 45, 0.10)"
  light-accent: "#0f766e"
  light-accent-strong: "#115e59"
  light-accent-soft: "rgba(15, 118, 110, 0.12)"
  light-accent-fg: "#ffffff"
  light-danger: "#c81e1e"
  light-danger-solid: "#c81e1e"
  light-danger-fg: "#ffffff"
  light-danger-soft: "#fde8e8"
  light-danger-soft-fg: "#b91c1c"
  light-ok: "#15803d"
  light-warn: "#b45309"
  light-warn-soft: "#fef3c7"
  light-warn-soft-fg: "#92400e"
  light-code-bg: "#f1f5f5"
  light-tok-str: "#0f766e"
  light-tok-cmt: "#526374"
  dark-bg: "#101515"
  dark-bg-list: "#151c1c"
  dark-bg-side: "#1a2222"
  dark-bg-elevated: "#202a2a"
  dark-bg-hover: "rgba(255, 255, 255, 0.065)"
  dark-bg-sel: "#1d3534"
  dark-sel-fg: "#5eead4"
  dark-fg: "#e8efef"
  dark-fg-dim: "#93a8a8"
  dark-border: "rgba(255, 255, 255, 0.10)"
  dark-accent: "#2dd4bf"
  dark-accent-strong: "#5eead4"
  dark-accent-soft: "rgba(45, 212, 191, 0.16)"
  dark-accent-fg: "#062220"
  dark-danger: "#f87171"
  dark-danger-solid: "#dc2626"
  dark-danger-fg: "#ffffff"
  dark-danger-soft: "rgba(248, 113, 113, 0.16)"
  dark-danger-soft-fg: "#fca5a5"
  dark-ok: "#4ade80"
  dark-warn: "#fbbf24"
  dark-code-bg: "#192121"
typography:
  headline:
    fontFamily: "-apple-system, BlinkMacSystemFont, \"SF Pro Text\", \"Segoe UI\", Roboto, sans-serif"
    fontSize: "1.55rem"
    fontWeight: 700
    lineHeight: 1.25
  title:
    fontFamily: "-apple-system, BlinkMacSystemFont, \"SF Pro Text\", \"Segoe UI\", Roboto, sans-serif"
    fontSize: "1rem"
    fontWeight: 600
    lineHeight: 1.35
  body:
    fontFamily: "-apple-system, BlinkMacSystemFont, \"SF Pro Text\", \"Segoe UI\", Roboto, sans-serif"
    fontSize: "1rem"
    fontWeight: 400
    lineHeight: 1.6
  ui:
    fontFamily: "-apple-system, BlinkMacSystemFont, \"SF Pro Text\", \"Segoe UI\", Roboto, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 400
    lineHeight: 1.45
  label:
    fontFamily: "-apple-system, BlinkMacSystemFont, \"SF Pro Text\", \"Segoe UI\", Roboto, sans-serif"
    fontSize: "0.75rem"
    fontWeight: 600
    lineHeight: 1.3
    letterSpacing: "0.04em"
  mono:
    fontFamily: "ui-monospace, \"SF Mono\", \"JetBrains Mono\", Menlo, Consolas, monospace"
    fontSize: "0.875rem"
    fontWeight: 400
    lineHeight: 1.55
rounded:
  sm: "6px"
  md: "10px"
  lg: "14px"
  pill: "9999px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  xl: "24px"
components:
  button-primary:
    backgroundColor: "{colors.light-accent}"
    textColor: "{colors.light-accent-fg}"
    rounded: "{rounded.sm}"
    padding: "8px 14px"
  button-primary-hover:
    backgroundColor: "{colors.light-accent-strong}"
  button-secondary:
    backgroundColor: "{colors.light-bg-elevated}"
    textColor: "{colors.light-fg}"
    rounded: "{rounded.sm}"
    padding: "8px 14px"
  button-danger:
    backgroundColor: "{colors.light-danger-solid}"
    textColor: "{colors.light-danger-fg}"
    rounded: "{rounded.sm}"
    padding: "8px 14px"
  input-field:
    backgroundColor: "{colors.light-bg}"
    textColor: "{colors.light-fg}"
    rounded: "{rounded.sm}"
    padding: "8px 12px"
  modal-dialog:
    backgroundColor: "{colors.light-bg-elevated}"
    textColor: "{colors.light-fg}"
    rounded: "{rounded.lg}"
    padding: "20px"
  popover-menu:
    backgroundColor: "{colors.light-bg-elevated}"
    textColor: "{colors.light-fg}"
    rounded: "{rounded.md}"
    padding: "6px"
  chip-pill:
    backgroundColor: "{colors.light-bg-list}"
    textColor: "{colors.light-fg-dim}"
    rounded: "{rounded.pill}"
    padding: "2px 8px"
---

# Design System: Notes P2P

## Overview
**Creative North Star: "The Quiet Notebook" («Тихий блокнот»)**

Notes P2P — инструмент в режиме **Operate + Read**: пользователь приходит сюда писать, структурировать мысли, сверять задачи и синхронизировать устройства без визуального шума. Интерфейс должен ощущаться как быстрая нативная утилита (близкая по сдержанности к Apple Notes и Bear), где рабочая область заметок выходит на первый план, а панели навигации, кнопки и модальные окна не конкурируют с текстом.

Визуальная система строится на тональном разделении трёх рабочих поверхностей, чётких границах в `1px` и единственном сдержанном бирюзовом акценте (teal). Мы сознательно отказываемся от декоративных градиентов, «стеклянного» размытия без задачи, тяжёлых теней на карточках, односторонних акцентных полос сбоку у скруглённых блоков и вычурной хореографии анимаций.

**Key Characteristics:**
- Тональная иерархия трёх панелей: Сайдбар (`--bg-side`) → Список (`--bg-list`) → Редактор (`--bg`), с различимым разделением в обеих темах.
- Единственный спокойный акцент (teal) только для главного действия, активного выбора и фокуса.
- Нативные веб-примитивы (`<dialog>`, `[popover]`, `<details>`, `<meter>`, `<progress>`) с учётом ограничений WKWebView, WebView2 и Android WebView.
- Компактная плотность на десктопе и полноценные touch-мишени (`≥ 40–44px`) на мобильных экранах.

## Colors
Палитра опирается на холодно-нейтральные сланцевые поверхности и один бирюзовый акцент; все пары текста, кнопок и статусных плашек в светлой и тёмной темах проходят порог контрастности **WCAG AA (≥ 4.5:1)**.

### Primary & Accent
- **Deep Teal Light (`--accent`):** `#0f766e` на `--accent-fg` (`#ffffff`) даёт **5.47:1** (заменяет прежний `#0d9488`, который давал `3.74:1`). Hover-состояние `--accent-strong` (`#115e59`) даёт **7.58:1**.
- **Mint Teal Dark (`--accent`):** `#2dd4bf` с тёмным текстом `--accent-fg` (`#062220`) даёт **8.97:1**; `--accent-strong` (`#5eead4`) используется для ссылок и активного текста (**11.29:1**).
- **Soft Selection (`--bg-sel` / `--sel-fg`):** `#d9ecea` / `#0d5c56` (**6.39:1**) в светлой теме и `#1d3534` / `#5eead4` (**8.81:1**) в тёмной — для активной папки, выбранной заметки и чипа «Сегодня».

### Neutral Surfaces & Text
- **Светлые поверхности:** три мягких шага от чистого листа редактора (`--bg: #ffffff`), через список заметок (`--bg-list: #f7fafa`), к навигации (`--bg-side: #f2f5f5`), разделённые тонкой границей `--border: rgba(15, 45, 45, 0.10)`.
- **Тёмные поверхности:** явная трёхступенчатая лестница без «слипания» колонок — редактор `--bg: #101515`, список `--bg-list: #151c1c`, сайдбар `--bg-side: #1a2222`, приподнятые модалки и поповеры `--bg-elevated: #202a2a`.
- **Типографические нейтрали:** основной текст `#142020` / `#e8efef` (**> 15:1**), вторичный `--fg-dim` `#4e5f5f` (светлая, **6.13:1**) и `#93a8a8` (тёмная, **6.49:1**).

### Semantic & Syntax
- **Danger (`--danger` / `--danger-solid` / `--danger-fg`):** для текста и иконок в светлой теме `#c81e1e` (**5.74:1**), в тёмной `#f87171` (**6.66:1**). Для залитых кнопок удаления и баннера ошибок используется `--danger-solid` (`#c81e1e` в светлой, `#dc2626` в тёмной) с белым `--danger-fg: #ffffff` (**4.83:1**, исправляет провал `2.77:1`).
- **Success (`--ok`) & Warning (`--warn`):** `#15803d` (**5.02:1**) и `#b45309` (**5.02:1**) в светлой теме; `#4ade80` и `#fbbf24` в тёмной. На мягких плашках (`--danger-soft`, `--warn-soft`) используются согласованные тёмные оттенки текста (`#b91c1c` / `#92400e`).
- **Синтаксис кода (`--code-bg`):** в светлой теме `#f1f5f5`, строковый токен `--tok-str: #0f766e` (**4.98:1**), комментарии `--tok-cmt: #526374` (**5.63:1**).

### Single Source of Truth for Theme
`initPrefs()` всегда резолвит итоговую тему на `<html>` в `data-theme="light"` или `data-theme="dark"` (подписываясь на `prefers-color-scheme` в режиме `system`). Это исключает дублирование 26 CSS-переменных в `app.css` и гарантирует, что `@custom-variant dark` в Tailwind v4 всегда совпадает с CSS-токенами.

### Named Rules
- **The Quiet Surface Rule.** Лист редактора (`--bg`) всегда остаётся самой спокойной и контрастной поверхностью; второстепенные панели сдвигаются тонально, без теней и градиентов.
- **The Contrast Floor Rule.** Ни один интерактивный элемент, кнопка статуса, вторичная подпись или токен кода не опускается ниже 4.5:1 (AA) для обычного текста.
- **The Signal-Only Accent Rule.** Цвет `--accent` обозначает только первичное действие, текущий выбор и фокус; запрещено красить им декоративные рамки или неактивные карточки.

## Typography
Интерфейс использует системную гарнитуру ОС (`-apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", Roboto, sans-serif`) без загрузки внешних веб-шрифтов. Внутри редактора (`.np-editor-body`) сохраняется выбор пользователя: `sans`, `serif` (`"New York", Georgia, "Charter", "Times New Roman", serif`) или `mono` (`ui-monospace, "SF Mono", "JetBrains Mono", Menlo, Consolas, monospace`).

### Hierarchy
- **Headline / Note First Line (`1.55em`, weight `700`, line-height `1.25`):** заголовок первой строки заметки — применяется строго к `:is(p, h1):first-child`, а не через `*`, чтобы списки, цитаты и код в первой строке не раздувались.
- **Section Heading `h2` / `h3` (`1.28em` / `1.1em`, weight `600`, line-height `1.3`):** внутренние подзаголовки в заметках.
- **Modal / Pane Title (`1rem` / `16px`, weight `600`, line-height `1.35`):** заголовки модальных окон и панелей.
- **Editor Body (`1rem` / `16px`, weight `400`, line-height `1.6`, measure `65–72ch`):** межстрочный и межабзацный ритм `0.5em 0` для комфортного чтения длинных заметок.
- **UI Body & Controls (`0.875rem` / `14px`, weight `400–500`, line-height `1.45`):** элементы форм, кнопки, списки задач.
- **Label / Section Eyebrow (`0.75rem` / `12px`, weight `600`, tracking `0.04em`, uppercase):** заголовки секций сайдбара и настроек.
- **Numeric Badges & Dates (`tabular-nums`):** обязательный `font-variant-numeric: tabular-nums` для счётчиков папок, тегов, дат календаря и прогресса обновлений.

Насыщенности строго ограничены стандартным набором **`400` / `500` / `600` / `700`** (запрещены `550` и `650`, которые нестабильно округляются в Windows WebView2 и Android WebView).

## Layout
- **Десктоп (`≥ 1024px`):** фиксированные 3 колонки: `Sidebar` (`232px`) · `NoteList` (`300px`) · `Editor` (`1fr`, внутренняя колонка текста ограничена `max-w-[72ch]` с комфортным дыханием).
- **Промежуточный десктоп (`760px – 1023px`):** `Sidebar` сворачивается в выдвижную шторку (toggle-кнопка в шапке списка), оставляя на экране 2 панели (`NoteList 280px` + `Editor 1fr`) и не сжимая текст редактора до узкой полосы.
- **Мобильный (`< 760px`):** однопанельная навигация с учётом 4-сторонних safe-area отступов (`safe-area-inset-top/bottom/left/right`) и динамической высоты вьюпорта (`100dvh`, без статичных `vh` под виртуальной клавиатурой).
- **Единая линия шапок (`48px` / `h-12`):** верхние панели всех трёх колонок (или активной панели на мобильном) выровнены по единой высоте `48px` с нижней границей `1px solid var(--border)`.
- **Touch-цели:** на десктопе (`pointer: fine`) допускаются компактные иконочные кнопки `28–32px`; на сенсорных устройствах (`@media (pointer: coarse)` или узкий экран) все интерактивные элементы и чекбоксы расширяют зону нажатия до **`≥ 40–44px`** (при сохранении визуальной компактности через `min-height`/`::after` hit-slop).

### Навигация и пользовательские сценарии

#### 1. Android (`< 760px`) — Вариант A: Заметки как главный экран + нижний таббар
- **Стартовый экран:** приложение открывается сразу на **списке заметок** (а не в меню папок). Сверху: кнопка шторки папок («Папки»), заголовок («Все заметки» или имя папки) и кнопка настроек `⚙`. Под шапкой — строка поиска и горизонтальная лента чипов тегов (`Все`, `#тег1`, ...), позволяющая фильтровать заметки в один тап.
- **Главное действие в зоне большого пальца (thumb zone):** кнопка `+ Новая заметка` располагается внизу экрана над таббаром (а не в правом верхнем углу шапки).
- **Нижний таббар (`56px + var(--safe-bottom)`):** 4 корневые вкладки — **Заметки** · **Задачи** · **Сейф** · **Устройства** (с зелёной точкой, если есть онлайн-пиры). Таббар скрывается при входе в Редактор, Настройки или Настройки сейфа, освобождая всю высоту экрана.
- **Папки и Корзина:** открываются боковой шторкой (drawer) по кнопке «Папки» в шапке экрана Заметок, а не через стрелку `<` «назад в главное меню».
- **Задачи (прямой вход в «Сегодня»):** вкладка «Задачи» открывается сразу на списке **Сегодня** без промежуточного экрана-меню; переключение (`Сегодня · Входящие · Предстоящие · Чеклисты`) вынесено в горизонтальные чипы сверху.
- **Сейф и логика блокировки:**
  - Если Сейф заблокирован, вкладка «Сейф» показывает экран ввода пароля (`VaultGate`).
  - В открытом Сейфе шапка разгружена: заголовок «Сейф», явная кнопка `🔒 Заблокировать`, меню `⋯` (Корзина сейфа / Настройки сейфа); создание новой секретной заметки — нижней кнопкой `+ В сейф`.
  - **Ручная блокировка Сейфа (`🔒`)** возвращает пользователя на вкладку **Заметки** (`Все заметки`) и показывает короткий тост «Сейф заблокирован» (не оставляя перед экраном разблокировки). Автоблокировка по сворачиванию/таймауту блокирует данные и при возврате требует пароль на экране Сейфа.
- **Настройки на Android:** открываются как полноэкранный лист с шапкой `← Настройки`, а не в виде тесной центрированной модалки.

#### 2. Стек системной кнопки `Back` на Android (обязательный инвариант)
Одиночный флаг `backEntry` заменяется на явный стек состояний, чтобы системный жест/кнопка `Back` всегда закрывала текущий слой, а не приложение. Порядок приоритета:
1. Открытый `[popover]` или `<dialog>` → закрыть оверлей.
2. Открытая шторка папок или активный ввод поиска → закрыть шторку / сбросить поиск.
3. Редактор заметки → вернуться на **экран-источник** (если заметка открыта из Задач — вернуться в Задачи; если из Сейфа — в Сейф; если из папки — в папку).
4. Полноэкранные Настройки или Настройки сейфа → вернуться к предыдущему экрану.
5. Выбранная папка / Корзина или вкладка `Задачи` / `Сейф` / `Устройства` → вернуться на корневой экран «Все заметки».
6. Только при пустом стеке на корневом экране «Все заметки» → передать `Back` системе (свернуть/закрыть приложение).

#### 3. Десктоп (`≥ 760px`) — минимальные точечные уточнения
- Привычная 3-панельная модель (`Sidebar` · `NoteList` · `Editor`) сохраняется без переделки архитектуры.
- При наличии заметок на старте автоматически выбирается первая/последняя открытая заметка, чтобы не держать правые 60% окна пустыми.
- Ручная блокировка Сейфа переводит на «Все заметки» + тост «Сейф заблокирован».
- На средних ширинах (`760–1023px`) сайдбар может сворачиваться кнопкой в шапке списка, чтобы редактор не сжимался.

## Elevation & Depth
Основной каркас интерфейса плоский: глубина между панелями передаётся сменой фона (`--bg-side` → `--bg-list` → `--bg`) и разделителями `1px solid var(--border)`, без теней.

### Shadow Vocabulary
- **Flat Pane (`box-shadow: none`):** сайдбар, список заметок, карточки настроек (`border: 1px solid var(--border)`).
- **Popover / Floating Menu (`0 8px 24px rgba(0, 0, 0, 0.14)` в светлой теме; `0 10px 28px rgba(0, 0, 0, 0.45)` + `1px solid var(--border)` в тёмной):** выпадающие календари, пикер тегов, меню действий.
- **Modal Dialog (`0 20px 48px rgba(0, 0, 0, 0.22)` в светлой теме; `0 24px 56px rgba(0, 0, 0, 0.55)` + `1px solid var(--border)` в тёмной):** модальные диалоги в Top Layer на фоне `::backdrop` (`rgba(10, 16, 16, 0.45)`).
- **Top Layer вместо `z-index`:** модалки (`<dialog>.showModal()`) и поповеры (`[popover="auto"]`) рендерятся браузерным Top Layer, исключая конфликты `z-index` между тулбаром, поповерами, баннерами и тостами.

## Shapes
Используется единая 4-ступенчатая шкала скруглений:
- **`sm` (`6px`):** кнопки, поля ввода, элементы меню, инлайн-блоки кода.
- **`md` (`10px`):** карточки настроек/сейфа, блоки кода, поповеры, элементы списка заметок.
- **`lg` (`14px`):** модальные окна `<dialog>`.
- **`pill` (`9999px`):** теги, чипы сроков задач (`Сегодня`, `Просрочено`), бейджи счётчиков.

Для строк списка заметок (`border-radius: 10px`) разделители реализуются **внутренним inset псевдоэлементом** (`::after` с отступами по краям, скрываемый при `:hover` / `.active` / `:last-child`), чтобы исключить загнутые концы у `border-bottom`.

## Components
Все повторяющиеся примитивы выносятся в общие классы/компоненты и поддерживают 6 обязательных состояний: `default`, `hover`, `focus-visible`, `active` (`scale(0.98)` для кнопок), `disabled` (`opacity: 0.48`), `error`. Переходы: `150–180ms cubic-bezier(0.2, 0, 0, 1)` с обязательным уважением `@media (prefers-reduced-motion: reduce)`.

- **Buttons:**
  - *Primary:* заливка `--accent`, текст `--accent-fg`, hover `--accent-strong`.
  - *Secondary:* фон `--bg-elevated`, текст `--fg`, граница `1px solid var(--border)`, hover `--bg-hover`.
  - *Ghost / Icon:* прозрачный фон, текст `--fg-dim`, hover `--bg-hover` + `--fg`; обязательный `aria-label` и `type="button"`.
  - *Danger:* заливка `--danger-solid` + текст `--danger-fg` для подтверждения деструктивных действий; мягкий вариант `--danger-soft` + `--danger-soft-fg` для инлайн-предупреждений.
- **Inputs & Password Fields:** высота от `36px` (десктоп) / `42px` (coarse pointer), фон `--bg`, граница `1px solid var(--border)`, при `:focus-visible` кольцо `0 0 0 2px var(--accent-soft)` + цвет границы `--accent`; поля пароля включают кнопку «Показать/скрыть пароль» и семантический `autocomplete`.
- **Segmented Controls:** единый стиль (контейнер `--bg-list`, активная вкладка `--bg-elevated` с лёгкой тенью и радиусом `6px`), семантика `role="radiogroup"` / `role="radio"` / `aria-checked`.
- **ModalDialog (`<dialog>`):** единая обёртка на нативном `<dialog>` с `showModal()`, `aria-labelledby`, видимой кнопкой закрытия, `overscroll-behavior: contain` на диалоге и `::backdrop`, и 10-строчным click-outside фолбэком для WKWebView.
- **Popovers (`[popover="auto"]`):** общий компонент для выбора даты (`DueDatePopover`) и тегов с автоматическим light-dismiss и JS-позиционированием через `getBoundingClientRect()` (переворот вверх/влево у границ экрана и `visualViewport`).
- **Sidebar Folder Row:** кнопка-шеврон раскрытия (`aria-expanded`) и кнопка выбора папки являются **соседними элементами** внутри `<li>`, а не вложенными; строка действий `.actions` видна и при `:hover`, и при `:focus-within`, а переупорядочивание/перенос папки имеет не только DnD, но и меню/кнопки перемещения.
- **Toast & Error Banner:** разведены по вертикали (с учётом `--safe-bottom`), ошибка не перекрывает тост, содержит кнопку закрытия и `role="alert"`, а таймер скрытия сбрасывается при новом сообщении.

## Do's and Don'ts

### Do:
- **Do** использовать только стандартные насыщенности шрифта (`400`, `500`, `600`, `700`) и `tabular-nums` для счётчиков и дат.
- **Do** задавать глобальный `:focus-visible` (`2px solid var(--accent)`, `outline-offset: 2px`) на всех кнопках, ссылках, табах и инпутах (включая стилизацию `:focus-within` вокруг составных полей поиска).
- **Do** заменять все `window.confirm()` / `window.alert()` и ручные `<div role="dialog">` на единый нативный `<ModalDialog>`.
- **Do** соблюдать **политику совместимости WebView (macOS WKWebView · Windows WebView2 · Android WebView)**: использовать фичи Baseline Widely Available без полифиллов, для `<dialog closedby="any">` держать обязательный click-outside фолбэк для Safari, а для `[popover="auto"]` использовать `getBoundingClientRect()` flip вместо опоры только на CSS Anchor Positioning.
- **Do** проверять `e.isComposing` перед перехватом `Enter` в инпутах и использовать `el.replaceChildren()` вместо `el.innerHTML = ""`.
- **Do** поддерживать на Android полноценный стек системной кнопки `Back` (оверлей → шторка → редактор в источник → вкладка/папка → «Все заметки» → выход) и возвращать в «Все заметки» при ручной блокировке Сейфа.

### Don't:
- **Don't** вкладывать интерактивные элементы (`<span role="button">`, `<button>`, `<a>`) внутрь других `<button>`.
- **Don't** использовать `opacity` ниже уровня, при котором текст падает ниже 4.5:1 контраста, и не класть белый текст на пастельный `--danger` (`#f87171`) в тёмной теме.
- **Don't** использовать селектор `.note-editor > *:first-child` — только `:is(p, h1):first-child`.
- **Don't** размещать основную кнопку создания заметки на Android в правом верхнем углу — она должна находиться в нижней зоне большого пальца (thumb zone).
- **Don't** оставлять пользователя перед экраном ввода пароля `VaultGate` после ручного нажатия «Заблокировать Сейф».
- **Don't** прятать действия заметки в одну переполненную строку тулбара без явного меню/доступа на мобильных экранах и не вешать критичное редактирование только на `dblclick`.
- **Don't** использовать `border-left: 4px solid ...` сбоку у скруглённых блоков в приложении (используйте полную рамку, мягкую заливку или иконку); исключение — только печатный `@media print` лист восстановления при необходимости.
