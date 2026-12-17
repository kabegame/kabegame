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
的状态随进程消失，卡片却还在最近任务里。用户点开这样的卡片时，畅游页在新进程里原地向 Rust 要窗口，
重开原来的站点与页面（点 9）。在此之前的做法是换一个进程、经主界面重开（点 5 的 D），点 9 落地后删除。

**主界面与畅游各自独立，由同一个进程持有**（2026-12-12 改定，见点 4）。主界面结束（划掉它的卡片；
Android 12 以下在根上按返回）时，畅游不关，进程也不退出：Tauri 只在窗口表空了时才退出，还有畅游窗口就留着。
主界面再起来时，Kotlin 通知 Rust，Rust 重新建 `main` 窗口，绑到新的 `MainActivity` 上。冷启动走同一条路：
安卓的 `tauri.conf` 不再配窗口，`main` 只在 `MainActivity` 通知之后才建，所以只会绑到主界面上（点 9 起
通知里带上主界面的 wry id，Rust 按 id 绑定，不再依赖 tao「取 id 最小的 Activity」）。
最初的写法是主界面结束时关掉全部畅游（`closeAll`），实测在 ColorOS 上会让下次打开应用卡约 10 秒，已放弃。

**需要窗口的 Activity 自己请求，Rust 按 id 绑定**（2026-12-16 定，见点 9）。tao 已 vendor 进 `third/tao`，
补丁让建窗口时能指定绑到哪个已经存在的 Activity（它的 wry id）。于是凡是由系统拉起、又需要 Tauri 窗口的
Activity 都走同一条路：`onCreate` 里把自己的 id 交给 Rust，Rust 按 id 建窗口。主界面这样建 `main`；畅游页
也能自己当入口：桌面快捷方式、别的应用打开的网址与分享过来的链接，都经无界面的跳板 `SurfEntryActivity`
直接拉起 `SurfActivity`，不经过主界面，进程里可以只有畅游；进程回收后被点开的残留卡片同样原地请求窗口。
在主界面里打开畅游仍由 Rust 按 `activity_name` 拉起 `SurfActivity`，tao 建 Activity 时就已绑好，不用请求。
tao 的另一个补丁根治 JNI 局部引用残留，主界面不必再把 wry id 钉成最小。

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

**j. 安卓的 `main` 窗口只来自配置**（`src-tauri/kabegame/tauri.conf.json.handlebars`、`third/tauri/crates/tauri/src/app.rs` 的 `setup`）
```handlebars
{{#if isAndroid}}
{{!-- 注意：安卓必须有 windows 配置，否则白屏 --}}
"windows": [ { "label": "main", "visible": true, "fullscreen": false, "resizable": true, "title": "Kabegame", "devtools": {{isDev}} } ],
{{else}}
"windows": [],
{{/if}}
```
```rust
// 现状：Ready 时只建配置里的窗口；Kabegame 的 startup::create_main_window 带 #[cfg(not(target_os = "android"))]，
// 所以安卓上配置一空就没有任何代码建 main，MainActivity 没有内容视图，只剩主题的白底（「白屏」）。
fn setup<R: Runtime>(app: &mut App<R>) -> crate::Result<()> {
  for window_config in app.config().app.windows.iter().filter(|w| w.create) {
    WebviewWindowBuilder::from_config(app.handle(), window_config)?.build()?;
  }
  // ...
}
```
安卓插件在 `Builder::build` 的 `initialize_plugins` 里注册，早于任何窗口，注册时 webview 为 `null`；Kotlin
`PluginManager.load(webView: WebView?, …)` 接受 `null`，等第一个 webview 建好时由 `onWebViewCreated` 补 `load`。

**k. 窗口销毁与退出**（`third/tauri/crates/tauri/src/app.rs`、`tauri-runtime-wry/src/lib.rs`）
```rust
// 现状：Destroyed 时管理器删掉窗口与 webview，label 空出来，可以再建同名窗口
if let RuntimeRunEvent::WindowEvent { label, event: RuntimeWindowEvent::Destroyed } = &event {
  manager.on_window_close(label);
}
// 现状：只有窗口表空了才请求退出
TaoWindowEvent::Destroyed => {
  let removed = windows.0.borrow_mut().remove(&window_id).is_some();
  if removed && windows.0.borrow().is_empty() { callback(RunEvent::ExitRequested { code: None, tx }); /* … */ }
}
```
tao 的 `onDestroy`（非配置变化）删掉这个 Activity 的上下文并发 `WindowEvent::Destroyed`；wry 同时删掉它的
webview 参数与 Activity 代理。新 Activity 起来时 wry 只在登记过参数时才建 webview。tao 没有「新 Activity 起来了」
的应用级事件（`Resume` 按窗口发、忽略第一次）。

**l. 插件的「当前 Activity」与构造时抓住的 Activity**（`third/tauri/crates/tauri/mobile/android/…/PluginManager.kt`、各插件）
```kotlin
// 现状：新 Activity 只在字段为空时接手；当前的销毁时交给最早登记、还活着的那个。
// 主界面没了、畅游还开着时，当前 Activity 变成畅游页，新主界面起来后也抢不回来。
fun onCreate(activity: AppCompatActivity) {
  launchers[activity] = registerResultLaunchers(activity)
  if (this.activity == null) this.activity = activity
}
fun onDestroy(activity: AppCompatActivity) {
  // …
  if (this.activity == activity) this.activity = launchers.keys.firstOrNull()
}
// 现状：插件构造时把 activity 定死（PickerPlugin / TaskNotificationPlugin 同理；SharePlugin 用 activity.startActivity）
private val launcherHost: PickerLauncherHost? = activity as? PickerLauncherHost
```

**i. Tauri 主窗口绑到哪个 Activity**（tao 0.37.1 `platform_impl/android/ndk_glue.rs`）
```rust
// 现状：不带 activity_name 的窗口绑到 window_created 为假、id 最小的已登记 Activity。
// 但 window_created 在 tao 里从来没被置为 true（登记时写 false，之后没人改），过滤形同虚设，
// 实际取的就是 id 最小的那个（2026-12-16 读 vendor 的源码确认，见锚点 m）。
pub fn next_available_activity() -> Option<(ActivityId, AndroidContext)> {
  CONTEXTS.lock().unwrap().iter().filter(|(_, ctx)| !ctx.window_created).next()
    .map(|(id, ctx)| (*id, ctx.clone()))
}
```

