# 深浅色模式（与颜色主题正交）

> 状态：计划，未开工（2026-12-16）。建议分支 `v4.7.2/feat/dark-mode`（版本以开工时的版本分支为准）。

## 总体设计思路

把「深浅色」做成和「颜色主题」正交的第二个维度：颜色主题决定色相（主色、点缀色、文字的色调），深浅色决定明暗方向（底色、表面、
文字是浅底深字还是深底浅字）。每个颜色主题的 JSON 从一套 `vars` 改成 `light` / `dark` 两套；`tokens.css` 里所有「从白色混出来」
的派生 token 改成从一个底色变量 `--kb-base` 混色，暗色块只换底色和少数不能靠换底色推出来的 token（阴影、遮罩、毛玻璃、弹层面），
所以五个主题的暗色只需各给一套基色。页面上只有一个开关：`<html data-kb-scheme="light|dark">`，它是**解析后的结果**而不是设置值；
主题的两套变量都写成以它为条件的样式规则，切换深浅色只是改这一个属性，不重新写任何变量。

设置 `appearance` 取 `light` / `dark` / `system` 三个值，存在后端（core `Settings`）。放后端的原因是原生层要在页面加载之前就知道它：
主窗口的 `html` / `body` 是透明的，透出来的是 CEF 浏览器的底色，现在恒为白——首帧、页面重载时整窗闪白，这就是「默认的白色应用背景」，
暗色下要换成深色；Chromium 的配色方案（`prefers-color-scheme`、原生滚动条与表单控件、畅游里外部网页的深浅）也只能由 Rust 侧在 CEF
上设；Android 的系统栏与畅游原生工具栏同理。数据流是单向的：设置 → 后端解析 → 原生层（底色、配色方案）；前端只消费，解析规则是
「设置为 `system` 时看 `matchMedia("(prefers-color-scheme: dark)")`，否则就是设置值」，结果写到 `data-kb-scheme`。

关键决策：

1. **运行时深浅的信号源优先用 Chromium 的配色方案（方案 A）**：后端在全局 RequestContext 上调 `set_chrome_color_scheme(LIGHT|DARK|SYSTEM)`，
   页面里的 `prefers-color-scheme` 就等于用户的选择（`system` 时由 Chromium 跟随系统、系统变了实时通知页面）。这样启动页在 settings
   store 建立之前也能同步拿到正确的深浅，不需要额外 IPC，也不需要注入脚本。它成立的前提由 P0 预研确认（Alloy 风格的窗口浏览器是否吃
   这个设置、Linux 上的 CEF 能否跟随桌面的深浅）；不成立就退回**方案 B**：建窗时用初始化脚本把解析后的深浅写到 `<html>` 上，
   系统深浅的变化由后端监听，经 `setting-change` 推一个派生的「生效深浅」。两种方案下前端的解析规则相同，区别只在 `system` 的信号从哪来。
2. **主题变量从 `<html>` 行内样式改成一个 `<style>` 元素里的规则**（`:root[data-kb-theme="<id>"][data-kb-scheme="light|dark"]`）：
   行内样式只能放一套变量，切深浅就得 JS 重写；规则带三个属性选择器，特异性高于 `tokens.css` 的暗色块（两个），与样式表注入的先后无关
   （dev 下样式表是逐个注入的）。
3. **颜色主题仍是前端本地设置**（localStorage），只有 `appearance` 进后端；Web 版没有可写的后端设置，`appearance` 走 localStorage、缺省跟随浏览器。
4. **「默认的白色应用背景调黑」落在两处**：CEF 浏览器的原生底色（P1）与 `tokens.css` 里所有从白混出来的底与表面（P2 的 `--kb-base`）。
   两者的暗色取同一个值（Rust 常量与 `tokens.css` 注释互相指向），首帧原生底色与页面画出来的底色不跳变。

## 待定（开工前拍板）

- **默认值**：`system`（推荐，同大多数应用与系统设置）还是 `light`（升级后外观不变）。下文按 `system` 写。
- **主题 JSON 新格式**（P2 点 2）：旧格式不兼容，目前只有内置主题、没有用户主题，直接改。
- **外部网页跟随应用深浅**：方案 A 下畅游 / 爬虫窗口与主窗口共用全局 RequestContext，外部网页的 `prefers-color-scheme` 跟随应用设置
  （同 Chrome 的「外观 → 模式」）。若不想要，就得给它们单独的 RequestContext，代价是 Cookie / 登录态分家，不推荐。

