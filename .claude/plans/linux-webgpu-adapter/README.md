# Linux 场景壁纸的 WebGPU：选卡对齐、AMD 放行与插件模式黑屏 —— 修复计划

> 状态：未开始（2026-12-15 定稿）。建议分支 `v4.7.2/feat/linux-webgpu-adapter`。
> 范围：Linux 桌面，以 Wayland 会话为主（X11 见「不做的与后续」）。
> 证据：
> - `ignore/kabegame-report-2026-12-11/`：niri + RTX 5060 Laptop 的首份报告、我们的复现（`maintainer-repro.md`）；
> - `ignore/kabegame-feedback-2026-12-13/`、`ignore/report3.md`、`ignore/kabegame-gpu-evidence-2026-12-13/`：同一位报告者的复测与 GPU 报告；
> - GitHub #39：AMD RX 9070 XT，KDE 插件模式，只加 `--enable-features=Vulkan` 就能渲染；
> - 第三位用户：AMD RX 7900 GRE，KDE 插件模式，3440×1440，场景能渲染但桌面全黑。
>
> 诊断脚本：`ignore/kabegame-report-2026-12-11/kabegame-gpu-report.mjs`（CDP 读设备表、GL 渲染器、GPU 进程的开关 / 环境 / 驱动库，并在壁纸窗口里调 `requestAdapter()`）。
> 源码对照的是自编 CEF 的 Chromium `156.0.8078.96`（`../kabegame-cefbuild/chromium_git/chromium/src`）与 Mesa `26.0.3`。

## 总体设计思路

Linux 上 Chromium 的合成走 GL（ANGLE 建在系统 EGL 上），Dawn 要拿硬件适配器只有一条路：用 Vulkan，并和 GL 共享图像（Chromium 的特性 `webgpu_on_vk_via_gl_interop`）。这条路上有三方各自选卡：GL 跟着合成器的主设备；Chromium 自己负责分配共享图像的那个 Vulkan 设备，在 Linux 上取枚举出来的第一块；Dawn 自己枚举、按电源偏好排序。这条路整体被 GPU 黑名单第 186 条门控，门控只拿「active GPU」去比。用户看到的失败分别落在这几处：AMD 不在第 186 条的白名单里，默认拿不到适配器；混合显卡上 Chromium 把 GL 的驱动版本记到了另一块卡上，NVIDIA 的例外因此不生效，也拿不到适配器；用开关绕过门控之后，Chromium 的 Vulkan 设备落在核显上，而 GL 和 Dawn 在独显上，共享图像跨卡导入失败，十几秒内设备丢失。同一批报告里还有一个和 WebGPU 无关的问题：Plasma 插件模式下，离屏窗口的共享纹理采集第一帧就分配不到缓冲，CEF 的帧采集器从此停止，桌面一直是黑的。

修法以**合成器的主设备**作为三方唯一的锚点。GL 本来就跟着它走（Chromium 的 Wayland 层按合成器报的主设备加 `--render-node-override`，GPU 进程在这块卡上建 GBM 显示交给 ANGLE），缺的是 Vulkan。Kabegame 已经会查合成器的主设备（插件模式推流用），把这段查询提成公共模块，在 `main` 里、起任何线程之前，算出这块卡的 PCI `vendor:device`，写进 `MESA_VK_DEVICE_SELECT=<vid>:<did>!`。GPU 进程继承这个环境变量，Mesa 的 `device_select` 隐式层让 Chromium 和 Dawn 的 Vulkan 实例都只看得到这一块卡，三方自然对齐。门控的两处放进自编 CEF：搬上游 CL 8605410，先认对 active GPU 再记驱动版本（补丁 17）；给第 186 条加「AMD + Mesa ≥ 22」的例外（补丁 18）。这两处修好后，NVIDIA 混合显卡和 AMD 都不再需要任何启动参数。

Kabegame 自身补两处：场景宿主在设备丢失后重建失败时，保留丢失的原因，不再只报 `webgpu:no-adapter`；插件模式加「零帧看门狗」，开始推流后若干秒一帧都没收到，就用现成的 `disable_dmabuf_for_session` 关掉共享纹理、`restart_if_active` 重建壁纸窗口，退到 `OnPaint` 共享内存。另加 CEF 补丁 19，把采集缓冲分配失败的调试日志改成普通日志，下次用户的日志里就能看到分配失败的根因。

关键决策与理由：

