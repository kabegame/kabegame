# Android 畅游：每个站点一个任务（最近任务里各自一张卡片）

## 总体设计思路

现在的 `SurfActivity` 由 tao 以不带任何 flag 的 `Intent(this, cls)` 从 `MainActivity` 拉起，
manifest 里也没有任务相关的属性，于是它被压进 `MainActivity` 的任务栈，最近任务里只有一张
Kabegame 卡片；Rust 侧只有一个 `SESSION`，开新站点前先关掉旧的。

新形态把每个畅游会话放进自己的任务。`SurfActivity` 在 manifest 里声明
`documentLaunchMode="always"`：tao / wry 的拉起方式不用改，系统在启动时就给它开一个新任务
（`CrawlerActivity` 用的是同一手段，已经在用）。再加 `autoRemoveFromRecents="true"`，任务里唯一
的 Activity 结束时卡片一起消失：页内后退到头、工具栏关闭、Rust 关闭、渲染进程退出都走这条；
加 `persistableMode="persistNever"`，卡片不跨重启保留。卡片用 `setTaskDescription` 标上站点名和
favicon，在最近任务里能认出是哪个站。

会话模型对齐桌面：**每个站点最多一个会话，不同站点可以同时开**。Rust 的 `SESSION` 从 `Option`
改成按 host 的表。label 仍带进程内序号（`surf-<host>:<n>`），迟到事件照旧按 label 丢弃。

同一站点已经开着时再打开，不新建会话，把已有的会话带到前台；要不要导航看入口，两个平台同一套规则：

- **按记录打开**：畅游记录的箭头、搜索框里的历史候选、站点图片页的「打开畅游」、安卓桌面快捷方式。
  只带到前台，**不导航**，用户正在看的页面保持原样；站点没开着时才从记录的 `rootUrl` 开始。
- **按地址打开**：在输入框里输入地址、插件候选、收集弹窗里的「在畅游中打开」、外部链接用畅游打开。
  带到前台后**导航到这个地址**。

两种入口分成两个命令：`surf_open_record(host)` 与现有的 `surf_start_session(url)`，共用同一个
内部函数，只差一个「复用时要不要导航」的参数。桌面现在复用窗口时不管从哪个入口进来都导航，点记录
箭头会把正在看的页面冲回 `rootUrl`，这部分是现成的 bug，可以先于本方案的其它部分单独落地（点 7）。

**任务存在与否，应用是感知得到的**，靠的是 Activity 生命周期，不用另外轮询：

- 用户在最近任务里划掉卡片时，系统 finish 这个任务里的 Activity，`SurfActivity.onDestroy`
  在 `isFinishing` 下发出已有的 `closed` 事件，Rust 删掉会话、清会话 VFS 与一键下载槽位、广播
  会话变化。`CrawlerActivity` 的「划掉宿主等于取消任务」走的是同一条路，已经在真机上用着。
- 应用要主动关时（前端「关闭畅游」、同站点逻辑、主界面结束），Kotlin 调 `finishAndRemoveTask()`，
  Activity 结束，卡片一起移除，`closed` 同样回到 Rust。
- 要查本应用当前有哪些任务，用 `ActivityManager.getAppTasks()`：每个 `AppTask` 能读
  `baseIntent` / 任务 id，也能 `moveToFront()` / `finishAndRemoveTask()`。本方案用它做两件事：
  把已有站点的任务带到前台，以及清掉进程重启后残留的卡片。

进程活着的时候，Rust 的会话表与任务一一对应，不会失步。唯一要兜底的是**进程被系统回收**：Rust
的状态随进程消失，卡片却还在最近任务里。新进程从主界面启动时，把残留的畅游卡片全部清掉；用户直接
点残留卡片的情况见点 5。

**主界面是应用本体**。`MainActivity` 真正结束时（划掉主界面卡片，不是配置变化），全部畅游任务
跟着关掉。原因有两个：Tauri 的 `main` 窗口随 `MainActivity` 销毁、之后不会重建，留下来的畅游
没有主界面可回；tao 建畅游窗口也要依托主界面的 Activity（`created_by_activity_name`）。
Android 12 起，主界面在根上按返回只是退到后台、不会 finish，不受影响。

**回到 Kabegame**：工具栏「更多」菜单的第一项「回到 Kabegame」直接 `startActivity(MainActivity)`。
`MainActivity` 是 `singleTask`，系统把主界面任务带到前台，畅游任务留在最近任务里。系统自带的入口
（桌面图标、最近任务里的主界面卡片）同样能回去。

**返回键**：根 Activity 结束后，系统恢复 z 序里紧挨着的下一个任务。从主界面打开的畅游，退到头
回主界面；从桌面或最近任务切进来的，退到头回到切进来之前的地方（通常是桌面）。这是 Android 多任务
的常规行为，不另外处理。

前端与桌面：`surf-session-changed` 与 `surf_get_session_status` 从「一个 host」改成「host 列表」。
桌面本来就允许几个站点的窗口同时开着，只是前端只记了一个，这次一起改对。

