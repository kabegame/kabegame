# Web 版支持 WPE 壁纸 —— 总计划（思路）

本文只记思路、已定的决策与待定事项，不含现状锚点与逐点代码；各期细化时再拆分文件。

首版写于 2026-11-16，2026-12-12 按当时的代码改写：属性改由父页面推送（11-21）、Linux 的真实鼠标退回路径删除（11-22）、场景文件表（11-23）之后，首版的 IPC 桥与鼠标方案都不再成立。

---

## 总体设计思路

桌面上网页壁纸和场景宿主都是应用页里的 `file:` iframe，靠三样桌面专属的东西跑起来：CEF 让它们能读本地文件（`file:` 加闸门）、给子 frame 注入 Tauri IPC 桥（ACL 按 capability 放行），再加上 Rust 经 CEF 补丁把原生鼠标注入进去。Web 版是浏览器加 HTTP 服务器，这三样都没有，分别这样换：

- **读文件**：换成 HTTP，本地路径在一个函数里映射成 HTTP 地址；
- **IPC**：不造桥。iframe 一次 IPC 都不发，它要的数据由父页面从 `/rpc` 取好、经 `postMessage` 交给它；
- **鼠标**：iframe 照旧不收真实鼠标，由应用页把自己收到的鼠标转发给场景宿主。网页壁纸没有鼠标交互。

**为什么不造 IPC 桥。** 属性改由父页面推送之后，iframe 里剩下的 IPC 已经很少，而且多数在 Web 上没有意义：

| iframe 里的调用 | 谁在用 | Web 上 |
|---|---|---|
| 用户属性、帧率、语言 | — | 已由父页面推（`useWpeStateDelivery`），不用改 |
| `wallpaper-ping` / `wallpaper_pong` | 垫片 | 只有桌面壁纸窗口需要，不要 |
| `plugin:cursor\|attach_frame` / `detach_frame` | 垫片 | 不要，鼠标由应用页转发 |
| `wpe_web_media_subscribe` | 垫片、宿主 | 服务器的声卡不是用户的，一律当作订阅被拒，走现有的被拒处理 |
| `wpe_scene_target`、`wpe_scene_files` | 宿主 | 父页面经 `/rpc` 取，推给宿主 |
| `wpe_scene_report` | 宿主 | `postMessage` 给父页面。桌面上是后端收到再发回同一个窗口，Web 上不绕这一圈 |
| `wpe_scene_shortcut_icon` | 宿主 | 当作没有图标 |
| 监听 `wpe-scene-clear-storage` | 宿主 | 父页面 `postMessage` |

所以网页壁纸完全不需要 IPC；场景宿主把这几处收成一个小的**传输接口**，Tauri 与 Web 各一份实现，宿主其余代码不分平台。父页面用自己持有的图片 id 去取，iframe 没有机会报 id，也就不需要命令白名单和身份改写。

**鼠标只给场景，由应用页转发。** 预览上的覆盖层（`WallpaperPointerOverlay`）和 iframe 的 `pointer-events: none` 都保持原样，于是放大、平移、右键菜单、翻页箭头和桌面是同一套代码。鼠标这样到达场景：

1. 应用页在窗口上（捕获阶段，覆盖层拦不住）收集自己的指针事件。Linux 主窗口现有的 `startWindowPointerFeed` 做的就是这件事，Web 上复用它，只把去处从命令 `push_window_pointer` 换成页面内分发；
2. 可交互且没暂停的 `WpeSceneView` 按 iframe 的显示矩形换成归一化坐标（`scenePointerIn`，已含预览放大的变换），光标在 iframe 外时照桌面的规则钳到「中心到光标的连线」与边界的交点（规则同 `tauri-runtime-kbcef` 的 `clamp_to_frame`），`postMessage` 给宿主；
3. 宿主新增一条持续的指针消息（位置 + 左键状态），直接落到 `setPointer` / `setButton`。这两个本来就是宿主自己的 DOM 监听调用的入口，视差、跟随粒子、脚本的光标回调都不用改。