- **对齐 Vulkan 用环境变量，不先写 CEF 补丁。** 环境变量不用重编 CEF，能先发；它同时约束 Chromium 和 Dawn 两个 Vulkan 实例，而 CEF 补丁只能改 Chromium 那一个，Dawn 还得另外限制。代价是依赖 Mesa 的 `device_select` 层。装了 Mesa Vulkan 驱动的发行版都有这个层；没有它的机器，核显通常也没有 Vulkan 驱动，不会出现两块可见设备。按 DRM 设备号匹配的 CEF 补丁留作后续。
- **白名单精确放行，不在 Kabegame 里注入 `ForceEnableWebGpuInterop` 或 `--ignore-gpu-blocklist`。** 前者绕过整条第 186 条，NVIDIA < 535.183.01、Mesa < 22 都会放进来，而上游加这两个下限依据的是崩溃数据（CL 7486659、CL 8859614）；后者还会撤掉整份黑名单。
- **不用 Vulkan 合成**（#39 现在的绕过办法）。上游从 161 起在 Wayland 上禁用它（CL 8899439）；我们的复现矩阵和第三位用户都显示离屏场景下它不可靠。
- **点 1 必须和补丁 17 一起发，或者先发。** 只修门控、不对齐 Vulkan，混合显卡用户会从「立刻退回预览」变成「十几秒后设备丢失」。

## 现状锚点

**a. 第 186 条**（Chromium `gpu/config/software_rendering_list.json`）
```json
{
  "id": 186,
  "cr_bugs": [442791440, 475935650],
  "description": "Disable webgpu on vk via gl interop",
  "exceptions": [
    {
      "vendor_id": "0x8086",
      "intel_gpu_generation": { "op": ">=", "value": "12" },
      "driver_vendor": "Mesa",
      "driver_version": { "op": ">=", "value": "22.0" }
    },
    {
      "vendor_id": "0x10de",
      "driver_version": { "op": ">=", "value": "535.183.01" }
    }
  ],
  // 现状：没写 os / vendor，对所有显卡生效；只有上面两类例外。AMD 一律被拦。
  // 没写 multi_gpu_category，默认只拿 active GPU 去比（gpu_control_list.cc:471）。
  "features": ["webgpu_on_vk_via_gl_interop"]
}
```
例外的 `driver_version` 在 active GPU 的版本为空时不生效：`Entry::Contains` 只认 `!exception.NeedsMoreInfo()` 的例外（`gpu_control_list.cc:586-590`）。

**b. 先写驱动版本、后认 active GPU**（Chromium `gpu/config/gpu_info_collector.cc`，`CollectGraphicsInfoGL`）
```cpp
  gl::GLVersionInfo gl_info(gpu_info->gl_version.c_str(),
                            gpu_info->gl_renderer.c_str(), extension_set);
  // 现状：此时的 active 还是 ANGLE 按 PCI 列表猜的（第一块非 Intel 的卡），
  // AMD 核显 + NVIDIA 独显时猜的是 AMD，NVIDIA 的驱动版本被写到 AMD 那条上。
  GPUInfo::GPUDevice& active_gpu = gpu_info->active_gpu();
  if (!gl_info.driver_vendor.empty() && active_gpu.driver_vendor.empty()) {
    active_gpu.driver_vendor = gl_info.driver_vendor;
  }
  if (!gl_info.driver_version.empty() && active_gpu.driver_version.empty()) {
    active_gpu.driver_version = gl_info.driver_version;
  }
  // …（中间约 50 行）…
  bool active_gpu_identified = false;
#if BUILDFLAG(IS_WIN)
  active_gpu_identified = IdentifyActiveGPUWithLuid(gpu_info);
#endif  // BUILDFLAG(IS_WIN)

  // 现状：到这里才按 GL_VENDOR 把 active 改到 NVIDIA，NVIDIA 那条的驱动版本是空的。
  if (!active_gpu_identified)
    IdentifyActiveGPU(gpu_info);
```
上游 issue 575023837、修复 CL 8605410 从 Chromium 159 起才包含（只在 main，没有回合）。报告者的四份 GPU 报告里，AMD（`1002:164e`）那条都带着 `NVIDIA 620.85.02`，第二批判定都命中第 47 条（「NVIDIA 驱动低于 295」，版本为空时才会命中）和第 186 条。

**c. Chromium 选 Vulkan 设备**（Chromium `gpu/vulkan/vulkan_device_queue.cc`，`VulkanDeviceQueue::Initialize`）
```cpp
    // In dual-CPU cases, we cannot detect the active GPU correctly on Linux,
    // so don't select GPU device based on the |gpu_info|.
#if !BUILDFLAG(IS_LINUX)
    // 现状：只有非 Linux 平台按 gpu_info 匹配厂商号与设备号。
    if (gpu_info && (device_properties.vendorID != gpu_info->gpu.vendor_id ||
                     device_properties.deviceID != gpu_info->gpu.device_id)) {
      continue;
    }
#endif
    // …（找图形队列，按设备类型打分）…
    // Use the device, if it matches gpu_info.
    if (gpu_info)
      break;  // 现状：Linux 上 gpu_info 非空，于是选中枚举顺序里第一块有图形队列的设备就停，打分不起作用
```
`gpu_info` 由 viz 在「原生 Vulkan + GL 在真实显卡上」时传入（`components/viz/service/gl/gpu_service_impl.cc:252-257`，注释的本意是「让 Vulkan 和 GL 用同一块卡」）。interop 会把 `use_vulkan` 设成原生，所以总会传。