## 现状锚点

**a. `SurfActivity` 的 manifest 声明**（`src-tauri/kabegame/packages/kabegame-android/app/src/main/AndroidManifest.xml:66`）
```xml
<!-- 现状：没有任务相关属性，跟随 MainActivity 进同一个任务栈 -->
<activity
    android:name=".SurfActivity"
    android:exported="false"
    android:configChanges="orientation|keyboardHidden|keyboard|screenSize|locale|smallestScreenSize|screenLayout|uiMode"
    android:windowSoftInputMode="adjustResize" />
```

**b. 对照：`CrawlerActivity` 已经单独成栈**（同文件 `:78`）
```xml
<!-- 现状：每个实例一个任务；结束时自动移出最近任务 -->
<activity
    android:name=".CrawlerActivity"
    android:exported="false"
    android:documentLaunchMode="always"
    android:autoRemoveFromRecents="true"
    ... />
```

**c. tao 拉起子 Activity 的方式**（`generated/WryActivity.kt:190`，每次构建重新生成，不能改）
```kotlin
// 现状：不带 flag，任务归属完全由 manifest 决定
fun startActivity(cls: Class<*>): Int {
    val intent = Intent(this, cls)
    val id = kotlin.random.Random.nextInt()
    intent.putExtra(ACTIVITY_ID_KEY, id)
    startActivity(intent)
    return id
}
```

**d. Rust 只有一个会话，开新站点先关旧的**（`src-tauri/kabegame/src/commands/surf_android.rs:35`、`:503`）
```rust
// 现状：全进程只有一个会话
static SESSION: Mutex<Option<AndroidSurfSession>> = Mutex::new(None);

pub async fn surf_start_session<R: Runtime>(app: AppHandle<R>, url: String) -> Result<serde_json::Value, String> {
    // ...
    // 现状：不论是不是同一站点，先关掉旧 Activity
    if let Some(old) = session_snapshot()? {
        if let Err(error) = close_label(&app, old.label).await {
            tracing::warn!("关闭旧畅游页面失败，继续新建会话: {error}");
        }
    }
    let label = next_label(&host);
    // ... WebviewWindowBuilder::new(...).activity_name("SurfActivity").created_by_activity_name(creator_activity) ...
    *SESSION.lock().map_err(|e| format!("保存畅游会话失败: {e}"))? = Some(session.clone());
    // ...
}
```

**e. `closed` 的处理**（`surf_android.rs` 的 `on_content_event`）
```rust
// 现状：只有仍是「当前会话」才落库并清空
SurfContentEvent::Closed { cookie } => {
    if !is_current_session(&session.label) {
        return;
    }
    let _ = Storage::global().update_surf_record_cookie_if_changed(&session.record_id, &cookie);
    let cleared = SESSION.lock().map(|mut current| { /* label 相同才 take() */ }).unwrap_or(false);
    if cleared {
        super::surf_session::drop_session(&session.host);
        super::surf_collect::drop_slot(&session.label);
        let _ = app.emit("surf-session-changed", serde_json::json!({ "active": false, "surfHost": null }));
    }
}
```

**f. `SurfActivity` 的结束路径**（`SurfActivity.kt`）
```kotlin
// 现状：四处都是 finish()；没有 autoRemoveFromRecents，单独成栈后卡片会留下
onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
  override fun handleOnBackPressed() {
    // ...
    if (::content.isInitialized && content.canGoBack()) content.goBack() else finish()
  }
})
toolbar.onClose = { finish() }
override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
  finish()
  return true
}
// SurfPlugin.kt
@Command
fun close(invoke: Invoke) = onSurf(invoke) { it.finish() }

// 现状：isFinishing 时把最后一次 Cookie 交给 Rust
override fun onDestroy() {
  if (isFinishing && binding != null && ::content.isInitialized) {
    emit("closed") { put("cookie", collectCookie()) }
  }
  // ...
}

// 现状：「在浏览器打开」不带 NEW_TASK，外部浏览器的 Activity 可能被压进畅游的任务
private fun openInBrowser(url: String) {
  runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
}
```

**g. 前端只记一个活跃站点**（`apps/kabegame/src/stores/surf.ts`、`apps/kabegame/src/views/Surf.vue:597`）
```ts
// 现状
const sessionActive = ref(false);
const activeHost = ref<string | null>(null);
unlistenSession = await listen<{ active?: boolean; surfHost?: string | null }>("surf-session-changed", (event) => {
  sessionActive.value = !!payload.active;
  activeHost.value = payload.surfHost ? normalizeHost(payload.surfHost) : null;
});
// Surf.vue
const isActiveSurf = (record: SurfRecord) => surfStore.sessionActive && surfStore.activeHost === record.host;
```