**m. tao 建窗口时选 Activity 的规则**（`third/tao/src/platform_impl/android/mod.rs` 的 `Window::new`、`ndk_glue.rs` 的 `onCreate`）
```rust
// 现状：只有两条路，都不能说「绑到这个已经存在的 Activity」
pub struct PlatformSpecificWindowBuilderAttributes {
  pub activity_id: Option<ActivityId>,        // 现状：声明了，没有任何代码读写，也没有 with_ 方法
  pub activity_name: Option<String>,
  pub created_by_activity_name: Option<String>,
}

let (activity_id, activity_name) = match pl_attrs.activity_name {
  // 带 activity_name：在 created_by 指定的 Activity（没指定就是 id 最小的）上 startActivity 新建一个，
  // 等它的 onCreate 登记（最多 5 s），拿到新 id
  Some(activity_name) => { /* ctx.create_activity(&activity_name) */ }
  // 不带：next_available_activity()，即 id 最小的已登记 Activity（锚点 i）
  None => ndk_glue::next_available_activity()/* … */,
};

// onCreate：每次都以 window_created: false 登记，配置变化重建（同一个 id）也一样
CONTEXTS.lock().unwrap().insert(activity_id, AndroidContext { /* … */ window_created: false });
```
tao 安卓的 `Window` 没有 `Drop`；Activity 非配置变化销毁时 `onDestroy` 删掉整个上下文。

**n. wry 给 Activity 取 id**（`generated/WryActivity.kt:113`，生成物，不能改）
```kotlin
// 现状：Bundle.getInt 找不到键时返回 0 而不是 null。intent 带了任何 extra（快捷方式的 host、分享的文本）
// 却没有 ACTIVITY_ID_KEY 时 id 是 0，extras 为空才落到 hashCode()。两个这样拉起的 Activity 撞同一个 id，
// tao 的上下文表、wry 的代理表、Tauri 的窗口表都按这个 id 存。
id = savedInstanceState?.getInt(ACTIVITY_ID_KEY) ?: intent.extras?.getInt(ACTIVITY_ID_KEY) ?: hashCode()
```
tao 拉起的子 Activity 由 `startActivity(cls)` 写入 `Random.nextInt()`（锚点 c）；主界面的 id 由 `pinMainActivityId`
在 `super.onCreate` 前写进 intent（锚点 p）。重建时 wry 从自己的 `onSaveInstanceState` 取回 id，不看 intent。

**o. 窗口尺寸与 JNI 局部引用**（`third/tao/src/platform_impl/android/mod.rs`）
```rust
// 现状：窗口尺寸不看本窗口，取 id 最小的 Activity 的 window manager；在永不返回 Java 的事件循环线程上
// 调 JNI，WindowMetrics 等局部引用一直不释放，经 ContextImpl 钉住那个 Activity
pub fn outer_size(&self) -> PhysicalSize<u32> {
  MonitorHandle.size()
}
impl MonitorHandle {
  pub fn size(&self) -> PhysicalSize<u32> {
    let window_manager = ndk_glue::main_window_manager();
    // …取 JavaVM、attach_current_thread …
    let metrics_size = if sdk_int >= 30 {
      current_window_metrics_size(&mut env, window_manager)   // getCurrentWindowMetrics → getBounds → width / height
    } else {
      legacy_display_metrics_size(&mut env, window_manager)   // getDefaultDisplay → getRealMetrics
    };
    // …
  }
}
```
Tauri 每建一个 webview 都经 `inner_size()` 调一次。`cocs/surf/ANDROID_SURF.md` 已知限制里记着它的触发链与
「仍残留」：主界面重建时旧实例可能被钉住。

**p. Kabegame 现在的绕法**
```kotlin
// MainActivity：wry id 钉成 Int.MIN_VALUE + 代数，让 tao「取 id 最小的」落在主界面上（锚点 i、o）
private fun pinMainActivityId() {
  intent.putExtra(WRY_ACTIVITY_ID_KEY, Int.MIN_VALUE + MainActivityState.generation++)
}
// MainWindowHost：请求不带任何信息，Rust 建一个不指定 Activity 的 main，靠「id 最小」落到主界面
fun request() { val channel = listener; if (channel == null) pending = true else channel.send(JSObject()) }

// SurfActivity：新进程的第一个 Activity 是畅游页时在 super.onCreate 前换进程（点 5 的 D）；
// 令牌对不上但进程里已有主界面时交给主界面重开
override fun onCreate(savedInstanceState: Bundle?) {
  val restoredHost = savedInstanceState?.getString(SurfOrphan.STATE_HOST)
  if (!SurfOrphan.mainCreated) SurfOrphan.restartProcess(this, restoredHost)
  if (SurfOrphan.isForeign(intent)) { orphan = true; super.onCreate(savedInstanceState); SurfOrphan.reopenInProcess(this, restoredHost); return }
  // …
}

// SurfShortcuts：快捷方式指向 MainActivity，host 经 Channel 交给 Rust 的 open_from_shortcut
val intent = Intent(context, MainActivity::class.java).apply { action = ACTION_OPEN_SURF; putExtra(EXTRA_HOST, host) }
```
```rust
// surf_android.rs 的 start_session：建畅游窗口必须有主窗口，取它的 Activity 名当 created_by
let creator_activity = app.get_webview_window("main").ok_or_else(|| "主窗口不存在".to_string())?
    .activity_name().map_err(|e| format!("读取主窗口 Activity 名失败: {e}"))?;
// open_from_shortcut：先等启动完成，再等 main 出现（最多 5 s）才开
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

## 点 4 — 主界面与畅游独立：主界面结束不关畅游，再起来时重建 `main` 窗口

主界面结束时只有 `main` 窗口随之销毁，畅游窗口还在，进程不退出（锚点 k）；新的 `MainActivity` 起来时经
Channel 通知 Rust，Rust 等 `main` 这个 label 空出来再建一个，tao 把它绑到 id 最小、还没有窗口的 Activity，
也就是新主界面（锚点 i）。冷启动同一条路，安卓的 `tauri.conf` 不再配窗口（锚点 j）。

- **弃用的写法**（2026-12-12 实现、实测后放弃）：`SurfRegistry.closeAll()` 在主界面真正结束时关掉全部畅游。
  ColorOS 打开最近任务就冻结应用，划掉主界面后它的 `onDestroy` 拖到下次解冻才执行，而下次解冻往往就是用户
  再次打开应用：系统先把新主界面排进这个进程，接着旧主界面的 `onDestroy` 关掉畅游、窗口清空、Tauri 退出进程，
  新主界面死在启动途中，约 10 秒后系统才重开进程（实测 20:28:18.082 排进、18.429 进程退出、28.109 才重开）。
- **新增**
  - Kotlin `MainWindowHost`（新文件，收件箱写法同 `SurfShortcuts`）：Rust 注册 Channel 前到达的请求先暂存。
```kotlin
object MainWindowHost {
  private var listener: Channel? = null
  private var pending = false
  /** 由 MainActivity.onCreate 调用（配置变化重建除外：那时 wry 自己重建 webview，main 窗口没断）。 */
  fun request() { val c = listener; if (c == null) pending = true else c.send(JSObject()) }
  fun listen(channel: Channel) { listener = channel; if (pending) { pending = false; channel.send(JSObject()) } }
}
```
  - Rust `android_main_window.rs` + Kotlin 插件命令 `listenMainWindow`：setup 里注册 Channel；收到请求后最多等 5 s
    让旧的 `main` 走完 `Destroyed`（label 空出来），再建：
```rust
WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
    .devtools(cfg!(debug_assertions))
    .build()?;