**d. 枚举顺序由 Mesa `device_select` 决定**（Mesa 26.0.3 `src/vulkan/device-select-layer/device_select.c`，`get_default`）
```c
   // 现状：has_wayland 只有在实例启用了 VK_KHR_wayland_surface 时才为真（device_select_layer.c:153-163）
   if (default_idx == -1 && info->has_wayland) {
      default_idx = device_select_find_wayland_pci_default(pci_infos, count);
   }
   if (default_idx == -1 && info->has_xcb) {
      default_idx = device_select_find_xcb_pci_default(pci_infos, count);
   }
   // 现状：Chromium 的 Wayland Vulkan 实例只开外部内存 / 信号量扩展（vulkan_implementation_wayland.cc:30-33），
   // 于是落到这里，按开机主显卡（boot_vga）选，笔记本上通常是核显。
   if (default_idx == -1) {
      if (info->has_vulkan11 && info->has_pci_bus)
         default_idx = device_select_find_boot_vga_default(pci_infos, count);
      else
         default_idx = device_select_find_boot_vga_vid_did(pci_infos, count);
   }
```
`vulkaninfo` 会开所有窗口扩展，所以报告者那边显示 NVIDIA 在前，这只对 `vulkaninfo` 成立。NVIDIA 的 `VK_LAYER_NV_optimus` 只在 `__NV_PRIME_RENDER_OFFLOAD=1` 时启用（`nvidia_layers.json` 的 `enable_environment`），所以单设 `__VK_LAYER_NV_optimus=NVIDIA_only` 不起作用；两个一起设，报告者的场景就能正常渲染。

**e. GL 跟着合成器的主设备**（Chromium `ui/ozone/platform/wayland/host/wayland_zwp_linux_dmabuf.cc`、`.../gpu/wayland_buffer_manager_gpu.cc`）
```cpp
  // 现状（浏览器进程）：合成器 dmabuf feedback 报的 main_device → render node → --render-node-override
  self->connection_->SetRenderNodePath(drm_fd, drm_device_path);
```
```cpp
  // 现状（GPU 进程）：在这块 render node 上建 GBM 设备，作为 EGL 的原生显示交给 ANGLE
  gbm_device* device = gbm_create_device(drm_render_node_fd_.get());
  native_display_ = gl::EGLDisplayPlatform(
      reinterpret_cast<EGLNativeDisplayType>(device), EGL_PLATFORM_GBM_KHR);
```

**f. Kabegame 的启动顺序**（`src-tauri/kabegame/src/main.rs`）
```rust
fn main() {
    // Linux 桌面的代理设置写进环境变量；要在起任何线程、建任何 HTTP 客户端之前。
    kabegame_core::crawler::proxy::export_desktop_proxy_env();

    // 命令行模式：早于单实例转发与 CEF，所以不弹窗、不唤起已在运行的主窗口、不起 CEF 子进程。
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--cli") {
        std::process::exit(kabegame::cli_main());
    }

    #[cfg(all(feature = "standard", not(target_os = "android"),))]
    {
        // 现状：单实例转发里会建多线程的 tokio Runtime，之后再写环境变量就不安全了
        kabegame::startup::try_forward_to_existing_instance_and_exit();

        tauri_runtime_kbcef::dispatch_cef_subprocess();
    }

    kabegame::run();
}
```

**g. Kabegame 已有的合成器主设备查询**（`src-tauri/kabegame/src/wallpaper/manager/plasma/pipewire/device.rs`）
```rust
pub fn render_node() -> Option<PathBuf> {
    if let Ok(value) = std::env::var(ENV_OVERRIDE) {   // KABEGAME_PIPEWIRE_RENDER_NODE
        // …none / off / 0 关掉 dmabuf，其它值当路径…
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|display| display.is_empty()) {
        tracing::info!("不是 Wayland 会话：壁纸推流只用共享内存");
        return None;
    }
    // 现状：探测与换算都是本模块私有（wayland_main_device / render_node_for_dev），只给推流用
    let dev = match wayland_main_device() { /* … */ };
    match render_node_for_dev(dev) { /* 打「合成器的主显示设备 …」日志 */ }
}
```

**h. 场景宿主在设备丢失后重建**（`apps/wpe-scene/src/host.ts`）
```ts
      onLost: (reasons) => {
        if (this.rendererTask !== task) return;
        this.dropRenderer();
        const now = performance.now();
        if (now - this.lastLostAt < LOST_RETRY_WINDOW_MS) {
          this.fallback(reasons);
          return;
        }
        this.lastLostAt = now;
        this.options.report.warn(`场景壁纸 ${this.options.imageId} 设备丢失，重建渲染器：`, reasons);
        // 现状：重建里的 acquireGpu() 往往拿不到适配器，最终退回原因只剩 webgpu:no-adapter，丢失原因没了
        void this.reload();
      },
```

