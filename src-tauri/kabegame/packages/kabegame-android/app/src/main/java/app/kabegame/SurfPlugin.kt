package app.kabegame

import android.app.Activity
import android.app.ActivityManager
import android.graphics.Bitmap
import android.os.Build
import android.webkit.CookieManager
import android.webkit.WebSettings
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/** 原生工具栏文案，由 Rust 用 `t!()` 按应用语言下发。 */
@InvokeArg
class SurfToolbarTexts {
  lateinit var back: String
  lateinit var forward: String
  lateinit var reload: String
  lateinit var address: String
  lateinit var collect: String
  lateinit var cancel: String
  lateinit var openApp: String
  lateinit var openInBrowser: String
  lateinit var close: String
  lateinit var closePopup: String
  lateinit var more: String
  lateinit var desktopSite: String
  lateinit var addToHome: String
}

@InvokeArg
class SurfAttachArgs {
  lateinit var label: String
  lateinit var host: String
  lateinit var url: String
  lateinit var events: Channel
  lateinit var texts: SurfToolbarTexts
  /** 派生不出桌面 UA（默认 UA 尚未登记）时为 null，「桌面版网站」菜单项隐藏。 */
  var desktopUserAgent: String? = null
  /** 记录当前是否以桌面版打开；配置变化重建时以它为准。 */
  var desktopMode: Boolean = false
  /** 任务卡片标题：站点名称，没有名称时是 host。 */
  var title: String = ""
  /** 任务卡片图标：站点 favicon 的 base64；还没抓到时为 null（用应用图标）。 */
  var icon: String? = null
  /** 入口页（快捷方式、恢复）自己要的窗口：它的 wry id。Rust 拉起的页为 null。 */
  var activityId: Int? = null
}

@InvokeArg
class SurfEntryArgs {
  var activityId: Int = 0
}

@InvokeArg
class SurfLabelArgs {
  lateinit var label: String
}

/** 站点改名或 favicon 抓到后，Rust 推来新的任务卡片标题与图标。 */
@InvokeArg
class SurfTaskArgs {
  lateinit var label: String
  lateinit var title: String
  var icon: String? = null
}

@InvokeArg
class SurfCollectRunningArgs {
  lateinit var label: String
  var running: Boolean = false
}

@InvokeArg
class SurfCookieArgs {
  lateinit var url: String
}

@InvokeArg
class SurfShortcutArgs {
  lateinit var host: String
  lateinit var label: String
  /** 站点 favicon 的 base64；没有时用首字母图标。 */
  var icon: String? = null
  /** 发出固定请求后的提示（国产 ROM 常默认关闭「创建桌面快捷方式」权限且无回调）。 */
  var hint: String = ""
  /** 已固定过时的提示：不再发请求（部分桌面会再弹一次确认框或静默无反应）。 */
  var alreadyPinnedHint: String = ""
}

@InvokeArg
class SurfShortcutDisableArgs {
  lateinit var host: String
  lateinit var message: String
}

data class SurfBinding(
  val label: String,
  val host: String,
  val url: String,
  val events: Channel,
  val texts: SurfToolbarTexts,
  val desktopUserAgent: String?,
  /** 桌面模式：切换时就地更新，配置变化重建时交给新实例。 */
  var desktopMode: Boolean,
  /** 任务卡片的标题与图标（favicon 解出的位图）：`updateTask` 就地更新，配置变化重建时交给新实例。 */
  var title: String,
  var icon: Bitmap?,
)

private class PendingAttach(val binding: SurfBinding, val invoke: Invoke, val activityId: Int?)

/**
 * Activity 与 `attach` 的会合点：两边到达顺序不定。
 *
 * - Activity 先到：登记后等 binding。
 * - `attach` 先到：先存 binding 与 invoke，等 `setContentView` 完成 IPC 替换后再一起 resolve，
 *   这样 Rust 能拿到 `ipcAvailable`。找不到 Activity 时（Activity 已销毁）reject，避免 Rust 干等。
 *
 * 入口页（快捷方式、从最近任务恢复）先于窗口存在，按 wry id 记在 [waiting]，直到绑上或 Rust 拒绝
 * （[finishWaiting]）。只在主线程调用。
 */
object SurfRegistry {
  private val activities = HashMap<String, SurfActivity>()
  private val pending = HashMap<String, PendingAttach>()
  /** 配置变化重建时旧实例留下的 binding，由同 label 的新实例接走。 */
  private val carried = HashMap<String, SurfBinding>()
  /**
   * 本进程里还活着的畅游页的 wry id（有窗口、正由 Rust 绑定，或已请求窗口）。配置变化重建时保留，所以带着
   * saved state 起来的页据此分清：在表里是重建，窗口还在；不在就是恢复，要重新请求窗口。
   */
  private val live = HashSet<Int>()
  /** 已请求窗口、还没绑上的入口页。 */
  private val waiting = HashMap<Int, SurfActivity>()