**h. 桌面也只报一个**（`src-tauri/kabegame/src/commands/surf.rs` 的 `notify_surf_session_closed` / `surf_get_session_status`）
```rust
// 现状：窗口可以有多个，但只取第一个找到的 host
let surf_host = app.windows().into_keys()
    .filter(|label| closing_label != Some(label.as_str()))
    .find_map(|label| host_from_surf_label(&label));
let _ = app.emit("surf-session-changed", serde_json::json!({ "active": surf_host.is_some(), "surfHost": surf_host }));
```

**h2. 桌面复用窗口时一律导航**（`src-tauri/kabegame/src/commands/surf.rs` 的 `surf_start_session`）
```rust
// 现状：同站点窗口已存在时，不论从哪个入口进来都导航到传入的 url；
// 点记录箭头传的是 rootUrl，正在看的页面因此被冲掉
let label = surf_label(&host);
if let Some(win) = app.get_window(&label) {
    let _ = win.show();
    let _ = win.set_focus();
    // 复用窗口时导航到本次请求的 URL,否则传入的 url 被静默丢弃。
    if let Ok(webview) = surf_content_webview(&app, Some(&host)) {
        if let Err(error) = webview.navigate(parsed) {
            tracing::warn!("复用畅游窗口导航失败: {error}");
        }
    }
} else {
    // ... 新建窗口 ...
}
```

**h3. 前端的打开入口**（全部调 `surfStore.startSession(url)`，分不出是哪种入口）
```ts
// 现状
// Surf.vue：输入框回车 / 插件候选
const handleStart = async () => { /* ... */ await surfStore.startSession(normalized); };
// Surf.vue：记录的箭头；历史候选也经 onSuggestionSelect 走到这里
const handleRecordClick = async (record: SurfRecord) => {
  inputUrl.value = record.rootUrl;
  await surfStore.startSession(record.rootUrl);
};
// SurfImages.vue：站点图片页的「打开畅游」
await surfStore.startSession(r.rootUrl);
// CrawlerTaskForm.vue：收集弹窗里用畅游打开插件的站点
await surfStore.startSession(url);
// utils/openExternalLink.ts：外部链接选「在畅游中打开」
await useSurfStore().startSession(url);
```
安卓桌面快捷方式在 Rust 里按 host 取记录后调 `surf_start_session(record.root_url)`（`open_from_shortcut`）。

**i. Tauri 主窗口绑到哪个 Activity**（tao 0.37.1 `platform_impl/android/ndk_glue.rs`）
```rust
// 现状：不带 activity_name 的窗口（安卓上来自 tauri.conf 的 main）绑到第一个还没有窗口的 Activity。
// main 窗口在进程里第一个 Activity 的 onCreate 拉起 Rust 之后创建。
pub fn next_available_activity() -> Option<(ActivityId, AndroidContext)> {
  CONTEXTS.lock().unwrap().iter().filter(|(_, ctx)| !ctx.window_created).next()
    .map(|(id, ctx)| (*id, ctx.clone()))
}
```

## 点 0 — 真机先验（不改代码，先确认四件事）

1. **现状下进程被回收后点卡片**（2026-12-12 已实测，ColorOS，dev 包）：
   - 打开畅游（`example.com`）后，`dumpsys activity activities` 显示任务 #1045 里是 `MainActivity`（#0）+
     `SurfActivity`（#1），同一个任务。
   - Home 之后 `am kill` 没杀掉（进程还不是 cached，`curProcState=15`），改用
     `adb shell run-as app.kabegame.dev kill -9 <pid>`。进程死后任务里两条 ActivityRecord 都还在，最近任务的
     卡片缩略图是畅游页面。
   - 点这张卡片：系统新起进程、只恢复栈顶的 `SurfActivity`，**Tauri 的 `main` 窗口被绑到它身上**，畅游工具栏
     里显示的是 Kabegame 主界面（地址栏 `tauri.localhost/gallery`）。锚点 i 的推断成立。
   - 再点工具栏的 ×：`SurfActivity` 结束，`main` 窗口随之销毁，Tauri 没有窗口了、退出进程，整个任务消失
     （logcat `onTaskVanished`），回到桌面。
   - **这是现有的 bug**，同栈模型下就有，与本方案无关；点 5 据此改了候选。
2. 临时给 `SurfActivity` 加 `documentLaunchMode="always"`，确认最近任务里出现单独的卡片。启动器
   可能把同一个应用的卡片合并显示，要分别在 Pixel 类原生系统和一台国产 ROM 上看。
3. 划掉这张卡片，logcat 确认 `onDestroy` 在 `isFinishing` 下执行、`closed` 到达 Rust（日志）。
4. `TaskDescription(String, Bitmap, Int)` 的图标在最近任务里显不显示（API 28 起标了过时）。
   不显示就只设标题和颜色。

## 点 1 — manifest（`AndroidManifest.xml`）

- **修改**
  - `SurfActivity` 加三个属性，注释写明理由。
