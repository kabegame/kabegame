import { WINDOW_KIND } from "./windowKind";

// 入口分发：主窗口与壁纸窗口共用 index.html，按 ?window= 选择 bootstrap。
// 两套 bootstrap 用动态导入，保证壁纸窗口不会把主界面的组件 / 路由打进自己的 chunk。
//
// 两个分支必须保持「形状不同」（这里靠提前 return）：若写成 if / else 里各一句
// `void import(...)`，Rollup 会把两条同形语句折叠成一个三元表达式，Vite 为动态
// import 注入的 `__vitePreload(factory, deps)` 便只剩一份 deps —— 取的是 else
// 分支那份。壁纸窗口的 JS 仍由浏览器原生 import 加载、照常运行，但 Vite 只在
// deps 里注入 CSS，于是壁纸窗口永远拿不到自己 chunk 的样式（`.wallpaper-layer`
// 的绝对定位、`html / body / #app` 的尺寸全都没有），桌面上只剩一片空白。
async function boot(): Promise<void> {
  if (WINDOW_KIND === "wallpaper") {
    await import("./bootstrap/wallpaper");
    return;
  }
  await import("./bootstrap/app");
}

void boot();