**i. 插件模式的离屏采集**
CEF 在 Linux 上要求共享纹理帧带原生句柄（`cef/libcef/browser/osr/video_consumer_osr.cc:51-61`，`kPreferSharedImageWithNativeHandle`），帧池每帧分配一块 ARGB、`SCANOUT` 的原生缓冲。分配失败只打调试日志：
```cpp
  // media/gfx/renderable_mappable_shared_image_video_frame_pool.cc
  shared_image_ = context->CreateSharedImage(
      coded_size, buffer_usage, si_format, color_space, usage, sync_token_);
  if (!shared_image_) {
    DLOG(ERROR) << "Failed to allocate shared image for frame: visible_size="  // 现状：release 版看不到
```
第一帧就失败时，采集器当成致命错误、永久停止：
```cpp
  // components/viz/service/frame_sinks/video_capture/frame_sink_video_capturer_impl.cc
    if (next_capture_frame_number_ == 0) {
      LOG(ERROR) << "Unable to allocate frame for first frame capture: OOM?";
      Stop();  // 现状：整个会话不再出帧，Kabegame 收不到任何信号
```
Kabegame 一侧有现成的降级开关，但只接在 layer-shell 的健康检查上（`window/mod.rs` 的 `recover_layer_shell`）；PipeWire 推流不统计帧数：
```rust
// src-tauri/kabegame/src/wallpaper/manager/plasma/pipewire/mod.rs
/// 运行期检测到 CEF 共享纹理（dmabuf）离屏采集不出帧时置位，后续离屏壁纸窗口改走软件共享内存（OnPaint）。
static DMABUF_DISABLED: AtomicBool = AtomicBool::new(false);
pub fn disable_dmabuf_for_session() -> bool {
    !DMABUF_DISABLED.swap(true, Ordering::AcqRel)
}
```
```rust
// src-tauri/kabegame/src/wallpaper/manager/plasma/pipewire/stream.rs
    fn on_frame(&self, frame: OffscreenFrame<'_>) {
        let inner = &self.inner;
        // 现状：不计数，直接按尺寸 / 协商状态处理或丢弃
        let (width, height) = match &frame { /* … */ };
```
离屏窗口只在有消费者时才出帧：推流回调里 `set_offscreen_hidden(&state_label, !streaming)`（`window/wallpaper_window.rs:213-222`）。第三位用户设 `KABEGAME_PIPEWIRE_RENDER_NODE=off` 后桌面正常。

## 点 1 — Vulkan 设备对齐合成器的主设备（Kabegame）

- **新增**
  - `src-tauri/kabegame/src/linux_gpu.rs`（`#[cfg(all(target_os = "linux", feature = "standard"))]`，在 `lib.rs` 里与 `linux_desktop` 并列）：
    - `compositor_render_node()`：从 `device.rs` 挪来的 `wayland_main_device` + `render_node_for_dev`，结果用 `OnceLock` 记住，只探测一次；
    - `align_vulkan_device_with_compositor()`：在 `main` 里调，写 `MESA_VK_DEVICE_SELECT`；
    - `log_alignment()`：日志系统起来之后补打一次决定（`main` 里 tracing 还没初始化）。
    > 说明：`!` 让 `device_select` 只暴露这一块卡，Chromium 取「第一块」和 Dawn 按电源偏好挑，结果都是它。
- **修改**
  - `main.rs`：在 `--cli` 判断之后、单实例转发之前调 `align_vulkan_device_with_compositor()`。
    > 说明：单实例转发会建多线程 Runtime，写环境变量必须在它之前（同 `export_desktop_proxy_env`）。代价是第二实例也会做一次 Wayland 往返，正常几毫秒，最长受 `DEVICE_PROBE_TIMEOUT`（2 s）限制。
  - `device.rs` 的 `render_node()`：探测改调 `linux_gpu::compositor_render_node()`，`KABEGAME_PIPEWIRE_RENDER_NODE` 的处理与日志不变。
  - `core_init`：「Settings initialized」之后调 `linux_gpu::log_alignment()`。