```xml
<!--
    畅游内容页：每个会话一个任务（最近任务里各自一张卡片）。tao 拉起时不带 flag，任务归属由这里决定。
    autoRemoveFromRecents：Activity 结束时卡片一起消失（后退到头、工具栏关闭、Rust 关闭、渲染进程退出）。
    persistableMode=persistNever：卡片不跨重启保留；重启后点它会以 SurfActivity 作为进程入口（见点 5）。
    用户划掉卡片 = 关闭会话：onDestroy(isFinishing) 发 closed。
-->
<activity
    android:name=".SurfActivity"
    android:exported="false"
    android:documentLaunchMode="always"            <!-- 新增 -->
    android:autoRemoveFromRecents="true"           <!-- 新增 -->
    android:persistableMode="persistNever"         <!-- 新增 -->
    android:configChanges="orientation|keyboardHidden|keyboard|screenSize|locale|smallestScreenSize|screenLayout|uiMode"
    android:windowSoftInputMode="adjustResize" />
```

## 点 2 — Rust 会话表（`surf_android.rs`）

- **修改**
  - `SESSION` 改成按 host 的表。label 仍带序号，迟到事件按 label 判断。
```rust
// 修改：Option → 按 host 的表；每个站点最多一个会话
static SESSIONS: LazyLock<Mutex<HashMap<String, AndroidSurfSession>>> = LazyLock::new(Default::default);

fn session_by_host(host: &str) -> Option<AndroidSurfSession> { /* 按 normalize 后的 host 取 */ }

/// 修改：事件是否来自仍然有效的会话（label 还在表里）
fn is_live_session(label: &str) -> bool {
    SESSIONS.lock().ok().is_some_and(|s| s.values().any(|session| session.label == label))
}

/// 修改：只删 label 相同的那一条，返回是否删了
fn remove_session(label: &str) -> Option<AndroidSurfSession> { /* retain / remove */ }

fn active_hosts() -> Vec<String> { /* 表里全部 host，排序后返回 */ }

/// 新增：会话变化统一从这里广播，桌面同名事件同一形状（点 6）
fn emit_sessions_changed<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit("surf-session-changed", serde_json::json!({ "activeHosts": active_hosts() }));
}
```
  - `session_label_for_host`、`is_desktop_session` 改为查表，对外签名不变。
  - 打开会话的主体从命令里抽成 `start_session(app, url, reuse)`（`reuse` 见点 7）：同站点已有会话
    就带到前台，`Navigate` 时再导航；**不再关别的会话**。
```rust
// 修改：原 surf_start_session 的函数体，多一个复用方式参数
async fn start_session<R: Runtime>(
    app: AppHandle<R>,
    url: String,
    reuse: SurfReuse,
) -> Result<serde_json::Value, String> {
    // ... 解析 url、取 / 建记录同现状 ...

    // 修改：同站点只保留一个会话。已有就把它的任务带到前台；按地址打开时再导航到这次的地址。
    if let Some(existing) = session_by_host(&host) {
        match focus_label(&app, existing.label.clone()).await {
            Ok(()) => {
                if reuse == SurfReuse::Navigate {
                    if let Some(webview) = app.get_webview(&existing.label) {
                        if let Err(error) = webview.navigate(parsed.clone()) {
                            tracing::warn!("复用畅游会话导航失败: {error}");
                        }
                    }
                }
                emit_sessions_changed(&app);
                return serde_json::to_value(record).map_err(|e| e.to_string());
            }
            // Activity 已经没了（closed 还在路上）：按新会话处理
            Err(error) => {
                tracing::warn!("畅游会话带到前台失败，新建会话: {error}");
                remove_session(&existing.label);
            }
        }
    }
    // 删除：原来「先关闭旧会话」的整段

    let label = next_label(&host);
    // ... 建窗、attach 同现状 ...
    SESSIONS.lock().map_err(|e| format!("保存畅游会话失败: {e}"))?
        .insert(host.clone(), session.clone());   // 修改
    // attach 失败 / 超时分支：remove_session(&label)（修改）
    emit_sessions_changed(&app);                  // 修改
    // ...
}

/// 新增：把某个会话的任务带到前台
async fn focus_label<R: Runtime>(app: &AppHandle<R>, label: String) -> Result<(), String> {
    let plugin = app.state::<SurfAndroid<R>>().0.clone();
    plugin.run_mobile_plugin_async::<()>("focus", LabelArgs { label }).await
        .map_err(|e| format!("切换到畅游页面失败: {e}"))
}
```
  - `Closed`：按 label 删，删到了才清理并广播。
```rust
SurfContentEvent::Closed { cookie } => {
    // 修改：只认表里仍在的 label；同站重开后旧 Activity 的迟到 closed 删不到新会话
    let Some(removed) = remove_session(&session.label) else { return };
    let _ = Storage::global().update_surf_record_cookie_if_changed(&removed.record_id, &cookie);
    super::surf_session::drop_session(&removed.host);
    super::surf_collect::drop_slot(&removed.label);
    emit_sessions_changed(app);
}
```
  - `PageFinished` / `CollectToggle` / `DesktopModeChanged` 里的 `is_current_session` 换成 `is_live_session`，
    `DesktopModeChanged` 改表里那一条的 `desktop_mode`。
  - `surf_close_session(host)`：给了 host 只关那个；没给就关全部（同桌面）。
  - `surf_get_session_status` 返回 `active_hosts`（点 6 改 `SurfSessionStatus`）。

