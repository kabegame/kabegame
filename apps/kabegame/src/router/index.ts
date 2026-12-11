import { createRouter, createWebHistory } from "vue-router";
import type { RouteRecordRaw } from "vue-router";
import { IS_WEB } from "@/env";
import { trackPage } from "@/track/umami";

const routes: RouteRecordRaw[] = [
  {
    path: "/",
    redirect: { path: "/gallery" },
  },
  {
    path: "/gallery",
    name: "Gallery",
    component: () => import("@/views/Gallery.vue"),
    meta: { title: "route.gallery" },
  },
  {
    path: "/plugins",
    name: "PluginBrowser",
    component: () => import("@/views/PluginBrowser.vue"),
    meta: { title: "route.pluginBrowser" },
  },
  {
    path: "/albums",
    name: "Albums",
    component: () => import("@/views/Albums.vue"),
    meta: { title: "route.albums" },
  },
  {
    path: "/tasks/:taskId",
    name: "TaskDetail",
    component: () => import("@/views/TaskDetail.vue"),
    meta: { title: "route.taskDetail" },
  },
  {
    path: "/settings",
    name: "Settings",
    component: () => import("@/views/Settings.vue"),
    // 打开后定位到的设置项，和桌面弹窗走同一个参数
    props: (route) => ({ focus: typeof route.query.focus === "string" ? route.query.focus : undefined }),
    meta: { title: "route.settings" },
  },
  {
    path: "/surf",
    name: "Surf",
    component: () => import("@/views/Surf.vue"),
    meta: { title: "route.surf" },
  },
  {
    path: "/surf/:host/images",
    name: "SurfImages",
    component: () => import("@/views/SurfImages.vue"),
    meta: { title: "route.surfImages" },
  },
  {
    path: "/auto-configs",
    name: "AutoConfigs",
    component: () => import("@/views/AutoConfigs.vue"),
    meta: { title: "route.autoConfigs" },
  },
  {
    path: "/plugins/:pluginId",
    name: "PluginDetail",
    component: () => import("@/views/PluginDetail.vue"),
    meta: { title: "route.pluginDetail" },
  },
  {
    // 旧路径兼容：外部链接 / 历史记录仍可能指向 /plugin-browser
    path: "/plugin-browser",
    redirect: "/plugins",
  },
  // 新界面组件陈列（dev 专用，生产构建里整段被摇掉）
  ...(import.meta.env.DEV
    ? [{ path: "/dev/ui", name: "DevUiShowcase", component: () => import("@/views/dev/UiShowcase.vue") }]
    : []),
];

const router = createRouter({
  history: createWebHistory(),
  routes,
});

router.beforeEach((to, from, next) => {
  // Why: <router-link to="/other"> 默认不带 query 会丢 super；仅跨路径透传，
  // 同路径（SuperModeToggle 的 setSuper 关闭、页内 query 更新）不干预，允许显式关闭。
  if (IS_WEB && from.path !== to.path && from.query.super === "1" && to.query.super !== "1") {
    return next({ ...to, query: { ...to.query, super: "1" } });
  }

  next();
});

router.afterEach((to) => {
  trackPage(to.fullPath);
});

export default router;
