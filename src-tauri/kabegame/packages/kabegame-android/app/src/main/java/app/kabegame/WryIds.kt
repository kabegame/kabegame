package app.kabegame

import android.content.Intent
import android.os.Bundle
import kotlin.random.Random

/**
 * 不是 tao 拉起的 WryActivity 的 id：tao 的上下文表、wry 的 Activity / webview 表、Tauri 的窗口表都按它存，
 * Rust 也按它把窗口绑到指定的 Activity（`WebviewWindowBuilder::activity_id`）。
 *
 * 必须自己写：wry 用 `intent.extras?.getInt(KEY)` 取，intent 带了任何别的 extra（快捷方式的 host）却没有这个键时
 * 取到 0，两个这样拉起的 Activity 就撞了。tao 经 `WryActivity.startActivity(cls)` 拉起的已经带着随机 id。
 *
 * 取随机数，不能用进程内递增：id 存在 saved state 里，进程回收后恢复的 Activity 会带着上个进程的 id 回来，
 * 新进程的计数器从头数就会撞上它。
 */
object WryIds {
  /** wry 生成的 `WryActivity.kt` 里 `ACTIVITY_ID_KEY` 的值（那里是 private，只能照抄），升级 wry 时核对。 */
  const val KEY = "__wryActivityId"

  private fun next(): Int = Random.nextInt()

  /** 在 `super.onCreate`（或 `startActivity`）之前调用：intent 里还没有 id 才写。 */
  fun assign(intent: Intent) {
    if (!intent.hasExtra(KEY)) intent.putExtra(KEY, next())
  }

  /**
   * 恢复出来、但原来的窗口已经没了的 Activity 换一个新 id，在 `super.onCreate` 之前调用（有 saved state 时
   * wry 只看它，不看 intent）。沿用旧 id 的话，旧窗口的销毁事件若晚于新窗口处理，会按同一个 id 把新窗口删掉。
   */
  fun renew(savedInstanceState: Bundle) {
    savedInstanceState.putInt(KEY, next())
  }
}