## 点 3 — Kotlin：结束、聚焦、卡片外观、回到 Kabegame

文件：`SurfActivity.kt`、`SurfPlugin.kt`、`SurfToolbar.kt`。

- **新增**
  - `SurfPlugin.focus(label)`：按任务 id 找到 `AppTask` 后 `moveToFront()`（API 23 起有、不要权限）。
```kotlin
@Command
fun focus(invoke: Invoke) = onSurf(invoke) { surf ->
  val am = activity.getSystemService(ActivityManager::class.java)
  val task = am.appTasks.firstOrNull { appTaskId(it) == surf.taskId }
    ?: throw IllegalStateException("畅游任务不存在")
  task.moveToFront()
}

/** AppTask 的任务 id：API 29 起是 taskId，之前是 id（已过时）。 */
internal fun appTaskId(task: ActivityManager.AppTask): Int {
  val info = task.taskInfo
  return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) info.taskId else @Suppress("DEPRECATION") info.id
}
```
  - 「回到 Kabegame」：工具栏「更多」菜单第一项，文案经 `SurfToolbarTexts.openApp` 下发
    （Rust `toolbar_texts()` 与五个语言的 `surf.toolbar.openApp`）。
```kotlin
// SurfToolbar.showMoreMenu：新增第一项，其余顺延
menu.add(0, MENU_OPEN_APP, 0, openAppLabel)
// ...
MENU_OPEN_APP -> onOpenApp?.invoke()

// SurfActivity：singleTask 把主界面任务带到前台、走 onNewIntent；
// 不带 action，handleIntent 什么都不做。畅游任务留在最近任务里。
toolbar.onOpenApp = {
  startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}
```
  - 卡片外观：`bind` 时设任务的标题、图标与颜色。`attach` 参数加 `title`（记录名，空则 host）与
    `icon`（favicon 的 base64，同快捷方式那份）。Rust 在 favicon 抓到后、改名后再推一次
    `updateTask(label, title, icon)`，与 `refresh_shortcut` 放在同一处。
```kotlin
fun bind(binding: SurfBinding) {
  // ... 现状 ...
  applyTaskDescription(binding.title, binding.icon) // 新增
}

private fun applyTaskDescription(title: String, icon: ByteArray?) {
  // 把 SurfShortcuts 里 favicon（ico / png）→ Bitmap 的那段抽成 decodeBitmap 共用；
  // 点 0 第 4 项实测不显示就只传标题与颜色
  val bitmap = icon?.let(SurfShortcuts::decodeBitmap)
  @Suppress("DEPRECATION")
  setTaskDescription(ActivityManager.TaskDescription(title, bitmap, theme.bg))
}
```
- **修改**
  - 结束一律 `finishAndRemoveTask()`：页内后退到头、工具栏关闭、`onRenderProcessGone`、`SurfPlugin.close`。
    manifest 的 `autoRemoveFromRecents` 已经能移除卡片，这里再写一遍，读代码时不用回头查 manifest。
```kotlin
if (::content.isInitialized && content.canGoBack()) content.goBack() else finishAndRemoveTask() // 修改
toolbar.onClose = { finishAndRemoveTask() }                                                   // 修改
// onRenderProcessGone：finishAndRemoveTask(); return true                                    // 修改
fun close(invoke: Invoke) = onSurf(invoke) { it.finishAndRemoveTask() }                       // 修改（SurfPlugin）
```
  - 「在浏览器打开」加 `FLAG_ACTIVITY_NEW_TASK`，外部浏览器开在它自己的任务里，不被压进畅游任务。
```kotlin
runCatching {
  startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}
```
  - `onDestroy` 不变：`isFinishing` 下发 `closed`。划掉卡片、Rust 关闭、页内关闭都经过它。

## 点 4 — 主界面结束时关掉全部畅游（`MainActivity.kt`、`SurfPlugin.kt` 的 `SurfRegistry`）

- **新增**
  - `SurfRegistry.closeAll()`：对登记的每个 `SurfActivity` 调 `finishAndRemoveTask()`，各自的 `closed` 照常回到 Rust。
- **修改**
  - `MainActivity.onDestroy`：真正结束（不是配置变化）时关掉全部畅游。
```kotlin
override fun onDestroy() {
  // 新增：主界面是应用本体。它结束后 Tauri 的 main 窗口不会重建，留下的畅游没有主界面可回。
  // Android 12 起在根上按返回只是退到后台，不走这里；这里只有划掉主界面卡片等真正结束的情况。
  if (isFinishing && !isChangingConfigurations) SurfRegistry.closeAll()
  // ... 现状 ...
}
```

## 点 5 — 进程被回收后残留的卡片

- **新增**
  - 新进程第一次建 `MainActivity` 时，清掉最近任务里的全部畅游卡片。合法的畅游都要靠主界面拉起，
    这时进程里还不可能有，凡是畅游卡片都是上一个进程留下的。
