package app.kabegame

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.widget.Toast

/**
 * 外部入口（桌面快捷方式、别的应用打开网址与分享链接）的跳板：没有界面，把 intent 解析成 [SurfEntry]，
 * 拉起 `SurfActivity` 后结束自己。不经过主界面，进程里可以只有畅游。
 *
 * 普通 `Activity`，不是 wry / Tauri 的 Activity，不加载 Rust。`SurfActivity` 不导出，外部输入只在这里解析：
 * 直接导出它的话，外部应用带上 wry 的 id 就能冒充 Rust 拉起的页，那样的页不请求窗口、永远空白。
 */
class SurfEntryActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val entry = SurfEntry.parse(intent)
    if (entry != null) {
      // 不设 action：tao 会把 VIEW / SEND 的 intent 当成「打开链接」处理。
      val target = Intent(this, SurfActivity::class.java).putExtras(Bundle().also(entry::writeTo))
      WryIds.assign(target)
      startActivity(target)
    } else if (intent.action == Intent.ACTION_SEND) {
      // Rust 没有加载，拿不到应用内的语言，文案走系统资源、跟系统语言。
      Toast.makeText(applicationContext, R.string.surf_share_no_url, Toast.LENGTH_SHORT).show()
    }
    // Theme.NoDisplay 要求在 onResume 之前 finish。
    finish()
  }
}