```rust
// src-tauri/kabegame/src/linux_gpu.rs（新增）
//! 让 Chromium GPU 进程里的 Vulkan 设备和 GL 在同一块卡上。
//! GL 跟合成器的主设备（Chromium 自己加 --render-node-override）；Vulkan 设备 Chromium 在 Linux 上取枚举第一块，
//! Mesa device_select 在实例没开 VK_KHR_wayland_surface 时按开机主显卡排序，混合显卡笔记本上会落到核显。

/// 用户已经自己选过卡时不动。
const USER_SELECTION: &[&str] = &[
    "MESA_VK_DEVICE_SELECT", "DRI_PRIME", "__NV_PRIME_RENDER_OFFLOAD", "VK_ICD_FILENAMES", "VK_DRIVER_FILES",
];
/// 逃生口：`KABEGAME_VK_ALIGN=0` 关掉。
const ENV_SWITCH: &str = "KABEGAME_VK_ALIGN";

static DECISION: OnceLock<String> = OnceLock::new();

/// 在 main 里、起任何线程之前调用（写环境变量）。
pub fn align_vulkan_device_with_compositor() {
    let decision = (|| {
        if std::env::var(ENV_SWITCH).is_ok_and(|v| v.trim() == "0") {
            return format!("{ENV_SWITCH}=0，不对齐 Vulkan 设备");
        }
        if let Some(key) = USER_SELECTION.iter().find(|k| std::env::var_os(k).is_some()) {
            return format!("已设 {key}，不对齐 Vulkan 设备");
        }
        let gpus = pci_render_nodes();                 // /dev/dri/renderD* → (节点, vid, did)
        if gpus.len() < 2 {
            return "单显卡，不对齐 Vulkan 设备".into();
        }
        let Some(node) = compositor_render_node() else {
            return "取不到合成器的主设备，不对齐 Vulkan 设备".into();
        };
        let Some(&(_, vid, did)) = gpus.iter().find(|(n, ..)| *n == node) else {
            return format!("合成器的主设备 {} 不是 PCI 显卡，不对齐", node.display());
        };
        if gpus.iter().filter(|(_, v, d)| (*v, *d) == (vid, did)).count() > 1 {
            // device_select 只认 vid:did，两块同型号的卡分不开
            return format!("有两块 {vid:04x}:{did:04x}，无法只选其一，不对齐");
        }
        let value = format!("{vid:04x}:{did:04x}!");
        // SAFETY: main 里、起任何线程之前调用，同 export_desktop_proxy_env
        unsafe { std::env::set_var("MESA_VK_DEVICE_SELECT", &value) };
        format!("Vulkan 设备对齐合成器的主设备 {}：MESA_VK_DEVICE_SELECT={value}", node.display())
    })();
    let _ = DECISION.set(decision);
}
```
```rust
// src-tauri/kabegame/src/main.rs（修改）
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--cli") {
        std::process::exit(kabegame::cli_main());
    }

    // 新增：Vulkan 设备对齐合成器的主设备；写环境变量，必须在单实例转发（会起多线程 Runtime）之前
    #[cfg(all(feature = "standard", target_os = "linux"))]
    kabegame::linux_gpu::align_vulkan_device_with_compositor();

    #[cfg(all(feature = "standard", not(target_os = "android"),))]
    {
        kabegame::startup::try_forward_to_existing_instance_and_exit();
        tauri_runtime_kbcef::dispatch_cef_subprocess();
    }
```
- **测试**：`linux_gpu` 里决定逻辑拆成纯函数（输入环境变量表、显卡列表、合成器节点，输出决定），单测覆盖：用户已选卡、单卡、两卡对齐、同型号两卡、合成器节点不在列表里。
- **前置验证**：报告者跑一次 `MESA_VK_DEVICE_SELECT='10de:2d59!' kabegame --enable-features=ForceEnableWebGpuInterop`（不加 NVIDIA 的变量），场景能稳定渲染才合入。
  - 2026-12-15 已确认机制：不设变量时，GPU 进程里两个 Vulkan 实例（Chromium 自己的与 Dawn 的）都打出 `device_select_find_boot_vga selected 1`（AMD 核显排第一）；设了 `MESA_VK_DEVICE_SELECT='10de:2d59!'` 后两个实例都是 `device_select_find_explicit_default … selected 0`（只剩 NVIDIA）。
  - 待确认：设了变量后场景是否稳定渲染、不再设备丢失。**以日志为准**（`grep -E "场景壁纸 .*(开始渲染|设备丢失|退回预览图)"`），主窗口（`main:`）与桌面壁纸（`wallpaper:`）都算：不对齐时两边都会跨卡失败（`kabegame-2026-12-13.log` 里 `main:` 的场景 2、11、4 与 `wallpaper:` 的场景 2 报同一个 `vkAllocateMemory … VK_ERROR_OUT_OF_DEVICE_MEMORY`），和源码一致（画布缓冲都由 `ExternalVkImageBacking` 分配在 Chromium 自己的 Vulkan 设备上）。报告者 2026-12-15 口头说「不对齐时主窗口也能渲染」与这些证据矛盾，不采信。

## 点 2 — CEF 补丁 17：先认 active GPU，再记驱动版本

- **新增**
  - `third-patches/cef/17-identify-active-gpu-first.patch`：往 CEF 的 `patch/patches/` 加 `kabegame_identify_active_gpu_first.patch`，并在 `patch/patch.cfg` 末尾登记。
    > 说明：内容就是上游 CL 8605410，只改 `gpu/config/gpu_info_collector.cc`（单测不带）；升 CEF 到 159 及以上时删掉。
  - `third-patches/cef/README.md` 加一段说明。

