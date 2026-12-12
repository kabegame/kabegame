package app.kabegame

import android.app.Activity
import android.content.Intent
import android.os.Process
import android.util.Log
import java.util.UUID
import kotlin.system.exitProcess

/**
 * 进程被系统回收后、从最近任务点开的畅游页面（「孤儿」`SurfActivity`）的处理。
 *
 * 合法的 `SurfActivity` 只由 tao 经主界面拉起（Rust `WebviewWindowBuilder` 建窗时调主界面的
 * `startActivity`），主界面在这时给 intent 写上本进程的令牌（[stamp]）。系统从最近任务恢复时重放的是
 * 旧进程的 intent，令牌对不上，Rust 侧也没有这个窗口。
 *
 * - **进程里还没建过主界面**（孤儿是新进程的第一个 Activity）：此时 Rust 还没起来。只要
 *   `super.onCreate` 一执行，Rust 就会起来，Tauri 的 `main` 窗口与全部安卓插件都会绑到这个孤儿身上
 *   （主界面被装进畅游工具栏、关掉畅游就整个应用退出；插件构造时拿到的 Activity 也是它）。所以在
 *   `super.onCreate` 之前换一个干净的进程（[restartProcess]）：拉起独立进程里的
 *   [SurfRestoreActivity]，结束自己，杀掉本进程；跳板再拉起主界面。做法同 ProcessPhoenix。
 * - **进程里已有主界面**（Rust 在跑）：不能杀进程。照常 `super.onCreate`（Activity 要求），再拉起主界面、
 *   结束自己（[reopenInProcess]）。
 *
 * 结束用 `finishAndRemoveTask()`：孤儿是任务根时（畅游单独成栈）连卡片一起移除；压在主界面上时
 * （同一个任务栈）它只结束自己，主界面那条记录留着，由跳板以 `singleTask` 重新拉起。
 *
 * 两种情况都把 `onSaveInstanceState` 存下的站点 host（[STATE_HOST]）交给主界面，经桌面快捷方式同一条
 * 路径（`ACTION_OPEN_SURF`）重开这个站点；没存下就只回主界面。
 */
object SurfOrphan {
  private const val TAG = "Kabegame"

  /** 本进程的令牌：每个进程一份，进程重启后就变了。 */
  private val processToken: String = UUID.randomUUID().toString()
  private const val EXTRA_TOKEN = "app.kabegame.surf.processToken"

  /** `SurfActivity.onSaveInstanceState` 存站点 host 的键。 */
  const val STATE_HOST = "app.kabegame.surf.host"

  /** 本进程里是否建过主界面。`MainActivity.onCreate` 最先置位，之后不再清。 */
  @Volatile
  var mainCreated: Boolean = false
    private set

  fun markMainCreated() {
    mainCreated = true
  }

  /** 由主界面的 `startActivity` 调用：只给拉起 `SurfActivity` 的 intent 写令牌。 */
  fun stamp(intent: Intent) {
    if (intent.component?.className == SurfActivity::class.java.name) {
      intent.putExtra(EXTRA_TOKEN, processToken)
    }
  }

  /** 不是本进程的主界面拉起的（令牌缺失或对不上）。配置变化重建时 intent 不变，令牌照样对得上。 */
  fun isForeign(intent: Intent?): Boolean = intent?.getStringExtra(EXTRA_TOKEN) != processToken

  /**
   * 孤儿是进程入口：在 `super.onCreate` 之前调用，不返回。
   *
   * 跳板放在独立进程：同一个进程里 `startActivity` 之后立刻自杀，系统可能把要拉起的主界面排进这个
   * 正在死的进程里而丢掉。
   */
  fun restartProcess(activity: Activity, host: String?): Nothing {
    Log.w(TAG, "Surf page restored without its process (host=$host), restarting into MainActivity")
    activity.startActivity(
      Intent(activity, SurfRestoreActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        .putExtra(SurfRestoreActivity.EXTRA_PID, Process.myPid())
        .putExtra(SurfRestoreActivity.EXTRA_HOST, host),
    )
    activity.finishAndRemoveTask()
    Process.killProcess(Process.myPid())
    exitProcess(0)
  }

  /** 孤儿出现在 Rust 已经在跑的进程里：在 `super.onCreate` 之后调用，调用方随即返回。 */
  fun reopenInProcess(activity: Activity, host: String?) {
    Log.w(TAG, "Surf page restored without its session (host=$host), handing over to MainActivity")
    activity.startActivity(mainIntent(activity, host))
    activity.finishAndRemoveTask()
  }

  /** 拉起主界面的 intent：有 host 时带上重开畅游的 action。 */
  fun mainIntent(activity: Activity, host: String?): Intent {
    val intent = Intent(activity, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (!host.isNullOrBlank()) {
      intent.setAction(SurfShortcuts.ACTION_OPEN_SURF).putExtra(SurfShortcuts.EXTRA_HOST, host)
    }
    return intent
  }
}
