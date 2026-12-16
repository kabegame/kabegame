package app.kabegame

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/**
 * 由系统拉起、需要 Tauri 窗口的 Activity 向 Rust 要窗口：请求里带自己的 wry id，Rust 按 id 把窗口绑过来。
 *
 * - `MainActivity` 每次真正新建都要 `main`。安卓的 `tauri.conf` 不配窗口，`main` 只由这里的请求建出来；
 *   主界面结束时只有 `main` 随之销毁，畅游等别的窗口还在、进程不退出，主界面再起来时同一条路重建。
 * - `SurfActivity` 自己当入口（快捷方式）或从最近任务恢复时要畅游窗口。在应用里打开畅游时由 Rust 拉起
 *   `SurfActivity`，窗口在拉起时就绑好了，不请求。
 *
 * 配置变化重建不请求：tao / wry 保留窗口，wry 自己在新实例里重建 webview。
 *
 * 冷启动时请求先于 Rust 注册 Channel 到达（可能同时有主界面与几个畅游页的）：先排队，[listen] 注册时按序投递。
 * 只在主线程调用。消息的字段名与 Rust `android_window_host::WindowRequest` 一一对应。
 */
object WindowHost {
  private var listener: Channel? = null
  private val queued = ArrayDeque<JSObject>()

  fun requestMain(activity: WryActivity) = send(message("main", activity.id))

  fun requestSurf(activity: WryActivity, entry: SurfEntry) =
    send(
      message("surf", activity.id)
        .put("host", entry.host)
        .put("url", entry.url) // null 时 org.json 不写这个键，Rust 侧收到 None
        .put("navigate", entry.navigate),
    )

  /** 还在等窗口的畅游页被关掉了：Rust 据此安静地放弃，不再去结束它。 */
  fun surfGone(activityId: Int) = send(message("surfGone", activityId))

  private fun message(kind: String, activityId: Int): JSObject =
    JSObject().put("kind", kind).put("activityId", activityId)

  private fun send(message: JSObject) {
    val channel = listener
    if (channel == null) queued.addLast(message) else channel.send(message)
  }

  fun listen(channel: Channel) {
    listener = channel
    while (queued.isNotEmpty()) channel.send(queued.removeFirst())
  }
}

@InvokeArg
class WindowRequestListenArgs {
  lateinit var events: Channel
}

/** Rust 侧 `android_window_host` 的移动插件：只有一个命令，注册 [WindowHost] 的 Channel。 */
@TauriPlugin
class WindowHostPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun listenWindowRequests(invoke: Invoke) {
    val args = invoke.parseArgs(WindowRequestListenArgs::class.java)
    activity.runOnUiThread {
      WindowHost.listen(args.events)
      invoke.resolve()
    }
  }
}