点击规则同桌面预览：光标下是本页面就算，允许和浮在壁纸上的界面重叠；放大后拖动平移的同时也会传进壁纸，按住 Ctrl 才只给壁纸。光标离开页面或指针被取消时补一次松开，位置停在最后一点。只有 Web 发这条消息，桌面仍由 Rust 注入，免得收到两份。

网页壁纸做不到这一点：它是跨源的第三方页面，父页面碰不到它的 DOM，浏览器里也没有办法往里送可信的鼠标事件；让垫片合成不可信事件又没有 `:hover` 和默认行为。所以网页壁纸在 Web 上只显示、不交互。

**文件地址只在一处换。** 场景宿主里所有本地路径都经过 `apps/wpe-scene/src/fileUrl.ts` 的 `fileToUrl`。fetch 只占一部分（场景文件、`scene.pkg` 与视频的区间读、用户纹理、`jsmodules`），另有三处不走 fetch：脚本 realm 里 `baseclasses.js` 的 `<script src>`、`jsmodules` 的 import map、声音散文件的媒体元素 `src`。所以不 hook 全局 fetch，改这一个函数。

宿主拿到的 `wpe_scene_target` 与 `wpe_scene_files` **仍是服务器上的本地路径**，另附一张「本地根 → URL 前缀」表，`fileToUrl` 按它换成 HTTP 地址，表外的路径当作读不到。不在后端把路径改写成 URL，因为文件表要按目录和 `wpe_scene_target` 的根对上，两边写法不一致整张表就作废；文件表在 Web 上很要紧，没有它编译会在 HTTP 上逐个试探 404，大小写不符的文件在 OSS 上也读不到。

hook fetch 只在**第三方页面**里才有意义，也就是网页壁纸。它自己的资源都写相对路径，经 HTTP 加载天然可用，只有用户属性里 `file` / `directory` 的值会被页面拼成 `file:///…`，而这类值只会出现在从桌面带过来的数据里，所以放在最后一期、尽力而为。

**文件由谁提供，沿用 Web 现在的媒体规则。** debug 构建由同端口的 `/file/<路径>` 提供，release 构建由 CDN 提供。两边都要补：

- `/file` 读壁纸目录内文件的能力现在随 `wpe` feature 编译，Web 构建里没有；还要放行 WPE 安装目录的 `assets/` 与解析出的系统字体。
- `/file` 对目录内文件一律回 `application/octet-stream`。HTML 入口会被浏览器当成下载，`jsmodules` 的模块脚本会被拒绝执行，必须按扩展名给 MIME。
- CDN 改写（`rewrite_fs_path`）只取路径的末两段。目录型壁纸有自己的一层目录，`images/<目录>/preview.jpg` 会被改成 `<目录>/preview.jpg`，按代码推断现在 release 下连 WPE 行的预览图都读不到（没在线上核对）。要改成按数据目录的根取相对路径。
- 壁纸目标（`get_wallpaper_target_for_image`）是 camelCase 字段，不在现有的改写名单里，`webEntry`、`compatiblePath`、`previewPath` 要另外处理。

场景宿主的构建产物与 wasm 随 Web 前端发布到 `cdn.kabegame.com/web/wpe-scene/`，宿主地址是前端构建时就知道的常量，不需要 `get_wpe_scene_host_url`。宿主与壁纸文件都在 CDN 这一个源上，带 Range 的读取不需要 CORS 预检；它们相对应用页（demo 域名）是跨源的，隔离关系和桌面上「`file:` 源 ≠ 应用源」一致。

**后端的障碍不在 `wpe` feature，而在应用侧的命令不编进 Web。** `src-tauri/kabegame/src/commands` 整个模块在 Web 构建里不编译（依赖 Tauri），Web 的 `/rpc` 只能调 core 的命令。属性解析、预览设置、工程文件解析本来就在 core 里、不受 feature 限制，要做的是把这几条命令的纯逻辑挪进 core 并登记到 Web dispatch（都只读、不要求 super）：