## 现状锚点

**a. 主题只有一套变量，写在 `<html>` 行内样式上**（`apps/kabegame/src/theme/colorTheme.ts`）

```ts
export interface ColorTheme {
  id: string;
  name: Record<string, string>;
  vars: Record<string, string>; // 现状：只有一套，没有深浅之分
}

export function applyColorTheme(id: string | null | undefined): void {
  if (typeof document === "undefined") return;
  const theme = findColorTheme(id);
  const style = document.documentElement.style;
  for (const name of appliedVars) style.removeProperty(name);
  for (const [name, value] of Object.entries(theme.vars)) style.setProperty(name, value); // 现状：逐个写行内样式
  appliedVars = Object.keys(theme.vars);
  document.documentElement.dataset.kbTheme = theme.id;
}
```

**b. 主题 JSON**（`apps/kabegame/src/theme/builtin/anime-pink.json`，五个内置主题同形）

```json
{
  "id": "anime-pink",
  "name": { "default": "Anime Pink", "zh": "动漫粉", "...": "..." },
  "vars": {
    "--kb-primary": "#ff6b9d",
    "--kb-primary-hover": "#e8557f",
    "--kb-secondary": "#a78bfa",
    "--kb-fg": "#4a154b",
    "--kb-fg-regular": "#5e2a63",
    "--kb-fg-muted": "#7c3aed",
    "--kb-fg-subtle": "#a78bfa"
  }
}
```

**c. 派生 token 写死从白色混出来**（`apps/kabegame/src/styles/tokens.css` 的 `:root`，节选）

```css
:root {
  --kb-primary-soft: color-mix(in srgb, var(--kb-primary) 16%, #ffffff);   /* 现状：底色写死白 */
  --kb-bg: linear-gradient(135deg,
    color-mix(in srgb, var(--kb-primary) 6%, #ffffff) 0%,
    color-mix(in srgb, var(--kb-secondary) 12%, #ffffff) 100%);
  --kb-bg-titlebar: color-mix(in srgb, var(--kb-primary) 7%, #ffffff);
  --kb-glass: rgba(255, 255, 255, 0.28);
  --kb-surface: rgba(255, 255, 255, 0.74);
  --kb-surface-raised: #ffffff;
  --kb-fill: color-mix(in srgb, var(--kb-primary) 11%, #ffffff);
  --kb-overlay: rgba(16, 14, 20, 0.32);
  /* 现状：没有 color-scheme，原生滚动条与表单控件恒为浅色；没有暗色块 */
}
```

**d. 页面根是透明的，透出 CEF 底色**（`apps/kabegame/index.html`）

```html
<html lang="zh-CN" style="background: transparent">
  ...
  <body style="background: transparent">
```

**e. 窗口浏览器用默认 BrowserSettings，底色恒为白**（`src-tauri/tauri-runtime-kbcef/src/webview.rs`）

```rust
let browser_view = browser_view_create(
    Some(&mut prepared.client),
    Some(&CefString::from(prepared.url.as_str())),
    Some(&BrowserSettings::default()), // 现状：background_color 为 0 → 取 CefSettings 的缺省（白）
    Some(&mut prepared.extra_info),
    None,
    Some(&mut delegate),
)
```

**f. runtime 不支持改底色，主题查询写死浅色**（`tauri-runtime-kbcef/src/window.rs`、`webview.rs`、`runtime.rs`）

```rust
fn set_background_color(&self, _color: Option<Color>) -> Result<()> {
    Ok(()) // 现状：窗口与 webview 两处都是空实现
}

WindowGetterKind::Theme => Box::new(Theme::Light), // 现状：runtime.rs 两处，恒报浅色
```

全局 `Settings`（`runtime.rs` 的 `initialize_cef`）没有设 `background_color`；也没有任何地方调 `RequestContext::set_chrome_color_scheme`
（cef-rs 绑定里有：`set_chrome_color_scheme(&self, variant: ColorVariant, user_color: u32)`，`ColorVariant::{SYSTEM, LIGHT, DARK}`）。

**g. 启动与跟随**（`bootstrap/app.ts`、`App.vue`、`stores/settingsDescriptors.ts`）

