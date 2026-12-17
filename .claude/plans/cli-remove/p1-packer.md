# P1 — 插件仓库的打包脚本不再调用 CLI

> 已完成（2026-12-12）。结果见 `versions/latest/regression.md`「打包插件不再依赖 kabegame-cli」；没验的是 dev 启动、虚拟机出包两项。

### 总体设计思路

`src-crawler-plugins/package-plugin.ts` 原来把每个插件交给 `kabegame-cli plugin pack`，所以构建主程序之前要先编一遍 CLI。现在它自己校验清单、写出 `.kgpg`，由 Deno 直接跑，不依赖任何编译产物。

`plugin pack` 不动，留给插件作者，P2 随命令行一起搬进主程序。两边的规则和格式相同，改一边要跟着改另一边；漏改的后果是同一个插件在两边一个能打、一个打不了，打出的包本身由应用安装时的校验兜底。

ZIP 用 `fflate`（插件仓库的依赖），图标用 `sharp`（主仓库本来就装着）。图片路径的归一化规则直接引用前端的 `apps/kabegame/src/utils/assetPath.ts`。

### 点 1 — 打包脚本

- **修改**
  - `src-crawler-plugins/package-plugin.ts`：加上清单校验、收文件、写 `.kgpg`。
  - `src-crawler-plugins/package.json`：`devDependencies` 的 `glob` 换成 `fflate`（前者已经没人用）。
- **删除**
  - `package-plugin.ts`：调用 CLI 的代码，以及早就没人调用的 `collectPluginFiles`、`extractReferencedImages` 等。
  - `scripts/target-dir.ts` 的 `pinPluginPackingCli`、`scripts/build-web.ts` 里「cli 缺失就先构建」、`scripts/plugins/mode-plugin.ts` 里相关的注释。

> 两个容易写错的地方：
> - **图标的透明通道**：要直接丢掉。`sharp` 缩放时会先按透明度预乘，透明处会变黑，所以先 `removeAlpha()` 得到 RGB，再开第二个 `sharp` 缩放。
> - **ZIP 要可复现**：条目按路径排序，时间固定为 1980-01-01，权限固定为 `0644`。

### 验收

- 打包脚本和 `kabegame-cli` 各打一遍 34 个插件，解开后条目与内容逐字节相同，头部前 64 字节相同。图标不比像素：不到 128 px 的图标两边放大算法不同，锐度略有差别，接受。
- 34 个新包逐个过一遍 `kabegame-cli plugin run <包> --print-config`，确认应用这边能读。
- 把 `target/*/kabegame-cli` 改名藏起来，`deno task dev -c kabegame` 照常启动并装上插件。