- `get_wallpaper_target_for_image`
- `wpe_web_get_state`（Web 上设置来源恒为「预览」）
- `wpe_scene_target`、`wpe_scene_files`
- `get_wpe_preview_settings`、`get_wpe_web_properties`

Web 不开 `wpe`：core 的 `wpe` 带的是整套 Steam 登录与下载依赖，Web 用不上。改为把 `wpe::{discover, scene_files, locale}` 从 feature 里放出来，先拆掉 `discover` 对 `steam::managed_library` 与 `scan::path_key` 的引用。导入、Steam、媒体采集、快捷方式、封面截图仍只在桌面编译。

---

## 已定的决策

1. **不造 `postMessage` 版 `__TAURI_INTERNALS__`**：场景宿主收成传输接口，网页壁纸不用 IPC。
2. **场景宿主改 `fileToUrl`，不 hook 全局 fetch**；宿主拿本地路径，附「本地根 → URL 前缀」表。
3. **保留覆盖层，鼠标由应用页转发**（用户 2026-12-12 定）：场景宿主配合接收，网页壁纸不交互。
4. **Web 不开 `wpe` feature**，把只读部分放出来。
5. **系统字体用现有的 Linux 替代表**（`wpe_scene_target` 的 `systemFonts`，名字 → 本机文件）：服务器是 Linux，装上 Liberation、Carlito、Caladea、DejaVu、Noto 即可；release 把解析到的文件传上 CDN。没装的名字不在表里，宿主走回退链。msttcorefonts 那几个不能再分发，服务器上不要装，免得被选中传上去。
6. **不做的**：音频、媒体集成、快捷方式、设为壁纸封面、桌面壁纸窗口、网页壁纸的鼠标交互。Web 上只有图库预览与应用背景两个形态。

---

## 待定事项

1. **（前置，决定做不做）公开 demo 的分发许可。** 场景离不开 WPE 安装目录的 `assets/`（通用着色器、材质），这是 Wallpaper Engine 的专有文件，上 CDN 等于公开再分发；创意工坊壁纸本身也有作者授权问题。可选：
   - a. 公开 demo 只开网页壁纸，不开场景；
   - b. 只对 super / 自部署开放，公开 demo 维持「只显示预览图」；
   - c. 只有一份我们有权分发的样例集。

   这一项不定，后面的范围定不下来。鼠标交互与主要工作量都在场景上，选 a 的话 W2 基本不用做。
2. **网页壁纸的垫片怎么注入。** 第三方 `index.html` 是 CDN 上的静态文件，没有 CEF 的 all-frames 注入。
   - a. CDN 源上放一个通用宿主页 `wpe-web.html?entry=…`：取回入口 HTML，插入 `<base>` 与垫片后 `document.write`。源仍是 CDN，隔离不变；代价是 `location` 停在宿主页，还有 `document.write` 的少量怪癖。
   - b. 应用服务器动态返回注入后的入口 HTML，子资源经 `<base>` 指向 CDN。实现最简单，但文档变成 demo 域名同源，`localStorage` 和应用混在一起，`sandbox` 去掉 `allow-same-origin` 又会让 `localStorage` 抛错。
   - 倾向 a。两种都要改垫片的启动条件：它现在要求 `file:` 协议且有 `__TAURI_INTERNALS__`，Web 上会直接退出；没有桥时要跳过 ping、音频 / 媒体订阅与鼠标登记，其余照常。
   - a 另有一个时序问题：父页面在 iframe 第一次 load 时推整份属性、之后的 load 只发「就绪」，而 a 的第一次 load 是宿主页自己的，那时垫片还没写进去，属性会丢。要改成等垫片的第一条消息（音量请求）再推。