```kotlin
// MainActivity.onCreate，super 之后
if (SurfTasks.markProcessStarted()) SurfTasks.removeStale(this)

object SurfTasks {
  private var started = false
  /** 进程里第一次调用返回 true。 */
  fun markProcessStarted(): Boolean = !started.also { started = true }

  fun removeStale(context: Context) {
    val am = context.getSystemService(ActivityManager::class.java)
    am.appTasks
      .filter { it.taskInfo.baseIntent.component?.className == SurfActivity::class.java.name }
      .forEach { runCatching { it.finishAndRemoveTask() } }
  }
}
```
- **待定**：用户**直接点**残留的畅游卡片时，`SurfActivity` 成为新进程的第一个 Activity，`main` 窗口
  绑到它身上（点 0 第 1 项已实测）。根子是 `main` 窗口来自 `tauri.conf`、在 Rust 起来后立刻创建，此时进程里
  只有这个 `SurfActivity`。候选：
  - ~~**A**（只改 Kotlin）：孤儿 `SurfActivity` 拉起 `MainActivity` 后结束自己~~。实测排除：`main` 窗口
    在 Rust 起来时就绑到了孤儿身上，孤儿一结束 `main` 窗口就销毁，Tauri 没有窗口、直接退出进程，
    `MainActivity` 不会再拿到窗口。
  - ~~**C**（改 Rust + Kotlin）：安卓上 `main` 窗口不再来自 `tauri.conf`，等 `MainActivity.onCreate` 通知
    Rust 后再建~~。查代码后排除，只解决了窗口，解决不了插件：
    - **插件会绑到孤儿身上**。Tauri 在 setup 里注册安卓插件（`register_android_plugin` →
      `run_on_android_context` → wry `dispatch`），用的是 `first_activity_id()`，即当时登记过的 Activity 里 id
      最小的那个，构造插件时把它传给 `Plugin(activity)`。孤儿当入口时进程里只有它，于是**全部安卓插件都拿着
      孤儿 `SurfActivity`**：`PickerPlugin` 的 `launcherHost = activity as? PickerLauncherHost` 与
      `TaskNotificationPlugin` 的权限 host 在构造时就定死为 null，整个进程里选文件、通知权限都不能用；其余插件
      拿着一个已经销毁的 Activity。窗口晚建改变不了插件注册的时机。
    - 进程里一个登记的 Activity 都没有时 `dispatch` 直接 `expect("no available activity")` panic。
    - 模板里「安卓必须有 windows 配置，否则白屏」来自 `init` 提交，查不到原因。
    - 已查清、不是问题的：tauri-runtime-wry 收到 `Destroyed` 时只在窗口表里真有这个窗口才算「最后一个窗口
      没了」，没窗口的孤儿销毁不会误触发退出（`tauri-runtime-wry/src/lib.rs` 的 `TaoWindowEvent::Destroyed`）。
  - **D**（只改 Kotlin + manifest，**已选定，2026-12-12 已实现，ColorOS 真机验证通过**）：孤儿**不让 Rust 起来**，直接换一个
    干净的进程。照 ProcessPhoenix 的做法。实现见 `SurfOrphan.kt`、`SurfRestoreActivity.kt`，文档见
    `cocs/surf/ANDROID_SURF.md`「进程回收后的畅游页（孤儿）」，回归项 OR0–OR8。比下面的设想多了一条：主界面在
    `startActivity` 里给拉起 `SurfActivity` 的 intent 写进程令牌，令牌对不上但进程里已有主界面时（单独成栈后
    残留卡片在应用活着时被点开）不杀进程、直接交给主界面。设想原文：
    - `SurfActivity.onCreate` 在 `super.onCreate` **之前**判断自己是不是进程入口（进程级标记：本进程还没建过
      `MainActivity`；合法的 `SurfActivity` 一定由主界面拉起，配置变化重建时标记也已经在）。没有自定义
      `Application`，`super.onCreate`（`WryActivity.onCreate` 里的 `Rust.onCreate`）之前 Rust 还没起来。
    - 是孤儿：拉起跑在独立进程（`android:process=":restore"`）里的无界面跳板 `SurfRestoreActivity`，交给它
      主进程 pid 与要重开的 host（`onSaveInstanceState` 存下的；拿不到就只回主界面），然后
      `finishAndRemoveTask()`，再 `Process.killProcess(myPid())`，`super.onCreate` 不执行。
    - 跳板确认主进程已死（按 pid 再杀一次），再 `startActivity(MainActivity)`，带 `OPEN_SURF` + host，之后
      结束自己并退出 `:restore` 进程。新进程的第一个 Activity 是 `MainActivity`，`main` 窗口与全部插件都绑在它
      身上，`OPEN_SURF` 走现有的快捷方式路径重开这个站点（新的畅游任务）。
    - 为什么要独立进程：在同一个进程里 `startActivity` 之后立刻自杀，系统可能把这次启动排进正在死的进程里而丢掉；
      ProcessPhoenix 也因此用单独进程做跳板。
    - 自己的风险，实现时逐项实测：
      1. `MainActivity` 是 `singleTask`，它的任务若还在（同样没有进程），系统恢复它时会不会带着 saved state 走
         `onCreate`、再补发 `onNewIntent`。`onCreate` 在有 saved state 时不处理 intent，`OPEN_SURF` 只能靠
         `onNewIntent` 送到；送不到就退化成只回主界面。
      2. ColorOS 等国产系统对「自杀后立刻拉起」的拦截（关联启动、自启动管理）。这是用户刚点了卡片、应用在前台的
         启动，预期不受限，需实测。
      3. 用户会看到一次冷启动（卡片 → 短暂空白 → 主界面 → 再打开畅游），比正常切换慢。
      4. `onSaveInstanceState` 存的 host 只在进程回收后恢复时有；重启后系统重放卡片（`persistableMode` 没挡住时）
         拿不到，只回主界面。
  - **B**（兜底，改 tao）：tao 来自 crates.io，要新开 `third/tao` 子模块与 `third-patches/tao` 补丁序列，让不带
    `activity_name` 的窗口与 `dispatch` 只认指定的 Activity 类。同样要处理插件注册早于 `MainActivity` 的问题，
    改动面最大。D 走不通再考虑。
  - 这是现有的 bug，可以和本方案分开修；不阻塞点 1–4、6、7 先落地。
  - 附带发现（不在本方案范围）：插件构造时抓住的 activity 在 `MainActivity` 重建（渲染进程退出后的
    `recreate()`、`configChanges` 覆盖不到的配置变化）之后就是旧实例；`PickerPlugin` 的 `launcherHost` 指向已销毁的
    旧 `MainActivity`，重建之后选文件可能失效，待单独核实。

