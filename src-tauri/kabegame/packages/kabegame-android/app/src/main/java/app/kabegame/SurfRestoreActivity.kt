package app.kabegame

import android.app.Activity
import android.os.Bundle
import android.os.Process
import android.os.SystemClock
import java.io.File

/**
 * [SurfOrphan.restartProcess] 的跳板，跑在独立进程 `:restore` 里、没有界面（`Theme.NoDisplay`）。
 *
 * 普通 `Activity`，不是 wry / Tauri 的 Activity：这个进程不加载 Rust 库、不起 Tauri。
 * 确认主进程已经死了，再拉起主界面（新进程的第一个 Activity 是主界面，`main` 窗口与插件都绑在它身上），
 * 之后结束自己并退出本进程。
 */
class SurfRestoreActivity : Activity() {
  companion object {
    const val EXTRA_PID = "app.kabegame.surf.restore.pid"
    const val EXTRA_HOST = "app.kabegame.surf.restore.host"

    /** 等主进程退出的上限。孤儿发出启动请求后立刻自杀，跳板进程起来时它通常早就没了。 */
    private const val WAIT_MAIN_EXIT_MS = 1000L
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val pid = intent.getIntExtra(EXTRA_PID, -1)
    if (pid > 0 && pid != Process.myPid()) {
      // 同 uid 的进程可以互杀；孤儿自杀失败时在这里补一刀，再等它真正退出。
      Process.killProcess(pid)
      val deadline = SystemClock.uptimeMillis() + WAIT_MAIN_EXIT_MS
      while (File("/proc/$pid").exists() && SystemClock.uptimeMillis() < deadline) {
        SystemClock.sleep(20)
      }
    }
    startActivity(SurfOrphan.mainIntent(this, intent.getStringExtra(EXTRA_HOST)))
    // Theme.NoDisplay 要求在 onResume 之前 finish。
    finish()
    Process.killProcess(Process.myPid())
  }
}