```cpp
// gpu/config/gpu_info_collector.cc（修改，同 CL 8605410）
  gl::GLVersionInfo gl_info(gpu_info->gl_version.c_str(),
                            gpu_info->gl_renderer.c_str(), extension_set);
  // 新增：先按 GL_VENDOR 认出 active GPU，驱动版本才写到真正在渲染的那块卡上
  bool active_gpu_identified = false;
#if BUILDFLAG(IS_WIN)
  active_gpu_identified = IdentifyActiveGPUWithLuid(gpu_info);
#endif  // BUILDFLAG(IS_WIN)
  if (!active_gpu_identified) {
    IdentifyActiveGPU(gpu_info);
  }

  GPUInfo::GPUDevice& active_gpu = gpu_info->active_gpu();
  if (!gl_info.driver_vendor.empty() && active_gpu.driver_vendor.empty()) {
    active_gpu.driver_vendor = gl_info.driver_vendor;
  }
  if (!gl_info.driver_version.empty() && active_gpu.driver_version.empty()) {
    active_gpu.driver_version = gl_info.driver_version;
  }
  // …
  // 删除：函数末尾原来的 IdentifyActiveGPUWithLuid / IdentifyActiveGPU 那一段
  return true;
```
- **依赖**：必须和点 1 一起发，或晚于点 1。
- **验证**：报告者不加任何参数，gpu 报告里 AMD 那条不再带 NVIDIA 驱动字符串，判定日志第二批不再命中第 47、186 条，`requestAdapter()` 拿到 `nvidia/blackwell`，场景稳定渲染。

## 点 3 — CEF 补丁 18：第 186 条放行 AMD + Mesa ≥ 22

- **新增**
  - `third-patches/cef/18-webgpu-interop-amd-mesa.patch`：往 CEF 的 `patch/patches/` 加 `kabegame_webgpu_interop_amd_mesa.patch` 并登记 `patch.cfg`，只改 `gpu/config/software_rendering_list.json` 的第 186 条。
  - `third-patches/cef/README.md` 加一段说明。

```json
{
  "id": 186,
  "cr_bugs": [442791440, 475935650],
  "description": "Disable webgpu on vk via gl interop",
  "exceptions": [
    {
      "vendor_id": "0x8086",
      "intel_gpu_generation": { "op": ">=", "value": "12" },
      "driver_vendor": "Mesa",
      "driver_version": { "op": ">=", "value": "22.0" }
    },
    {
      "vendor_id": "0x10de",
      "driver_version": { "op": ">=", "value": "535.183.01" }
    },
    {
      "vendor_id": "0x1002",
      "driver_vendor": "Mesa",
      "driver_version": { "op": ">=", "value": "22.0" }
    }
  ],
  "features": ["webgpu_on_vk_via_gl_interop"]
}
```
> 说明：新增第三个例外。Mesa 下限照抄 Intel 那条；AMD 的 GL 驱动版本由 ANGLE 的渲染器字符串解析成 `Mesa` + 版本号（llvmpipe 实测为 `Mesa` / `26.0.3`）。
- **依赖**：例外比的是 active GPU，依赖补丁 17 先把 active 认对。AMD 核显 + 其他独显的机器同样需要点 1。
- **验证**：第三位用户（7900 GRE）加 `ForceEnableWebGpuInterop` 已能拿到适配器、场景能渲染，说明 AMD 单卡上 interop 可用。补丁构建后请他和 #39 不加任何参数各测一次：拿到适配器、主窗口和桌面都显示场景。

## 点 4 — 场景宿主保留设备丢失的原因

- **新增**
  - `apps/wpe-scene/src/render/errors.ts`：纯函数 `mergeLostReasons(lost, reasons)`，丢失之后的重建在取适配器 / 建设备这一步失败时，把丢失原因放在前面。
  - 对应单测。
- **修改**
  - `host.ts`：`onLost` 记下原因；`fallback` 经 `mergeLostReasons` 合并后上报；场景进入 `ready` 时清掉。

```ts
// apps/wpe-scene/src/render/errors.ts（新增）
/** 取适配器 / 建设备阶段的失败（acquireGpu 抛出的原因）。 */
const ACQUIRE_FAILURE = /^webgpu:(unavailable|no-adapter|device-failed)/;

/** 设备丢失后的重建在取设备这一步失败时，重建失败多半是丢失的后果：把丢失原因放在前面，不让它被 no-adapter 盖掉。 */
export function mergeLostReasons(lost: readonly string[] | null, reasons: string[]): string[] {
  if (!lost || !reasons.every((reason) => ACQUIRE_FAILURE.test(reason))) return reasons;
  return [...lost, ...reasons];
}
```
```ts
// apps/wpe-scene/src/host.ts（修改）
  private lastLostAt = -Infinity;
  /** 新增：最近一次设备丢失的原因，重建成功（ready）或退回之后清掉 */
  private lostReasons: string[] | null = null;
  // …
      onLost: (reasons) => {
        if (this.rendererTask !== task) return;
        this.dropRenderer();
        const now = performance.now();
        if (now - this.lastLostAt < LOST_RETRY_WINDOW_MS) {
          this.fallback(reasons);
          return;
        }
        this.lastLostAt = now;
        this.lostReasons = reasons; // 新增
        this.options.report.warn(`场景壁纸 ${this.options.imageId} 设备丢失，重建渲染器：`, reasons);
        void this.reload();
      },
  // …
  private fallback(reasons: string[]): void {
    reasons = mergeLostReasons(this.lostReasons, reasons); // 新增
    this.lostReasons = null; // 新增
    this.dropRenderer();
    // …其余不变
  }
  // …进入 ready 的地方（host.ts:2859）
        this.state = "ready";
        this.lostReasons = null; // 新增
```
- **验证**：单测；报告者用 `--enable-features=ForceEnableWebGpuInterop`（不加任何变量）复现设备丢失时，退回原因里能看到 `webgpu:device-lost:…`。