```ts
// bootstrap/app.ts：颜色主题先于启动页应用（同步读 localStorage）
applyStoredColorTheme(localSettingStorageKey("colorTheme"));

// App.vue：之后跟随设置
watch(() => settingsStore.values.colorTheme, (id) => applyColorTheme(id));

// settingsDescriptors.ts：颜色主题是前端本地设置；没有深浅色设置
frontendLocal("colorTheme", DEFAULT_COLOR_THEME_ID),
```

**h. 用 JS 读算好的颜色的消费者**（换深浅后要重读）

```ts
// components/window/WindowTitleBar.vue：把标题栏底色报成 <meta name="theme-color">（Linux 原生窗口按钮据此取图标颜色）
themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["style", "class"] }); // 现状：只看 style / class
themeObserver.observe(document.head, { childList: true });

// components/common/ImagePluginDescriptionPanel.vue：插件详情 iframe 是独立文档，用探测节点把 --kb-* 算成具体颜色写进 srcdoc
const textPrimary = snapColor("color", "var(--kb-fg)");
const bgCard = snapColor("backgroundColor", "var(--kb-surface-raised)"); // 现状：只在生成 srcdoc 时算一次
```

**i. 后端枚举设置的现成写法**（`kabegame-core/src/settings/mod.rs` 的 `WpeScenePostprocess`）：`SettingKey` 变体 + 缺省值 +
`from_json` 校验 + key 名 + `get_*` / `set_*`（`set_*` 校验后 `emit_setting_change`），`commands/settings.rs` 两个命令、`lib.rs` 注册，
前端 `tauri("wpeScenePostprocess", "get_…", "set_…", "value")`。`appearance` 照抄这条链。

**j. 写死黑白的地方**：`apps/kabegame/src` 下 48 个文件、148 处（`#fff` / `white` / `rgba(255,255,255…)` / `#000` / `rgba(0,0,0…)` 等，
不含 `tokens.css`），多数在图片 / 视频上的浮层（预览、视频控制条、Lightbox），深色下本来就该是这样；真正画在界面表面上的是少数，见 P4。

**k. Android**：`values/themes.xml` 与 `values-night/themes.xml` 都是 `Theme.MaterialComponents.DayNight.NoActionBar`，原生部分跟随系统夜间模式，
不跟应用设置；WebView 的 `prefers-color-scheme` 是否跟随、应用强制深浅时怎么处理，未验证。

---

## P0 — 预研（不改产品代码）

目的：定下方案 A / B，并量清楚各平台的原生行为。结论写回本文件「P0 结论」一节，再开 P1。

- **新增**（临时实验，验完删除，带 `// DEBUG-dark-mode`）
  - 在 `initialize_cef` 之后对全局 RequestContext 调 `set_chrome_color_scheme`，dev 应用里用 `kabegame-chromium` 求值
    `matchMedia("(prefers-color-scheme: dark)").matches` 并截图滚动条 / `<select>`：
    > 说明：分别验 LIGHT / DARK / SYSTEM；SYSTEM 下切系统深浅，看 `change` 事件是否实时到达。三个桌面平台各验一次；
    > Linux 验 GNOME（xdg 门户 `org.freedesktop.appearance color-scheme`）、KDE、niri。
  - `BrowserSettings.background_color` 设深色，看首帧与重载时是否还闪白；`CefView::set_background_color`（BrowserView）运行中改，看重载前的底色是否跟着变。
  - Android：系统切深浅、应用内 `AppCompatDelegate.setDefaultNightMode` / `localNightMode` 各一次，看系统 WebView 的 `prefers-color-scheme`
    与 `MainActivity` 是否被重建（重建对主 WebView 是高风险，见 `cocs/surf/ANDROID_SURF.md` 的重建交接）。
- **产出**：P0 结论表（平台 × 项目 × 结果），方案 A / B 的选择及理由。

## P1 — 后端设置与原生底色

### 点 1 — core 设置 `appearance`（`kabegame-core/src/settings/mod.rs`）
- **新增**
  - `SettingKey::Appearance`，缺省 `system`，只接受 `light` / `dark` / `system`；`get_appearance` / `set_appearance`。
    > 说明：照 `WpeScenePostprocess` 的整条链（缺省值、`from_json`、key 名 `appearance`、全量 key 列表、`emit_setting_change`）；加单测拒绝未知值。