## 点 6 — 会话状态改成列表（前端与桌面共用）

- **修改**
  - `SurfSessionStatus`（`surf_common.rs`）：
```rust
pub struct SurfSessionStatus {
    /// 修改：正在畅游的全部站点 host（桌面一个窗口一个，安卓一个任务一个）
    pub active_hosts: Vec<String>,
}
```
  - 桌面 `surf.rs`：`surf_start_session`、`notify_surf_session_closed`、`surf_get_session_status`
    都收集全部 `surf-` 窗口的 host（`notify_surf_session_closed` 排除正在关闭的那个），
    发 `{ activeHosts }`。
  - 前端 `stores/surf.ts`：
```ts
// 修改：sessionActive / activeHost → activeHosts
const activeHosts = ref<ReadonlySet<string>>(new Set());
const isSessionActive = (host: string) => activeHosts.value.has(normalizeHost(host));

unlistenSession = await listen<{ activeHosts?: string[] }>("surf-session-changed", (event) => {
  activeHosts.value = new Set((event.payload?.activeHosts ?? []).map(normalizeHost));
});
// checkSession 同理读 status.activeHosts；startSession 成功后不再手动改状态，等事件
```
  - `Surf.vue`：`isActiveSurf = (record) => surfStore.isSessionActive(record.host)`，每条记录各自显示「关闭畅游」。

## 点 7 — 按记录打开与按地址打开（桌面、安卓、前端共用）

这一点修的是桌面上现成的 bug，不依赖点 1–5，可以先单独落地；安卓这边在点 2 的 `start_session` 里用同一个参数。

- **新增**
  - 复用方式（`surf_common.rs`，两个平台共用）：
```rust
/// 同站点已有会话时怎么复用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfReuse {
    /// 按记录打开（记录箭头、历史候选、站点图片页、安卓桌面快捷方式）：只带到前台，不动正在看的页面。
    Focus,
    /// 按地址打开（输入地址、插件候选、外部链接）：带到前台后导航到这个地址。
    Navigate,
}
```
  - 命令 `surf_open_record(host)`，桌面（`surf.rs`）与安卓（`surf_android.rs`）各一份，同名、按平台 cfg，
    在 `lib.rs` 的 `generate_handler!` 里登记在 `surf_start_session` 旁边（只给主窗口用，免 ACL）。
```rust
/// 按记录打开：站点开着就带到前台，不导航；没开着从记录的 rootUrl 开始。
#[tauri::command]
pub async fn surf_open_record<R: Runtime>(app: AppHandle<R>, host: String) -> Result<serde_json::Value, String> {
    let record = Storage::global()
        .get_surf_record_by_host(&normalize_surf_host(&host))?
        .ok_or_else(|| "畅游记录不存在".to_string())?;
    start_session(app, record.root_url, SurfReuse::Focus).await
}
```
- **修改**
  - `surf_start_session(url)` 变成 `start_session(app, url, SurfReuse::Navigate)` 的薄包装，前端调用不变。
  - 桌面 `surf.rs` 的函数体同样抽成 `start_session(app, url, reuse)`，复用窗口那段只在 `Navigate` 时导航：