## 点 5 — 插件模式零帧看门狗（Kabegame）

- **新增**
  - `WallpaperStream` 统计收到的帧数（`Arc<AtomicU64>`，在 `on_frame` 最开头加一，早于任何尺寸 / 协商判断）。
  - `WallpaperController::recover_offscreen_dmabuf(expected_gen, label)`：代数不符或壁纸已关就忽略；`disable_dmabuf_for_session()` 首次置位时打 warn，并照 `restart_if_active` 重建全部壁纸窗口。
- **修改**
  - `wallpaper_window.rs` 的推流回调：`streaming` 变为真且这条流走 dmabuf 时，起一个 `FIRST_FRAME_TIMEOUT`（5 s）的延时检查；到点帧数仍为 0、流仍在推，就调 `recover_offscreen_dmabuf`。
    > 说明：离屏窗口只在有消费者时才出帧，所以从 `streaming` 变真开始计时，而不是从建窗开始；回调里本来就会 `invalidate_offscreen`，静态页面也会出第一帧。

```rust
// src-tauri/kabegame/src/wallpaper/manager/plasma/pipewire/stream.rs（修改）
    fn on_frame(&self, frame: OffscreenFrame<'_>) {
        let inner = &self.inner;
        inner.frames.fetch_add(1, Ordering::Relaxed); // 新增：零帧看门狗看它
        let (width, height) = match &frame { /* …不变… */ };
```
```rust
// src-tauri/kabegame/src/wallpaper/manager/window/wallpaper_window.rs（修改）
            Box::new(move |streaming| {
                if let Err(e) = tauri_runtime_kbcef::set_offscreen_hidden(&state_label, !streaming) { /* …不变… */ }
                if streaming {
                    if let Err(e) = tauri_runtime_kbcef::invalidate_offscreen(&state_label) { /* …不变… */ }
                    // 新增：共享纹理采集第一帧就分配失败时，CEF 的采集器会永久停止且不报错（现状锚点 i）
                    if dmabuf {
                        watch_first_frame(state_label.clone(), session_gen, frames.clone());
                    }
                }
            }),
```
```rust
/// 新增：开始推流后 FIRST_FRAME_TIMEOUT 内一帧都没收到，就关掉本会话的共享纹理采集并重建壁纸窗口。
fn watch_first_frame(label: String, session_gen: u64, frames: Arc<AtomicU64>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_FRAME_TIMEOUT).await;
        if frames.load(Ordering::Relaxed) > 0 {
            return;
        }
        if let Some(controller) = crate::wallpaper::manager::WallpaperController::try_global() {
            if let Err(e) = controller.recover_offscreen_dmabuf(session_gen, &label) {
                tracing::warn!("离屏壁纸窗口 {label} 没出帧，改走共享内存后重建失败: {e}");
            }
        }
    });
}
```
- **验证**：第三位用户不加任何变量（`KABEGAME_PIPEWIRE_RENDER_NODE` 不设）启动，日志里出现看门狗的 warn，约 5 s 后桌面出画面；正常机器上不触发（看门狗日志不出现）。

## 点 6 — CEF 补丁 19：采集缓冲分配失败打出原因

- **新增**
  - `third-patches/cef/19-capture-frame-alloc-log.patch`：往 CEF 的 `patch/patches/` 加 `kabegame_capture_frame_alloc_log.patch` 并登记 `patch.cfg`。
  - `third-patches/cef/README.md` 加一段说明。

```cpp
// media/gfx/renderable_mappable_shared_image_video_frame_pool.cc（修改）
  if (!shared_image_) {
    LOG(ERROR) << "Failed to allocate shared image for frame: visible_size="  // 修改：DLOG → LOG
                << visible_size_.ToString()
                << ", si_format=" << si_format.ToString();
    return false;
  }
  // …
      LOG(ERROR) << "Failed to initialize frame resources.";  // 修改：DLOG → LOG
```
- **验证**：第三位用户关掉看门狗（或在看门狗触发前）抓 stderr，能看到分配失败的尺寸与格式，据此决定要不要继续查 GBM / 修饰符。

## 发布顺序与验证