```rust
/// 深浅色：light / dark / system（跟随系统）。与前端本地的颜色主题正交；原生底色与 CEF 配色方案按它设
Appearance, // 新增

const DEFAULT_APPEARANCE: &str = "system"; // 新增（默认值待定）

pub(crate) fn is_appearance(value: &str) -> bool {
    matches!(value, "light" | "dark" | "system") // 新增
}

pub fn set_appearance(&self, value: String) -> Result<(), String> { // 新增
    if !is_appearance(&value) {
        return Err(format!("无效的深浅色：{value}"));
    }
    // 写 cell → emit_setting_change，同 set_wpe_scene_postprocess
}
```

### 点 2 — 命令（`kabegame/src/commands/settings.rs`、`lib.rs`）
- **新增**
  - `get_appearance` / `set_appearance`，注册进 `generate_handler!`（主窗口免 ACL，不用写 permissions）。
    > 说明：Web 版前端不用它们（走 localStorage），不必进 Web JSON-RPC 注册表；`get_settings` 批量读取自动带上。

### 点 3 — 解析与原生层（`kabegame/src/appearance.rs`，桌面）
- **新增**
  - 解析生效深浅：设置为 `system` 时读系统（Windows 注册表 `AppsUseLightTheme`，已有 `winreg`；macOS `NSApp.effectiveAppearance`；
    Linux xdg 门户 `org.freedesktop.appearance color-scheme`，已有 `zbus`），读不到当浅色。
    > 说明：方案 A 下它只用于建窗时的原生底色；方案 B 下还要监听系统变化并推给前端。
  - 原生底色常量，与 `tokens.css` 暗色块的 `--kb-base` 同值。
  - `apply`：设 CEF 配色方案（方案 A）、给已开的主窗口 / 畅游窗口改底色；订阅 `appearance` 的 `setting-change` 后重做。

```rust
pub enum Scheme { Light, Dark }                         // 新增

/// 原生底色。暗色与 tokens.css `:root[data-kb-scheme="dark"]` 的 `--kb-base` 同值，改一处要改另一处
pub const LIGHT_BACKDROP: Color = Color(0xff, 0xff, 0xff, 0xff); // 新增
pub const DARK_BACKDROP: Color = Color(0x17, 0x14, 0x1b, 0xff);  // 新增（取值在 P3 定稿）

pub fn effective_scheme() -> Scheme { /* 设置值，或 system 时读系统 */ }   // 新增
pub fn backdrop() -> Color { /* 按 effective_scheme 取上面两个之一 */ }   // 新增
pub fn apply(app: &AppHandle) { /* set_color_scheme + 各窗口 set_background_color */ } // 新增
```

### 点 4 — runtime 支持底色与配色方案（`tauri-runtime-kbcef`）
- **新增**
  - `pub fn set_color_scheme(scheme: ColorSchemeVariant)`：在全局 RequestContext 上 `set_chrome_color_scheme(variant, 0)`；
    CEF 初始化之前调用时先记下，初始化后补设（同 `custom_titlebar` 的登记方式）。
- **修改**
  - 窗口浏览器建法：`BrowserSettings.background_color` 取 webview / 窗口配置里的 `background_color`（Tauri 的
    `WebviewWindowBuilder::background_color`），没给时保持 0。
  - 窗口与 webview 的 `set_background_color`：从空实现改成在主线程对 BrowserView 调 `set_background_color`。

```rust
let browser_view = browser_view_create(
    Some(&mut prepared.client),
    Some(&CefString::from(prepared.url.as_str())),
    Some(&BrowserSettings {
        background_color: background_argb(&pending), // 修改：取建窗配置的底色，没给为 0
        ..Default::default()
    }),
    Some(&mut prepared.extra_info),
    None,
    Some(&mut delegate),
)

fn set_background_color(&self, color: Option<Color>) -> Result<()> {
    self.send_set(runtime::WindowSet::BackgroundColor(color)) // 修改：原来是空实现
}
```

### 点 5 — 建窗（`kabegame/src/startup.rs`，畅游窗口的建窗处）
- **修改**
  - 主窗口与畅游窗口建窗时 `.background_color(appearance::backdrop())`；CEF 初始化后、建主窗口前调一次 `appearance::apply`。
    > 说明：壁纸窗口不动（画面本来就铺满）；爬虫窗口通常不可见，跟随即可。