```
- **修改**
  - `MainActivity.pinMainActivityId`：每次真正新建（不是配置变化重建）用 `Int.MIN_VALUE + 代数`，不再固定
    `Int.MIN_VALUE`。新旧主界面同 id 时，旧窗口的 `Destroyed` 若晚于新窗口处理，会按同一个 tao `WindowId`
    把新窗口删掉；换 id 之后两者互不相干，主界面的 id 仍远小于畅游 / 爬虫的随机 id（tao 选窗口与 JNI 泄漏的
    绕法都还成立）。
  - `MainActivity.onCreate`：`super.onCreate` 之后 `getPluginManager().activity = this`，并在不是配置变化重建时
    `MainWindowHost.request()`。
  - `PickerPlugin`（`launcherHost`、`startActivity`）、`TaskNotificationPlugin`（权限 host）、`SharePlugin`
    （`startActivity`）：要活的主界面的地方改取 `PluginManager.activity`（为空再退回构造时的 activity）；
    其余用法（`contentResolver`、`cacheDir`、`runOnUiThread`、`getSystemService` 等）在已销毁的 Activity 上照样
    能用，不改。
  - `tauri.conf.json.handlebars`：安卓分支的 `windows` 改成 `[]`，删掉「必须有 windows 配置，否则白屏」的注释。
- **删除**
  - `SurfRegistry.closeAll()` 与 `MainActivity.onDestroy` 里对它的调用。
- **实验**（2026-12-12 ColorOS 真机，dev 包；以上改动全部按最终形态实现后测）
  - E2 冷启动不配窗口：通过。`main` 在 Rust 启动后约 5 ms 建好（`已为主界面建 main 窗口（等旧窗口 4 ms）`），
    早于 `Startup ready`；截图里 0.9 s 是系统启动窗口的白底，1.7 s 出页面框架，2.5 s 出内容，没有多出来的白屏。
  - E1 畅游开着时划掉主界面、再从桌面图标打开：通过。应用在最近任务里被冻结，主界面的销毁照样拖到解冻；
    解冻后旧 `main` 先销毁、新 `main` 再建（`等旧窗口 2 ms`），**进程不换**、1.5 s 内出主界面，没有 10 秒停顿；
    畅游任务与会话都还在（`activeHosts: ["example.com"]`）。同 id 竞态这次没碰上（旧窗口先销毁），换代后无论
    先后都不会误删。
  - E3 重建后的插件：选择器通过（系统文件选择器开在新主界面的任务里，取消后返回「用户取消了选择」），分享通过
    （系统分享面板开在新主界面的任务里）。通知权限这台手机已经授予，`requestPermission` 直接返回、碰不到 host；
    要测得先撤销权限，而撤销会让系统杀掉进程，没测。它和选择器走同一条取当前 Activity 的路径。
  - E4 重建后的主界面再开畅游：通过，新开 example.org，旧的 example.com 仍在，`activeHosts` 两个都在。
  - 补测：新主界面配置变化重建两次（字体缩放），没有再请求建 `main`、没有告警，主界面与两个畅游照常。

## 点 5 — 进程被回收后残留的卡片

> 2026-12-16：点 9 落地后取代本点。残留卡片被点开时在原地请求窗口、重开原来的页面（9f），D 的换进程与
> `SurfRestoreActivity` 删除。下面的「清掉残留卡片」一直没有实现：D 先落地，残留卡片被点开时由它处理；点 9 之后
> 残留卡片能原地恢复，也不再需要清。

- **新增**（未实现，见上）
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

> **已实现**（2026-12-17，安卓真机通过、桌面只过了编译）。没有用下面的 `SurfReuse` 枚举：点 9 已经把安卓的主体抽成带
> `navigate: bool` 的 `open_session`，桌面照样拆；取记录与记访问的三个函数放进 `surf_common.rs` 共用。另外，只是切过去时
> 不提示「已启动畅游会话」，桌面窗口最小化时先还原。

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
  - 点 9：`cocs/surf/ANDROID_SURF.md` 新增「入口」一节（跳板、外部入口、按 id 请求窗口、wry id 为 0 的坑），
    「进程回收后的畅游页（孤儿）」改写成原地恢复，快捷方式一节改写，已知限制删掉 JNI 局部引用「仍残留」；
    `third-patches/tao/README.md` 写补丁 01、02，`third-patches/tauri/README.md` 写补丁 23；
    `cocs/README.md` 的 tao 与畅游条目同步。

## 点 9 — 窗口按 Activity id 绑定（vendor tao），畅游页自己当入口

现在每个「由系统拉起、需要 Tauri 窗口」的 Activity 都在绕：主界面把 wry id 钉成最小，经 `MainWindowHost`
请求 Rust 建一个不指定 Activity 的 `main`，靠 tao「取 id 最小的」落到主界面（锚点 i、m、p）；畅游页不能自己当
入口，快捷方式先拉起主界面，进程回收后恢复出来的畅游页要换一个进程（点 5 的 D）。根子是 tao 建窗口时没法说
「绑到这个 Activity」。tao 已经 vendor 进 `third/tao`（`tao-v0.37.1`，补丁系列 `third-patches/tao`），
这一点把它补上，再把上面几处换成同一条路：**需要窗口的 Activity 自己请求，请求里带它的 wry id，Rust 按 id 建窗口**。

| Activity | 什么时候请求 | Rust 做什么 |
|---|---|---|
| `MainActivity` | 每次真正新建（配置变化重建不请求） | 等旧 `main` 销毁，按 id 建 `main` |
| `SurfActivity`（外部入口） | 经跳板 `SurfEntryActivity` 拉起：快捷方式、打开网址、分享链接 | 同站点已开：带到前台（网址入口再导航），结束这个新页；没开：按 id 建畅游窗口，之后的 attach 不变 |
| `SurfActivity`（恢复） | 带 saved state 起来、本进程里它的 id 没有窗口（进程回收后点残留卡片） | 同上，按保存的站点与页面地址 |
| `SurfActivity`（Rust 拉起） | 不请求：Rust 按 `activity_name` 建窗口，tao 建 Activity 时就绑好了 | 不变 |
| `CrawlerActivity` | 不请求 | 不变 |

请求仍走 Kotlin 插件的 Channel（现在的 `MainWindowHost` 泛化），不让 tao 发「新 Activity 起来了」的事件，理由见
本点末尾「不做」。

### 9a — tao 补丁 01：窗口绑到指定的 Activity（`third-patches/tao/01-android-window-activity-id.patch`）

- **新增**
  - `WindowBuilderExtAndroid::with_activity_id`：用上 `PlatformSpecificWindowBuilderAttributes` 里声明了却没用的
    `activity_id`。设了它时 `activity_name` / `created_by_activity_name` 不起作用。
  - `ndk_glue::claim_activity`：Activity 必须已登记、还没有窗口，置位后返回登记的类名。
```rust
// third/tao/src/platform/android.rs
pub trait WindowBuilderExtAndroid {
  fn with_activity_name(self, activity_name: String) -> Self;
  fn with_created_by_activity_name(self, created_by_activity_name: String) -> Self;
  /// 新增：绑到一个已经存在、还没有窗口的 Activity（它的 wry id），不新建 Activity。
  fn with_activity_id(self, activity_id: ActivityId) -> Self;
}

