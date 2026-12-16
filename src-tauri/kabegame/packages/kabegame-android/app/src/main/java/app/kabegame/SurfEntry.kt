package app.kabegame

import android.content.Intent
import android.os.Bundle

/**
 * 一次「畅游页自己当入口」的请求：打开哪个站点、从哪里开始。
 *
 * 来源有两种：外部 intent 经跳板 [SurfEntryActivity] 解析（[parse]），或畅游页从最近任务恢复时读回自己存下的
 * 站点与页面。在跳板 → `SurfActivity` 的 intent 与 saved state 里用同一组键（[writeTo] / [read]）。
 *
 * @property url 站点没开着时从哪里开始；空就是记录的 `rootUrl`。
 * @property navigate true 是按地址打开：没有记录就建一条，站点已经开着时导航过去。false 是按记录打开
 *   （快捷方式、恢复）：只认已有记录，站点已经开着时只切过去，不动正在看的页面。
 */
data class SurfEntry(val host: String, val url: String?, val navigate: Boolean) {
  fun writeTo(target: Bundle) {
    target.putString(KEY_HOST, host)
    target.putString(KEY_URL, url)
    target.putBoolean(KEY_NAVIGATE, navigate)
  }

  companion object {
    private const val KEY_HOST = "app.kabegame.surf.host"
    private const val KEY_URL = "app.kabegame.surf.url"
    private const val KEY_NAVIGATE = "app.kabegame.surf.navigate"

    /**
     * 解析外部 intent，不认识的返回 null。快捷方式只带 host，开哪个地址由 Rust 按已有记录决定：
     * 跳板是导出的，外部应用伪造 intent 也只能打开已有记录。
     */
    fun parse(intent: Intent): SurfEntry? = when (intent.action) {
      SurfShortcuts.ACTION_OPEN_SURF ->
        intent.getStringExtra(SurfShortcuts.EXTRA_HOST)
          ?.takeIf { it.isNotBlank() }
          ?.let { SurfEntry(it, url = null, navigate = false) }
      else -> null
    }

    /** 读 [writeTo] 写下的内容；没有站点时返回 null（Rust 拉起的畅游页、什么都没存下的恢复）。 */
    fun read(source: Bundle?): SurfEntry? {
      val host = source?.getString(KEY_HOST)?.takeIf { it.isNotBlank() } ?: return null
      return SurfEntry(host, source.getString(KEY_URL), source.getBoolean(KEY_NAVIGATE))
    }
  }
}