### 点 6 — 文档与回归
- **修改**：`tauri-runtime-kbcef/README.md`（底色与配色方案两个新能力）、`versions/latest/regression.md`（P1 用例）。

## P2 — 前端深浅色基础设施

### 点 1 — `tokens.css` 拆出底色与暗色块
- **新增**
  - `--kb-base`（浅色 `#ffffff`）；`color-scheme: light`；`:root[data-kb-scheme="dark"]` 块：换 `--kb-base`、`color-scheme: dark`，
    以及换底色推不出来的 token（`--kb-surface-raised` 比底亮一阶、`--kb-primary-fg`、`--kb-glass*`、`--kb-overlay`、四档阴影），
    外加默认主题（动漫粉）的暗色基色。
- **修改**
  - 所有 `color-mix(…, #ffffff)` 改成 `color-mix(…, var(--kb-base))`，`rgba(255, 255, 255, a)` 改成 `color-mix(in srgb, var(--kb-base) a%, transparent)`。
    > 说明：自定义属性在同一个元素上声明时，`--kb-base` 被暗色块覆盖后这些派生值随之重算，不用在暗色块里重写。

```css
:root {
  --kb-base: #ffffff;                                                   /* 新增：所有浅阶、底与表面从它混出来 */
  color-scheme: light;                                                  /* 新增：原生滚动条与表单控件 */
  --kb-primary-soft: color-mix(in srgb, var(--kb-primary) 16%, var(--kb-base)); /* 修改：#ffffff → var(--kb-base) */
  --kb-surface: color-mix(in srgb, var(--kb-base) 74%, transparent);   /* 修改：原 rgba(255, 255, 255, 0.74) */
  --kb-surface-raised: var(--kb-base);                                  /* 修改：原 #ffffff */
}

:root[data-kb-scheme="dark"] {                                          /* 新增 */
  --kb-base: #17141b;                    /* 与 appearance.rs 的 DARK_BACKDROP 同值 */
  color-scheme: dark;
  --kb-surface-raised: color-mix(in srgb, var(--kb-base) 90%, #ffffff);
  --kb-overlay: rgba(0, 0, 0, 0.5);
  /* 阴影、毛玻璃、--kb-primary-fg 与动漫粉的暗色基色 …（P3 定稿） */
}
```

### 点 2 — 主题 JSON 两套（`theme/builtin/*.json`、`theme/colorTheme.ts`）
- **修改**
  - JSON 的 `vars` 换成 `light` / `dark` 两套，各自都要给齐 `REQUIRED_THEME_VARIABLES`；`parseColorTheme` 两套分别校验。
- **删除**
  - `ColorTheme.vars`。

```json
{
  "id": "anime-pink",
  "name": { "default": "Anime Pink", "zh": "动漫粉" },
  "light": { "--kb-primary": "#ff6b9d", "--kb-fg": "#4a154b" },
  "dark": { "--kb-primary": "#ff7fab", "--kb-fg": "#f6e8f3" }
}
```

```ts
export interface ColorTheme {
  id: string;
  name: Record<string, string>;
  light: Record<string, string>; // 新增
  dark: Record<string, string>;  // 新增
  // vars 删除
}
```

### 点 3 — 主题与深浅的应用（`theme/colorTheme.ts`、新增 `theme/colorScheme.ts`）
- **修改**
  - `applyColorTheme`：不再写行内样式，改成整体替换 `<style id="kb-color-theme">` 的内容（两条规则），并设 `data-kb-theme`。
- **新增**
  - `colorScheme.ts`：`resolveScheme(appearance)`（`system` 看 `matchMedia`，否则取设置值）、`applyAppearance(appearance)`
    （写 `data-kb-scheme`；`system` 时挂 `matchMedia` 的 `change`，其它值摘掉）、只读响应式 `colorScheme`（组件按深浅换资源用，如 QQ 二维码）、
    `onThemeVarsChange(cb)`（主题或深浅变了就通知，给读计算色的消费者用）。