// third/tao/src/platform_impl/android/ndk_glue.rs，新增
pub fn claim_activity(activity_id: ActivityId) -> Option<String> {
  let mut contexts = CONTEXTS.lock().unwrap();
  let ctx = contexts.get_mut(&activity_id).filter(|ctx| !ctx.window_created)?;
  ctx.window_created = true;
  Some(ctx.activity_name.clone())
}
```
- **修改**
  - `Window::new`：`activity_id` 优先；`activity_name` 新建出来的 Activity 也置位。已有窗口的 Activity 不再绑第二个
    （tao 的 `WindowId` 就是 Activity id，tauri-runtime-wry 按它找窗口，后建的会顶掉先建的）。
  - `next_available_activity`：选中时置位，过滤从此真正生效（锚点 i）。
  - `onCreate`：同一个 id 再登记时保留 `window_created`（配置变化重建，窗口还在）。
  - 不复位：Activity 非配置变化销毁时上下文整个删掉；Rust 先于 Activity 销毁窗口的情况 Kabegame 没有（关畅游都是
    Kotlin 结束 Activity），tao 安卓的 `Window` 也没有 `Drop`。
```rust
// third/tao/src/platform_impl/android/mod.rs，Window::new
let (activity_id, activity_name) = if let Some(activity_id) = pl_attrs.activity_id {
  // 新增：绑到指定的 Activity
  let activity_name = ndk_glue::claim_activity(activity_id)
    .ok_or_else(|| os_error!(OsError::NoAvailableActivity))?;
  (activity_id, activity_name)
} else {
  match pl_attrs.activity_name {
    Some(activity_name) => {
      // …找 created_by 的上下文，原样
      let activity_id = ctx.create_activity(&activity_name).map_err(/* 原样 */)?;
      ndk_glue::claim_activity(activity_id); // 新增：新建的 Activity 也标成有窗口
      (activity_id, activity_name)
    }
    None => /* 原样，next_available_activity 现在会置位 */,
  }
};

// ndk_glue.rs，修改
pub fn next_available_activity() -> Option<(ActivityId, AndroidContext)> {
  let mut contexts = CONTEXTS.lock().unwrap();
  let (id, ctx) = contexts.iter_mut().find(|(_, ctx)| !ctx.window_created)?;
  ctx.window_created = true; // 新增
  Some((*id, ctx.clone()))
}

// onCreate，修改
let window_created = contexts.get(&activity_id).is_some_and(|ctx| ctx.window_created); // 新增
contexts.insert(activity_id, AndroidContext { /* … */ window_created });               // 原来恒为 false
```

### 9b — tao 补丁 02：窗口尺寸用本窗口的 window manager，JNI 局部引用不再残留（`02-android-window-size-local-frame.patch`）

- **修改**
  - `Window::outer_size` 取本窗口 Activity 的 window manager；`MonitorHandle::size` 没有窗口可依，仍取 id 最小的。
  - 两者共用 `window_metrics_size`：JNI 调用包在 `with_local_frame` 里，出来时 `WindowMetrics`、`Rect`、`Display`、
    `DisplayMetrics`、类引用一并释放（锚点 o）。
```rust
// third/tao/src/platform_impl/android/mod.rs
pub fn outer_size(&self) -> PhysicalSize<u32> {
  window_metrics_size(ndk_glue::activity_window_manager(self.activity_id)) // 修改：原来是 MonitorHandle.size()
}
impl MonitorHandle {
  pub fn size(&self) -> PhysicalSize<u32> {
    window_metrics_size(ndk_glue::main_window_manager()) // 修改：主体挪进 window_metrics_size
  }
}