| 批次 | 点 | 要不要重编 CEF | 谁来验证 |
|---|---|---|---|
| 1 | 点 4、点 5 | 否 | 点 4 单测 + 报告者；点 5 第三位用户 |
| 1 | 点 1 | 否 | 先等报告者的 `MESA_VK_DEVICE_SELECT` 测试通过；我们这边用宿主（4070 直通给了虚拟机，只剩 4090 D 的 `renderD128`）确认单卡时不设变量 |
| 2 | 补丁 17、18、19 | 是 | 报告者（NVIDIA 混合）、#39 与第三位用户（AMD）不加参数各测一次 |

自编 CEF 的补丁先跑 `deno task patch cef --check`；内层 `kabegame_*.patch` 按 `third-patches/cef/README.md`「Re-vendor」一节，从 gitiles 取对应 Chromium 文件核对能无模糊地应用。Linux 出货构建照常在 22.04 虚拟机里做。

## 用户侧临时绕过（发版前回复用户用）

| 机器 | 启动方式 |
|---|---|
| AMD（单卡） | `kabegame --enable-features=ForceEnableWebGpuInterop` |
| NVIDIA 混合显卡笔记本 | `__NV_PRIME_RENDER_OFFLOAD=1 __VK_LAYER_NV_optimus=NVIDIA_only kabegame --enable-features=ForceEnableWebGpuInterop` |
| Plasma 插件模式桌面全黑 | 再加 `KABEGAME_PIPEWIRE_RENDER_NODE=off`（离屏改走共享内存，CPU 拷贝多一些） |

不推荐 `--enable-features=Vulkan`：Chromium 161 起 Wayland 上失效，离屏场景下也不可靠。

## 不做的与后续

- **合成器那块卡做不了 interop 时换另一块卡**（2026-12-15 虚拟机实测，niri 在 virgl 上、4070 直通）：判据是合成器那块卡的 GL 有没有 `GL_EXT_memory_object_fd` 与 `GL_EXT_semaphore_fd`（ANGLE 下 virgl 都没有，Force 了也是 `null`）。换卡的手段只有 `--render-node-override` 指到另一块卡，它对整个 GPU 进程生效：WebGPU 拿到 4070、桌面场景能渲染（layer-shell 导不进 4070 的 dmabuf，Kabegame 自动退到 wl_shm），但主窗口的缓冲也跟着去了 4070，virgl 合成器导入不了，主窗口上不了屏（CDP 截图页面正常）。Chromium 不能按窗口分卡，所以这不能做成默认。virgl 导不进直通卡的任何 dmabuf，比真核显极端；真笔记本上核显合成器一般能导入独显缓冲（PRIME 渲染卸载就靠这个），要在真机上确认后再考虑做成可选项。常见笔记本是合成器在核显上，点 1 会把三方都对齐到核显，核显本身（Intel 12 代以上、补丁 18 之后的 AMD）能做 interop，不需要换卡。
- **X11 会话**：本计划只处理 Wayland。X11 下 GL 与 Vulkan 的选卡另有一套（`device_select` 的 xcb 分支、GLX / EGL），没有报告，不动。
- **CEF 补丁按 DRM 设备号匹配 Vulkan 设备**：在 Linux 上也收集 `VK_EXT_physical_device_drm` 的设备号（现在只在 ChromeOS 收集，`gpu/vulkan/vulkan_instance.cc:474-488`），用 `--render-node-override` 匹配，并同样约束 Dawn。思路同上游被放弃的 CL 8428552。做完可以去掉点 1 对 Mesa 层的依赖、也能分开两块同型号的卡。
- **升级 CEF 时**：到 159 删补丁 17（上游已含）；到 161 起 Wayland 禁用 Vulkan 合成（CL 8899439），本计划不依赖它。
- **零帧的根因**：第三位用户那台为什么分配不到 ARGB / `SCANOUT` 的原生缓冲，等补丁 19 的日志再查。

## 文档与回归

- **新增** `cocs/wpe/scene/HOST.md` 一节「Linux 上的 WebGPU 适配器」：第 186 条与 active GPU、三方选卡与 `MESA_VK_DEVICE_SELECT`、补丁 17 / 18、诊断脚本与上面的临时绕过；`cocs/README.md` 对应条目的适用场景补「Linux 场景壁纸 `webgpu:no-adapter` / 设备丢失」。
- **修改** `third-patches/cef/README.md`：补丁 17、18、19 各一段（照现有条目写法）。
- **修改** 插件模式的说明 `.claude/plans/plasma-pipewire/README.md`（AGENTS.md 里插件模式指向它，`cocs/wallpaper/` 下没有推流的专题文档）：零帧看门狗与 `KABEGAME_PIPEWIRE_RENDER_NODE=off`。
- **回归** `versions/latest/regression.md`：混合显卡笔记本默认渲染场景、AMD 单卡默认渲染场景、单卡机器不设 `MESA_VK_DEVICE_SELECT`、用户自设选卡变量时不覆盖、插件模式零帧自动降级、设备丢失时退回原因带丢失原因。
- **changelog** `versions/latest/changelog.md` 各一行。
- 完成后把 `todo.md` 里「Linux 插件模式桌面全黑」一条勾上。
