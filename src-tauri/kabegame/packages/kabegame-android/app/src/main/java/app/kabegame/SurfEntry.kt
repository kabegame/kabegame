package app.kabegame

import android.content.Intent
import android.net.Uri
import android.os.Bundle

/**
 * 一次「畅游页自己当入口」的请求：打开哪个站点、从哪里开始。
 *
 * 来源有两种：外部 intent 经跳板 [SurfEntryActivity] 解析（[parse]），或畅游页从最近任务恢复时读回自己存下的
 * 站点与页面。在跳板 → `SurfActivity` 的 intent 与 saved state 里用同一组键（[writeTo] / [read]）。
 *
 * @property url 站点没开着时从哪里开始；空就是记录的 `rootUrl`。
 * @property navigate true 是按地址打开（打开网址、分享）：没有记录就建一条，站点已经开着时导航过去。false 是按记录打开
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

    /** 分享文字里的网址。只收 URL 允许的 ASCII 字符：中文应用常把网址和中文、全角标点连在一起。 */
    private val HTTP_URL =
      Regex("""https?://[A-Za-z0-9\-._~:/?#\[\]@!$&'()*+,;=%]+""", RegexOption.IGNORE_CASE)

    /**
     * 解析外部 intent，不认识的返回 null。
     *
     * 快捷方式只带 host，开哪个地址由 Rust 按已有记录决定。打开网址与分享带的是完整地址，同在输入框里输入：
     * 跳板是导出的，任何应用都能这样打开一个网址，和把它交给浏览器一样。
     */
    fun parse(intent: Intent): SurfEntry? = when (intent.action) {
      SurfShortcuts.ACTION_OPEN_SURF ->
        intent.getStringExtra(SurfShortcuts.EXTRA_HOST)
          ?.takeIf { it.isNotBlank() }
          ?.let { SurfEntry(it, url = null, navigate = false) }
      Intent.ACTION_VIEW -> ofUrl(intent.dataString)
      // 分享的文字可能带样式（Spanned），getStringExtra 会取到 null。
      Intent.ACTION_SEND -> ofUrl(intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.let(::firstHttpUrl))
      else -> null
    }

    private fun ofUrl(url: String?): SurfEntry? {
      val uri = Uri.parse(url ?: return null).normalizeScheme()
      if (uri.scheme != "http" && uri.scheme != "https") return null
      val host = uri.host?.takeIf { it.isNotBlank() } ?: return null
      return SurfEntry(host, uri.toString(), navigate = true)
    }

    /** 文字里的第一个 http(s) 网址，去掉粘在末尾的标点与没有配对的右括号。 */
    internal fun firstHttpUrl(text: CharSequence): String? {
      var url = HTTP_URL.find(text)?.value ?: return null
      while (true) {
        val last = url.last()
        val extra = when (last) {
          '.', ',', ';', ':', '!', '?', '\'' -> true
          ')' -> url.count { it == ')' } > url.count { it == '(' }
          ']' -> url.count { it == ']' } > url.count { it == '[' }
          else -> false
        }
        if (!extra) return url
        url = url.dropLast(1)
      }
    }

    /** 读 [writeTo] 写下的内容；没有站点时返回 null（Rust 拉起的畅游页、什么都没存下的恢复）。 */
    fun read(source: Bundle?): SurfEntry? {
      val host = source?.getString(KEY_HOST)?.takeIf { it.isNotBlank() } ?: return null
      return SurfEntry(host, source.getString(KEY_URL), source.getBoolean(KEY_NAVIGATE))
    }
  }
}