/// 新增：事件循环线程永不返回 Java，局部引用只能自己用 local frame 收回。
fn window_metrics_size(window_manager: Option<ndk_glue::GlobalRef>) -> PhysicalSize<u32> {
  let zero = PhysicalSize::new(0, 0);
  let (Some(w), Some(ctx)) = (window_manager, ndk_glue::main_android_context()) else { return zero };
  let Ok(vm) = (unsafe { jni::JavaVM::from_raw(ctx.java_vm.cast()) }) else { return zero };
  let Ok(mut env) = vm.attach_current_thread() else { return zero };
  env
    .with_local_frame(16, |env| -> jni::errors::Result<_> {
      let sdk_int = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
      let size = if sdk_int >= 30 {
        current_window_metrics_size(env, w.as_obj())
      } else {
        legacy_display_metrics_size(env, w.as_obj())
      };
      if size.is_none() && env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
      }
      Ok(size)
    })
    .ok()
    .flatten()
    .unwrap_or(zero)
}
```

### 9c — tauri 补丁 23：`WebviewWindowBuilder::activity_id`（`third-patches/tauri/23-tauri-android-window-activity-id.patch`）

- **新增**：四处，照 `activity_name` 的写法一路传到 tao。
```rust
// crates/tauri-runtime/src/window.rs，WindowBuilder trait
/// Binds the window to an Activity that already exists (its wry id) instead of starting one.
#[cfg(target_os = "android")]
fn activity_id(self, activity_id: i32) -> Self;

// crates/tauri-runtime-wry/src/lib.rs，WindowBuilderWrapper
#[cfg(target_os = "android")]
fn activity_id(mut self, activity_id: i32) -> Self {
  self.inner = self.inner.with_activity_id(activity_id);
  self
}

// crates/tauri/src/window/mod.rs 与 crates/tauri/src/webview/webview_window.rs 的 android impl 块
pub fn activity_id(mut self, activity_id: i32) -> Self {
  self.window_builder = self.window_builder.activity_id(activity_id);
  self
}
// crates/tauri/src/test/mock_runtime.rs：同名空实现
```

> **9a–9c 已实现**（2026-12-16，编译通过、未上真机），与上面的写法不同之处：
> - tao 的 `onDestroy` 改成先注销 Activity、再发 `Destroyed`。上游顺序相反，事件循环处理完 `Destroyed` 之后、注销之前，
>   按 id 的建窗请求仍能认领这个 Activity，那个窗口就再也收不到销毁。
> - 挂起的 Java 异常在 `with_local_frame` 返回之后统一清，闭包里 `?` 提前返回的也清得到。
> - tauri 的 `activity_id` 顺带跳过 `created_by_activity_name` 的自动查找（不拉起 Activity，用不到创建者）。
> - 行为变化：Activity 已经没了的窗口尺寸是 0×0；窗口建好但 webview 创建失败时同一个 Activity 不能再绑，只能结束它重来。

### 9d — Kotlin：wry id 与窗口请求

- **新增**
  - `WryIds.kt`：给不是 tao 拉起的 WryActivity 写 id，避开 wry 取到 0（锚点 n）。主界面与外部入口共用；不再要求
    主界面最小（9b 之后没有谁依赖这一点）。和 wry 的 `startActivity(cls)` 一样取随机数，**不能用进程内递增**：id 存在
    saved state 里，进程回收后恢复的 Activity 带着上个进程的 id 回来，新进程的计数器从头数会撞上它。
```kotlin
object WryIds {
  /** wry 生成的 `WryActivity.kt` 里私有常量 `ACTIVITY_ID_KEY` 的值，升级 wry 时核对。 */
  const val KEY = "__wryActivityId"
  fun next(): Int = Random.nextInt()
  /** super.onCreate 之前调用：intent 里还没有 id 才写（重建时 wry 从 saved state 取回，不看 intent）。 */
  fun assign(intent: Intent) {
    if (!intent.hasExtra(KEY)) intent.putExtra(KEY, next())
  }
}
```
- **修改**
  - `MainWindowHost` 改名 `WindowHost`、文件改名 `WindowHost.kt`：请求带上种类与 Activity 的 id，暂存改成队列
    （冷启动时可能同时有主界面与畅游的请求）。插件 `MainWindowPlugin` / 命令 `listenMainWindow` 随之改名
    `WindowHostPlugin` / `listenWindowRequests`。
```kotlin
object WindowHost {
  private var listener: Channel? = null
  private val pending = ArrayDeque<JSObject>()

  fun requestMain(activity: WryActivity) =
    request(JSObject().put("kind", "main").put("activityId", activity.id))

  fun requestSurf(activity: WryActivity, entry: SurfEntry) =
    request(entry.toJson().put("kind", "surf").put("activityId", activity.id))

  private fun request(message: JSObject) {
    val channel = listener
    if (channel == null) pending.addLast(message) else channel.send(message)
  }

  fun listen(channel: Channel) {
    listener = channel
    while (pending.isNotEmpty()) channel.send(pending.removeFirst())
  }
}
```
  - `MainActivity.onCreate`：
```kotlin
enableEdgeToEdge()
WryIds.assign(intent)                          // 修改：原 pinMainActivityId()
super.onCreate(savedInstanceState)
getPluginManager().activity = this
if (!recreating) WindowHost.requestMain(this)  // 修改：原 MainWindowHost.request()，现在带上自己的 id
if (savedInstanceState == null) handleIntent(intent)
```
- **删除**
  - `MainActivity.pinMainActivityId`、`WRY_ACTIVITY_ID_KEY`、`MainActivityState.generation`（`recreating` 保留）。

### 9e — 外部入口：跳板 `SurfEntryActivity` 与快捷方式

外部 intent 只在跳板里解析；`SurfActivity` 不导出，它收到的 intent 都来自本进程（不导出的理由见「不做」）。

- **新增**
  - `SurfEntryActivity.kt`：普通 `Activity`，不加载 Rust。解析成 `SurfEntry`，写好 wry id 拉起 `SurfActivity`，结束自己。
  - `SurfEntry.kt`：一次入口请求。`url` 是没开着时从哪里开（空就是记录的 `rootUrl`），`navigate` 是已经开着时
    要不要导航（点 7 的两种入口）。
```kotlin
class SurfEntryActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    SurfEntry.parse(intent)?.let { entry ->
      startActivity(Intent(this, SurfActivity::class.java).apply {
        putExtra(WryIds.KEY, WryIds.next())   // 否则 wry 取到 0（锚点 n）
        entry.writeTo(this)                   // 内部 extra，不设 action：tao 的 handle_intent 不会当成打开链接
      })
    }
    finish()
  }
}