  fun isLive(activityId: Int): Boolean = activityId in live

  /** 每个实例 `onCreate` 时登记；还在等窗口时配置变化重建的，把等待中的页换成新实例。 */
  fun register(activity: SurfActivity) {
    live.add(activity.id)
    if (activity.id in waiting) waiting[activity.id] = activity
  }

  /** 入口页向 Rust 要窗口。 */
  fun requestWindow(activity: SurfActivity, entry: SurfEntry) {
    waiting[activity.id] = activity
    WindowHost.requestSurf(activity, entry)
  }

  /** Rust 没有给它建窗口：结束这一页，不留空白卡片。已经绑上或已经关掉的不在表里，什么都不做。 */
  fun finishWaiting(activityId: Int) {
    waiting.remove(activityId)?.finishAndRemoveTask()
  }

  /** 页真的没了（不是配置变化重建）。还在等窗口的要告诉 Rust，并了结等着它的 attach。 */
  fun forget(activityId: Int) {
    live.remove(activityId)
    if (waiting.remove(activityId) != null) WindowHost.surfGone(activityId)
    pending.entries.filter { it.value.activityId == activityId }.forEach { (label, attach) ->
      pending.remove(label)
      attach.invoke.reject("畅游页面已关闭")
    }
  }

  fun attach(binding: SurfBinding, invoke: Invoke, activityId: Int?) {
    val activity = activities[binding.label]
    if (activity == null) {
      if (activityId != null && activityId !in live) {
        invoke.reject("畅游页面已关闭")
        return
      }
      pending[binding.label] = PendingAttach(binding, invoke, activityId)
    } else {
      activity.bind(binding)
      resolve(invoke, activity)
    }
  }

  fun onActivityReady(label: String, activity: SurfActivity) {
    activities[label] = activity
    val attach = pending.remove(label)
    if (attach != null) {
      carried.remove(label)
      activity.bind(attach.binding)
      resolve(attach.invoke, activity)
    } else {
      carried.remove(label)?.let { activity.bind(it) }
    }
  }

  /** [carry] 非空表示配置变化重建：保留 binding（及未完成的 attach），等新实例接走。 */
  fun onActivityGone(label: String, activity: SurfActivity, carry: SurfBinding? = null) {
    if (activities[label] === activity) {
      activities.remove(label)
      if (carry != null) {
        carried[label] = carry
      } else {
        carried.remove(label)
        pending.remove(label)?.let { attach -> attach.invoke.reject("畅游页面已关闭") }
      }
    }
  }

  fun get(label: String): SurfActivity? = activities[label]

  /**
   * 更新任务卡片的标题与图标。配置变化重建途中（旧实例已走、新实例未到）或 attach 还在等 Activity 时，
   * 改的是交接中的 binding，新实例 bind 时用上。
   */
  fun updateTask(label: String, title: String, icon: Bitmap?) {
    activities[label]?.updateTask(title, icon)
    listOfNotNull(carried[label], pending[label]?.binding).forEach {
      it.title = title
      it.icon = icon
    }
  }

  private fun resolve(invoke: Invoke, activity: SurfActivity) {
    waiting.remove(activity.id)
    invoke.resolve(JSObject().put("ipcAvailable", activity.ipcAvailable))
  }
}