3. **Web 上的写操作。** 非 super 的 Web 是只读的。属性面板与预览设置可以：
   - a. 只改本页内存里的草稿，不写库；
   - b. 对非 super 隐藏写入口。

   super 是否允许写库另外再定。
4. **CDN 的可达范围。** 只有下载目录里的壁纸目录（`relocate` 过来的）会在 CDN 上。原地导入的（Steam 库路径）到不了，这类行在 Web 上退回预览图，预览图本身怎么办（也在壁纸目录里）待定。WPE `assets/` 与字体要单独上传，并约定 CDN 路径。
5. **流量与体积。** `scene.pkg` 按条目、场景视频按区间读，只拉用到的部分，但大场景和视频仍可达数百 MB，release 下全部走 OSS 流量。要不要在 Web 上只在用户主动打开预览时加载、给出体积提示、或设上限，待定。视频循环播放会不会每遍重新拉流量，取决于浏览器缓不缓存区间响应，要先测。
6. **debug 下的同源。** debug 时应用、宿主、壁纸都在同一个端口上，iframe 带 `allow-same-origin` 时与应用同源。开发期接受，还是用 `127.0.0.1` / `localhost` 两个主机名错开，待定。
7. **浏览器能力。** 渲染场景需要 WebGPU，以及（多数场景）`texture-compression-bc`，场景视频还要 WebCodecs，都要求安全上下文：经局域网 IP 的 http 自部署用不了，移动端浏览器多数没有 BC；宿主只在 Chromium 上验证过。这些情况走现有的退回预览图加红字原因，文案要区分「浏览器不支持」。

---

## 分期

| 期 | 内容 | 验收 |
|---|---|---|
| W0 | 定待定 1（许可与开放范围），据此裁剪后面各期 | 有结论 |
| W1 | 后端：把上面几条只读命令的逻辑挪进 core、登记进 Web dispatch；`wpe::{discover, scene_files, locale}` 放出 feature；`/file` 放行壁纸目录内文件、WPE `assets/` 与系统字体并按扩展名给 MIME；`wpe_scene_target` 附「本地根 → URL 前缀」表，CDN 改写按数据目录的根取相对路径 | debug Web 下这几条命令能经 `/rpc` 取到；`/file` 能带 Range 读到 `scene.pkg` 与 `assets`、HTML 与 JS 的 MIME 正确；桌面行为不变 |
| W2 | 场景上 Web。宿主：传输接口、`fileToUrl` 查表、接收持续的指针消息、随 Web 构建。应用页：`WpeSceneView` 负责取目标与文件表并推给宿主、收宿主的上报、转发指针，它直接从 `@tauri-apps/api` 引的 `listen` 换掉；放开 `ImageContent` 与预览弹窗对 Web 的限制，其中暂停与清空脚本存储放开，设封面仍只在桌面 | debug Web 下，一批能渲染的场景与桌面画面哈希一致（排除音频 / 媒体 / 快捷方式 / 系统字体）；视差、跟随粒子、脚本点击都跟鼠标，放大后位置仍对，光标移出画面停在边缘；平移、右键菜单与桌面一致；应用背景不响应鼠标；桌面行为不变 |
| W3 | 网页壁纸上 Web：按待定 2 注入垫片、改启动条件与属性推送的时机；音量、暂停、属性复用现有协议 | 语料里的网页壁纸在 Web 上能显示、属性生效、暂停与音量生效；鼠标不传进去，右键仍弹应用菜单 |
| W4 | release 与部署：宿主与 wasm 上 CDN，WPE `assets/` 与字体上传（如果 W0 允许），`deploy-web.sh` 跟进；流量策略（待定 5） | 线上 demo 可用，MIME / CORS 正确，WPE 行的预览图能显示 |
| W5（可选） | 网页壁纸里旧 `file:` 属性值的兜底 hook（fetch、XHR、`src` / `setAttribute`）；Web 上的属性草稿编辑（待定 3） | 带 `directory` 属性的幻灯片壁纸用桌面带来的数据能显示 |