data class SurfEntry(val host: String, val url: String?, val navigate: Boolean) {
  companion object {
    fun parse(intent: Intent): SurfEntry? = when (intent.action) {
      // 快捷方式：只带 host，开哪个地址由 Rust 按已有记录决定（外部伪造也只能开已有记录）
      SurfShortcuts.ACTION_OPEN_SURF ->
        intent.getStringExtra(SurfShortcuts.EXTRA_HOST)?.takeIf { it.isNotBlank() }?.let { SurfEntry(it, null, false) }
      Intent.ACTION_VIEW -> httpUrl(intent.dataString)?.let { SurfEntry(it.host!!, it.toString(), true) }       // 9h
      Intent.ACTION_SEND -> firstHttpUrl(intent.getStringExtra(Intent.EXTRA_TEXT))?.let { SurfEntry(it.host!!, it.toString(), true) } // 9h
      else -> null
    }
    // from(intent)：读跳板写的内部 extra；restore(state)：读 onSaveInstanceState 存的站点与页面
  }
}
```
```xml
<!-- AndroidManifest.xml，新增：taskAffinity 为空、不进最近任务、不留历史，不会把主界面的任务带到前台
     （同原 SurfRestoreActivity 的写法，那套属性已在真机上验证） -->
<activity
    android:name=".SurfEntryActivity"
    android:exported="true"
    android:documentLaunchMode="always"
    android:taskAffinity=""
    android:excludeFromRecents="true"
    android:noHistory="true"
    android:theme="@android:style/Theme.NoDisplay" />
```
  `documentLaunchMode="always"` 是 F11 实测后加的：不同站点的入口 intent 只差 extra，系统当成同一个，冷启动时连点两个，
  第二个被送给还没结束的第一个跳板而丢掉。
- **修改**
  - `SurfShortcuts.build`：快捷方式改指跳板（`Intent(context, SurfEntryActivity::class.java)`，action 与 extra 不变）。
  - `SurfShortcuts.migrate`（新增函数）：旧版本钉在桌面上的快捷方式仍指向 `MainActivity`，`MainActivity.onCreate`
    每个进程调一次，同 id 重新设 intent（`updateShortcuts` 只改给出的字段，图标不变，F10 实测）。
```kotlin
fun migrate(context: Context) {
  val stale = ShortcutManagerCompat.getShortcuts(context, ShortcutManagerCompat.FLAG_MATCH_PINNED)
    .filter { it.id.startsWith(ID_PREFIX) && it.intent.component?.className == MainActivity::class.java.name }
  if (stale.isEmpty()) return
  ShortcutManagerCompat.updateShortcuts(context, stale.map { old ->
    ShortcutInfoCompat.Builder(context, old.id)
      .setShortLabel(old.shortLabel)
      .setIntent(Intent(old.intent).setClass(context, SurfEntryActivity::class.java))
      .build()
  })
}
```
  - `MainActivity.handleIntent`：迁移之前点了旧快捷方式时，把 intent 转给跳板（主界面照旧出现，和现在一样）。
```kotlin
if (SurfShortcuts.ACTION_OPEN_SURF == action) {
  val fromHistory = (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0
  if (!fromHistory) startActivity(Intent(intent).setClass(this, SurfEntryActivity::class.java)) // 修改：原 SurfShortcuts.deliver(host)
  return
}
```
- **删除**
  - `SurfShortcuts.listen` / `deliver` 与暂存字段，`SurfPlugin.listenShortcuts` 与 `SurfShortcutListenArgs`；Rust 的
    快捷方式 Channel 注册与 `open_from_shortcut`（9g）。

### 9f — `SurfActivity`：外部入口与原地恢复

- **修改**
  - `onCreate`：`super.onCreate` 之后按下表决定要不要请求；`SurfRegistry` 记两样东西：`live`（本进程里有窗口或
    已请求的 id）与 `entries`（id → 等窗口的页，Rust 拒绝时按 id 结束它）。
```kotlin
override fun onCreate(savedInstanceState: Bundle?) {
  enableEdgeToEdge()
  super.onCreate(savedInstanceState)
  // …返回键回调原样
  val entry = when {
    // 配置变化重建：窗口还在，wry 在本实例里重建 webview
    savedInstanceState != null && SurfRegistry.isLive(id) -> null
    // 进程回收后（或本进程里这一页被系统回收后）从最近任务恢复：按保存的站点与页面重开；什么都没存就关掉
    savedInstanceState != null -> SurfEntry.restore(savedInstanceState) ?: run { finishAndRemoveTask(); return }
    // 经跳板来的外部入口
    else -> SurfEntry.from(intent)
  }
  SurfRegistry.markLive(id)            // Rust 拉起的（entry == null 且没有 saved state）同样记上
  if (entry != null) {
    SurfRegistry.entries[id] = this
    WindowHost.requestSurf(this, entry)
  }
}

override fun onSaveInstanceState(outState: Bundle) {
  super.onSaveInstanceState(outState)
  binding?.let { outState.putString(STATE_HOST, it.host) }                      // 原 SurfOrphan.STATE_HOST
  if (::content.isInitialized) content.url?.let { outState.putString(STATE_URL, it) } // 新增：恢复到原来的页面
}
// onDestroy：!isChangingConfigurations 时 SurfRegistry.forget(id)（live 与 entries 一起删）
```
  - 等窗口期间（外部入口、恢复）页面是主题底色，webview 到了才在 `setContentView` 里搭工具栏，和 Rust 拉起时一样；
    冷启动时 Rust 自己很快（点 4 的 E2：bootstrap 到 `Startup ready` 约 10 ms），主要等的是系统拉起进程与
    WebView 加载页面（E2 里主界面 1.7 s 出页面框架），F1 实测畅游的数字。
- **删除**
  - `SurfOrphan.kt`、`SurfRestoreActivity.kt` 与 manifest 里的 `:restore` 条目；`MainActivity` 的 `startActivity` 覆写
    （写进程令牌）与 `SurfOrphan.markMainCreated()`；`SurfActivity` 的 `orphan` 字段与 `setContentView` 里的孤儿分支。

### 9g — Rust：按 id 建窗口

- **修改**
  - `android_main_window.rs` 改名 `android_window_host.rs`，按请求种类分派。主界面的请求串行（等旧 `main` 销毁）；
    畅游的各自 spawn（要等启动完成，不能挡住主界面）。请求方的 Activity 已经没了时 `claim_activity` 失败、`build`
    报 `no available activity`，记一行 warn 丢掉。
```rust
#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum WindowRequest {
    Main { activity_id: i32 },
    Surf { activity_id: i32, host: String, url: Option<String>, navigate: bool },
}

