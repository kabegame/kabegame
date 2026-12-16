# WPE 更新后场景退回 `uniform:g_ParticleNearFadePlane`

记录时间：2026-12-15。状态：只查清了原因，还没修。

## 现象

生产库的应用日志：

```
2026-12-15 22:13:09.823  WARN kabegame::wpe_scene_host: main: 场景壁纸 82886 退回预览图： uniform:g_ParticleNearFadePlane
```

同一张图在 21:14 之后每次加载都会出现这条日志。

## 原因

生产库的 WPE 本体由 `wpe-import` 从 Steam 拉取，放在应用管理的目录
`~/.local/share/Kabegame/plugins-data/wpe-import/steamapps/common/wallpaper_engine/`。
2026-12-15 重新拉取后，着色器换成了新版本。dev 库里那一份是 2026-11-21 拉的旧版本，可以用来对照：

| 文件 | 旧（dev，11-21） | 新（生产，12-15） |
|---|---|---|
| `assets/shaders/common_particles.h` | 3677 字节 | 5084 字节 |

新版 `common_particles.h` 在 `GS_ENABLED` 下声明了 `uniform vec4 g_ParticleNearFadePlane`，
并新增两参数重载 `ComputeParticleProjectedPosition(vec3 position, out float nearFade)`：
`nearFade = dot(nearFadePosition, g_ParticleNearFadePlane)`。
`genericropeparticle.geom` 从直接乘 `g_ModelViewProjectionMatrix` 改成调用这个重载，
并把结果写进 `v_TexCoord.z`。

我们的代码里，只有 rope 这条路径会定义 `GS_ENABLED` 并带上 `.geom` 去翻译
（`apps/wpe-scene/src/compile/bundle.ts` 的 `ROPE_SHADER` 注释），
所以翻译结果里会真的读到这个 uniform。它不在 `ENGINE_UNIFORMS` / `PARTICLE_UNIFORMS` 里，
于是被 `checkProgramFeatures`（`compile/features.ts`）报成不支持，整张场景退回预览图。
`genericparticle` 不走几何着色器，所以不受影响。

由此推断 82886 用的是 rope / ropetrail 粒子；这一点是从代码推出来的，还没打开它的 `scene.json` 确认。

```mermaid
sequenceDiagram
    participant Steam as wpe-import（Steam 拉取 WPE 本体）
    participant Assets as WPE assets/shaders
    participant Compile as 场景宿主编译（compile/）
    participant T as 翻译器 wpesl2wgsl
    participant F as 能力表 checkProgramFeatures
    participant App as 应用页（WpeSceneView）

    Steam->>Assets: 12-15 21:07 写入新版 WPE 着色器
    Note over Assets: common_particles.h 新增：GS_ENABLED 时声明<br/>uniform vec4 g_ParticleNearFadePlane，<br/>以及两参数的 ComputeParticleProjectedPosition(pos, out nearFade)<br/>genericropeparticle.geom 改调这个两参数版本

    App->>Compile: 加载场景 82886
    Compile->>Compile: rope 粒子的 pass 换成 genericropeparticle
    Compile->>T: 带 .geom 翻译（会定义 GS_ENABLED）
    T->>T: 把 .geom 展开进顶点着色器，<br/>nearFade = dot(…, g_ParticleNearFadePlane) 真的被读到
    T-->>Compile: 反射里多了 g_ParticleNearFadePlane<br/>（unused = false，也没有 material 注解）
    Compile->>F: 检查翻译结果
    F->>F: 不在 ENGINE_UNIFORMS / PARTICLE_UNIFORMS 里
    F-->>Compile: unsupported += uniform:g_ParticleNearFadePlane
    Compile-->>App: fallback(reasons)
    App->>App: 退回预览图，日志 WARN
```

## 同一次更新里的其它改动（修完这一项后可能接着出问题）

从 `common_particles.h` 与 `genericropeparticle.geom` 的 diff 看到：

- 新 COMBO `DEPTHOFFSET`：新增 `g_ViewProjectionMatrix`、`g_ViewForward`、材质常量 `g_DepthOffset`，会改写投影后的 z。
- 新 COMBO `SOFTBLENDING`：rope 在 `REFRACT || SOFTBLENDING` 时输出 `v_ScreenCoord`。
- varying 变形状：rope 的 `v_TexCoord` 从 vec2 改成 vec3（z 是 nearFade），`v_ScreenCoord` 从 vec3 改成 vec4；
  `ComputeScreenRefractionTangents` / `ComputeScreenRefractionCoord` 的参数也从 `xyw` 的 vec3 改成 vec4。
- `genericparticle.geom` 同样改调两参数版本（我们不走这条路径，暂时不受影响）。

## 待办

1. 弄清 WPE 怎么给 `g_ParticleNearFadePlane` 赋值（逆向主程序，或用 RenderDoc 抓 rope 粒子的常量），再把它放进粒子的引擎 uniform。
2. 完整比较新旧两版 `assets/shaders/` 的差异（旧版在 dev 库的 `.kabegame/debug/data/plugins-data/wpe-import/…`）。
3. 用新版 WPE 重新跑一遍语料扫描（`kbp corpus scan`），列出这次更新影响到的全部场景。
4. 确认 82886 的粒子类型。