```rust
if let Some(win) = app.get_window(&label) {
    let _ = win.show();
    let _ = win.set_focus();
    // 修改：只有按地址打开才导航；按记录打开保持用户正在看的页面
    if reuse == SurfReuse::Navigate {
        if let Ok(webview) = surf_content_webview(&app, Some(&host)) {
            if let Err(error) = webview.navigate(parsed) {
                tracing::warn!("复用畅游窗口导航失败: {error}");
            }
        }
    }
}
```
  - 安卓 `open_from_shortcut`：取到记录后改调 `start_session(app, record.root_url, SurfReuse::Focus)`，
    点快捷方式时站点已经开着就只切过去。
  - 前端 `stores/surf.ts` 加 `openRecord(host)`（调 `surf_open_record`），`startSession(url)` 保持按地址打开：
```ts
/** 按记录打开：站点开着就切过去，不导航；没开着从记录的 rootUrl 开始。 */
async function openRecord(host: string) {
  await init();
  const record = await invoke<SurfRecord>("surf_open_record", { host: normalizeHost(host) });
  upsertRecordRaw(record);
  return record;
}
```
  - 各入口按语义分开：

| 入口 | 文件 | 改为 |
|---|---|---|
| 记录的箭头 | `Surf.vue` 的 `handleRecordClick` | `openRecord(record.host)` |
| 历史候选 | `Surf.vue` 的 `onSuggestionSelect`（已转到 `handleRecordClick`） | 随上一项 |
| 站点图片页「打开畅游」 | `SurfImages.vue` 的 `handleOpenSurf` | `openRecord(r.host)` |
| 输入地址 / 插件候选 | `Surf.vue` 的 `handleStart` | 不变（`startSession`） |
| 收集弹窗「在畅游中打开」 | `CrawlerTaskForm.vue` | 不变：给的是插件的站点地址 |
| 外部链接用畅游打开 | `utils/openExternalLink.ts` | 不变：给的是具体链接 |

## 点 8 — 文档、回归与 changelog

- **修改**
  - `cocs/surf/ANDROID_SURF.md`：「Activity 与 WebView 边界」写明各自成任务；「会合与单会话」改成
    「会话与任务」（按 host 的表、同站点带到前台、划掉卡片即关闭、主界面结束全关、残留卡片清理）；
    快捷方式一节的「返回与任务栈」改写（`singleTask` 不再清掉畅游）；已知限制补点 5。
  - `cocs/README.md` 的 `surf/ANDROID_SURF.md` 条目同步主题与适用场景。
  - `versions/latest/regression.md` 加下面的回归项，`versions/latest/changelog.md` 加一行。

## 真机回归清单

- 打开站点 A、B：最近任务里各有一张卡片，标题是站点名，图标是 favicon。
- A 开着、在 A 里点进某个子页面后，回主界面点 A 记录的箭头：不新建卡片，A 被带到前台，仍停在那个子页面。
- 同上，改为在输入框输入 A 站点下的另一个地址：A 被带到前台并导航到这个地址。
- A 开着时点 A 的桌面快捷方式：切到 A，页面不变。
- 桌面同样三项：记录箭头只聚焦窗口、页面不变；输入地址才导航；站点图片页「打开畅游」只聚焦。
- 在 A 里页内后退到头：卡片消失，回到主界面；从桌面经最近任务切到 A 再后退到头：回到桌面。
- 在最近任务里划掉 A：前端 A 的「关闭畅游」按钮消失，B 不受影响；A 的 Cookie 已保存。
- 主界面「关闭畅游」（A）：A 的卡片消失。
- 工具栏「更多 → 回到 Kabegame」：主界面到前台，A 的卡片还在，再点 A 的卡片能回去且页面状态还在。
- 划掉主界面卡片：A、B 一起关闭；再从桌面打开 Kabegame 正常。
- 桌面快捷方式打开 A（A 已开 / 未开两种）。
- 一键下载、页面下载、桌面版网站开关在 A、B 各自生效，互不串。
- 转屏 / 改深色模式（配置变化重建）后 A 仍可用、卡片不重复。
- 进程回收：A 开着时 Home → `adb shell am kill` → 从桌面图标打开 Kabegame：A 的残留卡片被清掉。
- 进程回收后直接点 A 的残留卡片：按点 5 的结论验证。
- 「在浏览器打开」：外部浏览器开在自己的任务里，A 的卡片里没有浏览器页面。
- 桌面：同时开两个站点窗口，站点列表两条都显示「关闭畅游」，关掉一个另一个仍显示。

## 不做 / 留待以后

- 不限制同时打开的站点数。全部畅游与主界面共用一个渲染进程，后台的页面会被 Chromium 冻结；之后看
  内存表现再决定要不要设上限。
- 「回到 Kabegame」只把主界面带到前台，不跳到该站点的图片页；需要的话再经 `SurfShortcuts` 那样的
  Channel 把 host 交给前端路由。
- `CrawlerActivity` 也有同样的残留卡片问题（进程回收后），不在本方案里处理。