async fn create_main<R: Runtime>(app: &AppHandle<R>, activity_id: i32) -> Result<(), String> {
    wait_label_free(app, MAIN_LABEL).await?;                // 原 create_when_free 的等待，原样
    WebviewWindowBuilder::new(app, MAIN_LABEL, WebviewUrl::App("index.html".into()))
        .activity_id(activity_id)                           // 新增：按 id 绑定，不再依赖「id 最小」
        .title("Kabegame")
        .devtools(cfg!(debug_assertions))
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}
```
  - `surf_android.rs`：`start_session` 的主体抽成 `open_session(app, record, start_url, navigate, target)`。`target` 决定
    窗口怎么建；同站点已开时带到前台（`navigate` 才导航），target 是已有 Activity 时再结束这个入口页。
```rust
enum SessionTarget {
    /// 主界面里打开：Rust 按 activity_name 拉起 SurfActivity
    NewActivity,
    /// 外部入口与恢复：SurfActivity 已经在了
    Activity(i32),
}

let builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(start_url.clone()));
let builder = match target {
    SessionTarget::NewActivity => {
        let builder = builder.activity_name("SurfActivity");
        // 修改：主窗口在就从它那里拉起；不在（进程里只有畅游）就交给 tao 取任一 Activity。原来要求主窗口必须在
        match app.get_webview_window("main").and_then(|w| w.activity_name().ok()) {
            Some(creator) => builder.created_by_activity_name(creator),
            None => builder,
        }
    }
    SessionTarget::Activity(id) => builder.activity_id(id), // 新增
};
// …注入脚本、UA、on_navigation、on_page_load、build、attach，原样
```
- **新增**
  - `open_entry`：外部入口与恢复的入口。先等启动完成（原 `open_from_shortcut` 的等待），再取记录：快捷方式与恢复只认
    已有记录，网址没有就建（同输入地址）；恢复的 `url` 要是同站点的 http(s)，否则退回 `rootUrl`。失败或被拒时调
    Kotlin `finishEntry` 结束这一页。
```rust
pub async fn open_entry<R: Runtime>(app: AppHandle<R>, activity_id: i32, host: String, url: Option<String>, navigate: bool) {
    if !wait_startup_ready().await {
        finish_entry(&app, activity_id).await;
        return;
    }
    let opened = match url {
        Some(url) => open_url_entry(&app, &host, &url, navigate, activity_id).await,   // 网址、分享、带页面的恢复
        None => open_record_entry(&app, &host, activity_id).await,                     // 快捷方式、只有站点的恢复
    };
    if let Err(error) = opened {
        tracing::warn!("畅游入口 {host} 没能打开: {error}");
        finish_entry(&app, activity_id).await;
    }
}
```
  - Kotlin `SurfPlugin.finishEntry(activityId)`：`SurfRegistry.entries.remove(id)?.finishAndRemoveTask()`。
- **删除**
  - `open_from_shortcut` 与快捷方式 Channel 的注册。

> **9d–9g 已实现**（2026-12-16，安卓 / 桌面检查与 Kotlin 编译通过、未上真机），与上面的写法不同之处：
> - 恢复的页（主界面、畅游）在 `super.onCreate` 前把 saved state 里的 id 换成新的（`WryIds.renew`）。沿用旧 id 时，只有
>   这一页被系统回收、进程还在的情况下，旧窗口迟到的 `Destroyed` 会按同一个 id 删掉新窗口。
> - `SurfShortcuts.migrate` 直接用系统的 `ShortcutManager`、只给 intent：compat 版在 API 29 及以下会剔除没有图标的条目。
> - 多一条消息 `surfGone`：等窗口的页被用户先关掉时告诉 Rust 放弃。进程里可能已经没有 Activity，这时再调插件，
>   wry 的 `dispatch` 会 panic。`attach` 也带上 `activityId`，页已关时立即拒绝，不等 10 秒超时。
> - 带 `LAUNCHED_FROM_HISTORY`、没有 saved state 也没有入口信息的页（系统重放 Rust 当初的 intent）直接结束。
> - 还没绑上就被回收的页，saved state 里存的是原来的请求。
>
> 已知限制：进程由畅游入口启动时，安卓插件构造时拿到的是第一个畅游页（选择器、分享、通知已改取当前 Activity，第三方的
> 电池优化插件没改，待真机确认），那个页的 Java 对象也会一直被插件引用；入口页没得到窗口就关掉、又没有别的窗口时，
> 进程空留；按 id 认领之后、wry 建 webview 之前页面恰好被销毁，wry 会 panic（现有行为）。

### 9h — 打开网址与分享链接（依赖 9e–9g）

> 已实现（2026-12-17）。和下面不同的一处：filter 挂在指向跳板的 `activity-alias` `.SurfLinkEntry` 上，不直接写在跳板里。
> tauri-build 会在每个 activity 结束标签前写入 `.kgpg` 文件关联，跳板有了子节点就会多出一份。另外加了分享里没有网址时的
> Toast、「在浏览器打开」在自己是默认浏览器时排除自己。

- **新增**：跳板的 intent-filter。
```xml
<activity android:name=".SurfEntryActivity" ...>
    <intent-filter>
        <action android:name="android.intent.action.VIEW" />
        <category android:name="android.intent.category.DEFAULT" />
        <category android:name="android.intent.category.BROWSABLE" />
        <data android:scheme="http" />
        <data android:scheme="https" />
    </intent-filter>
    <intent-filter>
        <action android:name="android.intent.action.SEND" />
        <category android:name="android.intent.category.DEFAULT" />
        <data android:mimeType="text/plain" />
    </intent-filter>