```ts
export function applyColorTheme(id: string | null | undefined): void {
  const theme = findColorTheme(id);
  const css = (scheme: "light" | "dark", vars: Record<string, string>) =>
    `:root[data-kb-theme="${theme.id}"][data-kb-scheme="${scheme}"]{${Object.entries(vars).map(([k, v]) => `${k}:${v}`).join(";")}}`;
  themeStyleElement().textContent = css("light", theme.light) + css("dark", theme.dark); // 修改：原来逐个写行内样式
  document.documentElement.dataset.kbTheme = theme.id;
  notifyThemeVarsChange(); // 新增
}

// theme/colorScheme.ts（新增）
export type Appearance = "light" | "dark" | "system";
export type ColorScheme = "light" | "dark";
export const colorScheme: Readonly<Ref<ColorScheme>>;
export function resolveScheme(appearance: Appearance): ColorScheme;
export function applyAppearance(appearance: Appearance): void;
export function onThemeVarsChange(cb: () => void): () => void;
```

### 点 4 — 启动与跟随（`bootstrap/app.ts`、`App.vue`）
- **修改**
  - bootstrap 在应用颜色主题之前先 `applyAppearance`：Web 读 localStorage 的 `appearance`；桌面 / Android 在 settings store 建立前按 `system` 解析
    （方案 A 下 `prefers-color-scheme` 已经等于用户设置；方案 B 下读初始化脚本写好的属性）。
  - `App.vue` 增加 `watch(() => settingsStore.values.appearance, applyAppearance)`。

```ts
// bootstrap/app.ts
applyAppearance(initialAppearance());                              // 新增：先于颜色主题与启动页
applyStoredColorTheme(localSettingStorageKey("colorTheme"));

// App.vue
watch(() => settingsStore.values.appearance, (value) => applyAppearance(value)); // 新增
```

### 点 5 — 设置项（`stores/settings.ts`、`stores/settingsDescriptors.ts`、`views/Settings.vue`、i18n）
- **新增**
  - `AppSettings.appearance`；描述符：桌面 / Android `tauri("appearance", "get_appearance", "set_appearance", "value")`，Web `frontendLocal("appearance", "system")`。
  - 设置「外观」分区里，颜色主题上面一行「深浅色」：`KbSegmentedControl` 三段（浅色 / 深色 / 跟随系统），五种语言的词条。
- **修改**
  - `ColorThemeSetting` 的色块按当前深浅显示该主题对应那一套的颜色。

### 点 6 — 读计算色的消费者
- **修改**
  - `WindowTitleBar.vue`：`theme-color` 的重报改为订阅 `onThemeVarsChange`（`MutationObserver` 只保留对 `<head>` 的观察，样式表晚到时仍要重读）。
  - 页面自己画的窗口按钮（Windows）悬停底 `rgba(0,0,0,0.1)` 换成 token（暗色下看不见）。
  - `ImagePluginDescriptionPanel.vue`：深浅或主题变了重新生成 srcdoc 的主题样式。
    > 说明：重新生成会重载插件模板；深浅切换很少发生，接受。
  - `KamechanMascot.vue` 等其余 `getComputedStyle` 调用逐个确认是否读颜色。

### 点 7 — 测试
- **修改**：`theme/colorTheme.test.ts`（新格式、两套都要齐、生成的规则）。
- **新增**：`theme/colorScheme.test.ts`（三个设置值的解析、`system` 跟随 `matchMedia` 的 `change`、换成固定值后不再跟随）。

## P3 — 五套主题的暗色定稿

- **修改**
  - 五个 `builtin/*.json` 的 `dark` 定稿：主色在深底上提亮一阶、四档文字反过来取浅色（`--kb-fg` 近白带主题色相，`-muted` / `-subtle` 取点缀色的浅阶）；
    `tokens.css` 暗色块的底色、弹层面、阴影定稿，`DARK_BACKDROP` 同步。
- **新增**
  - `theme/contrast.test.ts`：每个主题、每套深浅算 WCAG 对比度——`--kb-fg` / `--kb-fg-regular` 对底色 ≥ 7，`--kb-fg-muted` ≥ 4.5，
    `--kb-fg-subtle` ≥ 3，`--kb-primary-fg` 对 `--kb-primary` ≥ 3。
    > 说明：只算主题直接给的十六进制值与两个底色常量，不在测试里解析 `color-mix`。