@TauriPlugin
class SurfPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun attach(invoke: Invoke) {
    val args = invoke.parseArgs(SurfAttachArgs::class.java)
    activity.runOnUiThread {
      SurfRegistry.attach(
        SurfBinding(
          args.label,
          args.host,
          args.url,
          args.events,
          args.texts,
          args.desktopUserAgent,
          args.desktopMode,
          args.title.ifBlank { args.host },
          taskIcon(args.icon),
        ),
        invoke,
        args.activityId,
      )
    }
  }

  /** 系统 WebView 默认 UA：畅游内容页不改 UA，它就是 Cookie 的签发 UA，Rust 登记给 cefUserAgent()。 */
  @Command
  fun getDefaultUserAgent(invoke: Invoke) {
    activity.runOnUiThread {
      try {
        invoke.resolve(JSObject().apply { put("userAgent", WebSettings.getDefaultUserAgent(activity)) })
      } catch (error: Exception) {
        invoke.reject("读取 WebView 默认 UA 失败: ${error.message}", error)
      }
    }
  }

  /**
   * 下载补头用的 Cookie（含 HttpOnly），已是 `a=b; c=d` 形式。
   *
   * 不用 wry 的 `cookies_for_url`：生成的 `RustWebView.getCookies` 把 `getCookie` 声明成非空，
   * 媒体 CDN 等没有 Cookie 的 URL 返回 null 时会在主线程抛 NPE 让应用崩溃。
   */
  @Command
  fun getCookie(invoke: Invoke) {
    val args = invoke.parseArgs(SurfCookieArgs::class.java)
    activity.runOnUiThread {
      try {
        val cookie = CookieManager.getInstance().getCookie(args.url) ?: ""
        invoke.resolve(JSObject().apply { put("cookie", cookie) })
      } catch (error: Exception) {
        invoke.reject("读取 Cookie 失败: ${error.message}", error)
      }
    }
  }

  /** Rust 回推一键下载运行态：运行中工具栏换成转圈。 */
  @Command
  fun setCollectRunning(invoke: Invoke) {
    val args = invoke.parseArgs(SurfCollectRunningArgs::class.java)
    activity.runOnUiThread {
      SurfRegistry.get(args.label)?.setCollectRunning(args.running)
      invoke.resolve()
    }
  }

  /** 结束畅游：任务卡片一起移除；`onDestroy` 照常发 `closed`。 */
  @Command
  fun close(invoke: Invoke) = onSurf(invoke) { it.finishAndRemoveTask() }

  /** 同一站点再次打开时，把它已有的任务带到前台（`AppTask.moveToFront` 不需要权限）。 */
  @Command
  fun focus(invoke: Invoke) = onSurf(invoke) { surf ->
    val tasks = surf.getSystemService(ActivityManager::class.java).appTasks
    // 任务在枚举之后、读 taskInfo 之前没了会抛 IllegalArgumentException，当作不匹配。
    val task = tasks.firstOrNull { runCatching { appTaskId(it) }.getOrNull() == surf.taskId }
      ?: throw IllegalStateException("畅游任务不存在")
    task.moveToFront()
  }

  @Command
  fun updateTask(invoke: Invoke) {
    val args = invoke.parseArgs(SurfTaskArgs::class.java)
    activity.runOnUiThread {
      SurfRegistry.updateTask(args.label, args.title, taskIcon(args.icon))
      invoke.resolve()
    }
  }

  /** 入口页没能得到窗口（没有记录、站点已经开着、建窗口失败等）：结束它。 */
  @Command
  fun finishEntry(invoke: Invoke) {
    val args = invoke.parseArgs(SurfEntryArgs::class.java)
    activity.runOnUiThread {
      SurfRegistry.finishWaiting(args.activityId)
      invoke.resolve()
    }
  }

  @Command
  fun pinShortcut(invoke: Invoke) {
    val args = invoke.parseArgs(SurfShortcutArgs::class.java)
    activity.runOnUiThread {
      try {
        val supported = SurfShortcuts.isSupported(activity)
        val requested = supported &&
          SurfShortcuts.requestPin(
            activity,
            args.host,
            args.label,
            SurfShortcuts.decodeIcon(args.icon),
            args.hint,
            args.alreadyPinnedHint,
          )
        invoke.resolve(JSObject().apply {
          put("supported", supported)
          put("requested", requested)
        })
      } catch (error: Exception) {
        invoke.reject("添加桌面快捷方式失败: ${error.message}", error)
      }
    }
  }

  @Command
  fun updateShortcut(invoke: Invoke) {
    val args = invoke.parseArgs(SurfShortcutArgs::class.java)
    activity.runOnUiThread {
      runCatching {
        SurfShortcuts.update(activity, args.host, args.label, SurfShortcuts.decodeIcon(args.icon))
      }
      invoke.resolve()
    }
  }

  @Command
  fun disableShortcut(invoke: Invoke) {
    val args = invoke.parseArgs(SurfShortcutDisableArgs::class.java)
    activity.runOnUiThread {
      runCatching { SurfShortcuts.disable(activity, args.host, args.message) }
      invoke.resolve()
    }
  }

  private fun taskIcon(base64: String?): Bitmap? =
    SurfShortcuts.decodeIcon(base64)?.let(SurfShortcuts::decodeFavicon)

  private fun onSurf(invoke: Invoke, block: (SurfActivity) -> Unit) {
    val label = invoke.parseArgs(SurfLabelArgs::class.java).label
    activity.runOnUiThread {
      val surf = SurfRegistry.get(label)
      if (surf == null) {
        invoke.reject("畅游页面未打开")
        return@runOnUiThread
      }
      try {
        block(surf)
        invoke.resolve()
      } catch (error: Exception) {
        invoke.reject("畅游操作失败: ${error.message}", error)
      }
    }
  }
}

/** `AppTask` 的任务 id：API 29 起是 `taskId`，之前是（已过时的）`id`。 */
internal fun appTaskId(task: ActivityManager.AppTask): Int {
  val info = task.taskInfo
  return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) info.taskId else @Suppress("DEPRECATION") info.id
}