</activity>
```
- **说明**
  - Android 12 起，普通网页链接只交给域名验证过的应用或默认浏览器，点链接时的选择框里不会出现 Kabegame。用得上
    的是别的应用显式给出的「用其他应用打开」，以及用户把 Kabegame 设成默认浏览器。分享不受这个限制，是主要入口。
  - 两种都按「按地址打开」：没有记录就建一条（同在输入框输入地址）；已开着就带到前台并导航。任何应用都能这样
    让 Kabegame 打开一个网址（在它自己的任务里、用户看得见），和把链接交给浏览器一样。
  - tao 的 `handle_intent` 会把 `VIEW` / `SEND` 变成 `RunEvent::Opened`，但它只在 WryActivity 的 `onCreate` 里跑，
    跳板不是 WryActivity，转给 `SurfActivity` 的 intent 不带 action；Kabegame 在安卓上本来也不处理 `Opened`。

### 实验（2026-12-16 ColorOS 真机，dev 包，9a–9g 全部按最终形态；快捷方式用 `am start` 发同样的 intent 模拟）

- F1 冷启动点快捷方式：通过。进程里只有一个 `SurfActivity`，没有主界面；约 1.4 s 出页面。
- F2 主界面开着时点：通过。新任务，主界面不动。
- F3 同站点已开：通过。带到前台，页面停在原来的 `#sub`、没有重新加载，不多卡片。
- F4 只有畅游时打开主界面：通过。`main` 按 id 绑定；选择器、分享开在主界面自己的任务里。
- F5 进程被杀后点残留卡片：通过。约 1.4 s 原地回到 `#sub`，不出主界面。
- F6 字体缩放重建畅游页与主界面：通过。没有多余的建窗请求，会话都在。
- F7 冷启动从桌面图标：通过。
- F8 残留：通过。在应用里开关畅游 6 次、外部入口开关 3 次后只剩主界面 1 个 Activity，不再需要钉 id。主界面重建后固定多 1 个
  （重建 6 次仍是 1 个）：安卓插件构造时拿到的第一个 Activity 一直被它们引用，不增长。WebView 爬虫没有测。
- F10 旧快捷方式：通过。手机上原有的一个在新版第一次启动后就改指跳板，名称与图标文件都在；发给 `MainActivity` 的旧
  intent 也能打开。Android 10 及以下没有测。
- F11 冷启动连点两个站点：加 `documentLaunchMode` 之后通过。被盖住的那一页系统要等用户切过去才创建，切过去后正常加载。
- F12 外部应用直接拉起 `SurfActivity`：通过，系统以 `SecurityException` 拒绝。
- F13 最后一个畅游关掉后马上打开主界面：通过。间隔 0.05–2 s 扫了 15 次，不换进程时 0.05 s、换进程时约 0.4 s 建好 `main`。
- F14 进程回收后恢复的页、主界面、新入口混用：通过。残留卡片对应的站点又从快捷方式新开了一个时，点旧卡片会切到已开的
  那个，旧卡片消失。
- 补测：没有记录的站点被拒绝、不留空白卡片，之后打开主界面正常；由畅游启动、那一页关掉之后，电池优化插件的三个命令与
  选择器都可用；划掉主界面再打开（点 4 的 E1）不换进程、0.08 s 建好 `main`，畅游还在。
- F9（2026-12-17）：通过。冷启动分享（网址夹在中文里）、站点已开时再分享、`VIEW`、没有网址的文字、从 Chrome 的分享面板进来都
  符合预期；ColorOS 从分享面板打开时是浮窗，返回露出 Chrome。设成默认浏览器的情况没有测。

### 不做

- **tao 发「新 Activity 起来了」的事件**：tao 的事件经管道按值传、必须 `Copy`，带不了站点；要一路改 tao 的事件、
  tauri-runtime 与 tauri 的 `RunEvent` 三层，Rust 拿到后还得经 JNI 读 intent。请求本来就要从 Kotlin 带数据过来，
  沿用插件 Channel。
- **让 tao 能用 Application context 拉起 Activity**：Rust 主动拉起畅游只发生在主界面里（输入地址、记录、插件
  候选），那时一定有活的 Activity；外部入口都由系统拉起，不经 tao。
- **vendor wry**：id 取到 0 的问题出在生成的 Kotlin，Kabegame 侧写 id（`WryIds`）就绕开，不值得再接一套补丁。
- **导出 `SurfActivity` 本身**：导出后任何应用都能带 `__wryActivityId` 冒充 Rust 拉起的页，它不请求窗口、永远空白；
  跳板让外部输入只在一处解析。
- **进程里只有畅游时跑 WebView 爬虫任务**：`create_crawler_activity` 要求主窗口（爬虫页垫在主界面 webview 下面），
  这时定时任务照旧失败，不在本点处理。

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
- 开着 A、B 时划掉主界面卡片：A、B 照常可用、会话还在；从桌面打开 Kabegame，主界面很快出来（没有 10 秒停顿），能再开新的畅游。
- 桌面快捷方式打开 A（A 已开 / 未开两种）。
- 一键下载、页面下载、桌面版网站开关在 A、B 各自生效，互不串。
- 转屏 / 改深色模式（配置变化重建）后 A 仍可用、卡片不重复。
- 进程回收：A 开着时 Home → `adb shell am kill` → 从桌面图标打开 Kabegame：A 的残留卡片被清掉。
- 进程回收后直接点 A 的残留卡片：原地打开 A 原来的页面，不换进程、不出主界面（点 9）。
- 冷启动（应用没在跑）点 A 的快捷方式：只出现 A 的畅游卡片，没有主界面；A 打开。
- 应用里只剩畅游时「更多 → 回到 Kabegame」：主界面起来，选文件、分享可用。
- 旧版本钉在桌面上的快捷方式：升级后点击能打开；打开过一次应用后再点，只出畅游。
- 别的应用分享一条链接给 Kabegame：在畅游里打开；同站点已开着时带到前台并导航到这条链接。
- 「用其他应用打开」网址时选 Kabegame：同上。
- 冷启动时快速连点两个站点的快捷方式：两张卡片，各自是对的站点。
- 开关畅游、跑几个 WebView 爬虫任务、主界面字体缩放重建两次：强制 GC 后没有残留的 Activity。
- 「在浏览器打开」：外部浏览器开在自己的任务里，A 的卡片里没有浏览器页面。
- 桌面：同时开两个站点窗口，站点列表两条都显示「关闭畅游」，关掉一个另一个仍显示。

## 不做 / 留待以后

- 不限制同时打开的站点数。全部畅游与主界面共用一个渲染进程，后台的页面会被 Chromium 冻结；之后看
  内存表现再决定要不要设上限。
- 「回到 Kabegame」只把主界面带到前台，不跳到该站点的图片页；需要的话再经 `SurfShortcuts` 那样的
  Channel 把 host 交给前端路由。
- `CrawlerActivity` 也有同样的残留卡片问题（进程回收后），不在本方案里处理。