- **验证**：dev 应用里用 `kabegame-chromium` 对 5 主题 × 2 深浅截主要页面（画廊、画册、任务抽屉、插件、设置、预览、对话框、菜单），与浅色逐张对照。

## P4 — 写死颜色走查与随深浅换的资源

### 点 1 — 写死的黑白（现状锚点 j 的 48 个文件）
- **不改**（画在图片 / 视频上的浮层，黑白是有意的）：`ui/Lightbox.vue`、`common/ImagePreviewDialog.vue`、`common/PreviewControlBar.vue`、
  `common/VideoControls.vue`、`common/PreviewSpeedControl.vue`、`plugin/PluginQuickPreviewCarousel.vue`、`image/ImageItem.vue` 里缩略图上的角标。
- **修改**（画在界面表面上，换成 token）：`ui/Alert.vue`、`ui/Tag.vue`、`ui/ColorPickerPanel.vue`（棋盘格底除外）、`PluginPickerField.vue`、
  `styles/hscroll-fade.css`、`App.vue`、`common/ImageNativeMetadataPanel.vue`、`WpeSteamWorkshopList.vue`、`updater/UpdateButton.vue`、`views/Surf.vue`。
- **逐个判定**：`plugin/icons/Kbl*.vue`（插件能力图标的固定配色，看深底上是否可辨）、`stores/pluginLabels.ts`（标签配色，可能要暗色一套）、
  `gallery/ColorBucketPanel.vue`（色块本身是数据，不改）、`kamechan/KamechanBusyBadge.vue`。`styles/debug-panel.css` 只在 dev，不改。

### 点 2 — 随深浅换的资源
- **修改**
  - `QqGroupDialog.vue`：按 `colorScheme` 取 `qq-group-qrcode-light.webp` / `-dark.webp`（现有的 `qq-group-qrcode.webp` 改名为 `-dark`）；
    亮色卡片四周没有阴影，放在浅色对话框上要加一圈 `--kb-line` 边线或 `--kb-shadow-sm`。
  - 插画（`assets/illustrations.ts` 的五张）放到深底上看一遍，透明边缘有白色杂边的重新导出。
  - 插件文档 / 更新日志的 markdown 样式、代码块高亮确认取的是 token。

## P5 — Android

- **修改**
  - 系统栏：按生效深浅设状态栏与导航栏图标的深浅（`WindowInsetsControllerCompat.isAppearanceLightStatusBars` / `…NavigationBars`），设置变了再设。
  - 原生界面（`SurfActivity` 的工具栏、`CrawlerActivity`、启动画面）跟随应用设置而不是系统：按 P0 的结论选 `localNightMode` 或在 `uiMode`
    配置变化里自己换色，**不能让 `MainActivity` 因此重建**。
  - `system` 时确认系统 WebView 的 `prefers-color-scheme` 跟随系统（`DayNight` 主题 + targetSdk ≥ 33）；不跟随就由原生层把生效深浅交给前端。

## 收尾（每个 phase 结束都要做，这里列总的）

- **修改**
  - `cocs/ui/COMPONENT_LIBRARY.md`「颜色主题」：两套变量、`--kb-base`、`data-kb-scheme`、`<style>` 元素、`onThemeVarsChange`、新主题怎么写暗色。
  - `AGENTS.md`「样式」与 `cocs/README.md` 组件库条目：颜色主题只覆盖 `--kb-*` 一句改成「两套、按 `data-kb-scheme` 生效」，补深浅色设置在后端。
  - `cocs/settings/SETTINGS_BACKENDS.md`：`appearance` 在 Web 上是 localStorage、其余平台是后端。
  - `versions/latest/regression.md` 每个 phase 一节；`versions/latest/changelog.md` 用户侧 Added 一行。

## 验收

- 三个桌面平台：深色下启动、重载、开新畅游窗口都不闪白；三档切换即时生效，`system` 下改系统深浅即时跟随。
- 5 主题 × 2 深浅：对比度单测通过；截图走查没有白底块、看不见的文字、浅色滚动条或表单控件。
- Linux 原生窗口按钮在深色标题栏上图标是浅色（`theme-color` 跟着变）。
- 插件详情 iframe、QQ 二维码、插画在深色下正常。
- Web 版：缺省跟随浏览器，改了存在本地。
- Android：系统栏图标深浅正确，畅游工具栏跟随应用设置，切换时主界面不重建。
