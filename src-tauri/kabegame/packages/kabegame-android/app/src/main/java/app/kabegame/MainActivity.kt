package app.kabegame

import android.content.ContentResolver
import android.content.Intent
import android.content.IntentSender
import android.database.Cursor
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.enableEdgeToEdge
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.ActivityResult
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.activity.result.ActivityResultCallback
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.webkit.WebViewCompat
import app.kabegame.plugin.PickerLauncherHost
import app.kabegame.plugin.TaskNotificationPermissionHost
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.net.URLDecoder

/** wry 生成的 `WryActivity.kt` 中 `ACTIVITY_ID_KEY` 的值（那里是 private，只能照抄）。 */
private const val WRY_ACTIVITY_ID_KEY = "__wryActivityId"

class MainActivity : TauriActivity(), PickerLauncherHost, TaskNotificationPermissionHost {
  private var folderPickerCallback: ActivityResultCallback<ActivityResult>? = null
  private var filePickerCallback: ActivityResultCallback<ActivityResult>? = null
  private var webView: WebView? = null
  private var pendingImportPath: String? = null
  /** 爬虫页面显示时接管返回键：优先把停靠的页面放回主界面下。 */
  private var crawlerBack: OnBackPressedCallback? = null

  /** 用于在 onPageFinished 时再次注入安全区（主文档加载完成后 document 才稳定） */
  private var lastSystemInsets: Insets? = null
  internal fun injectSafeAreaInsetsForPageFinished(w: WebView) = injectSafeAreaInsets(w, w)
  private fun injectSafeAreaInsets(w: WebView, v: android.view.View, insets: Insets? = null) {
      val root = ViewCompat.getRootWindowInsets(v)
      val i = insets ?: lastSystemInsets ?: root?.getInsets(WindowInsetsCompat.Type.systemBars())
      if (i == null) {
          return
      }
      lastSystemInsets = i
      val density = v.resources.displayMetrics.density
      val top = i.top / density
      val bottom = i.bottom / density
      val left = i.left / density
      val right = i.right / density
      val js = """
          (function(){var d=document.documentElement;if(d){d.style.setProperty('--sat','${top}px');d.style.setProperty('--sab','${bottom}px');d.style.setProperty('--sal','${left}px');d.style.setProperty('--sar','${right}px');}})();
      """.trimIndent()
      w.evaluateJavascript(js, null)
  }

  private val folderPickerLauncher = registerForActivityResult(
    ActivityResultContracts.StartActivityForResult()
  ) { result ->
    folderPickerCallback?.onActivityResult(result)
    folderPickerCallback = null
  }

  private val filePickerLauncher = registerForActivityResult(
    ActivityResultContracts.StartActivityForResult()
  ) { result ->
    filePickerCallback?.onActivityResult(result)
    filePickerCallback = null
  }

  private var pickImagesCallback: ((List<Uri>) -> Unit)? = null
  private val pickImagesLauncher = registerForActivityResult(
    ActivityResultContracts.PickMultipleVisualMedia()
  ) { uris ->
    pickImagesCallback?.invoke(uris)
    pickImagesCallback = null
  }

  private var pickVideosCallback: ((List<Uri>) -> Unit)? = null
  private val pickVideosLauncher = registerForActivityResult(
    ActivityResultContracts.PickMultipleVisualMedia()
  ) { uris ->
    pickVideosCallback?.invoke(uris)
    pickVideosCallback = null
  }

  private var pickKgpgCallback: ((ActivityResult) -> Unit)? = null
  private val pickKgpgFileLauncher = registerForActivityResult(
    ActivityResultContracts.StartActivityForResult()
  ) { result ->
    pickKgpgCallback?.invoke(result)
    pickKgpgCallback = null
  }

  private var deleteRequestCallback: ((ActivityResult) -> Unit)? = null
  private val deleteRequestLauncher = registerForActivityResult(
    ActivityResultContracts.StartIntentSenderForResult()
  ) { result ->
    deleteRequestCallback?.invoke(result)
    deleteRequestCallback = null
  }

  private var notificationPermissionCallback: ((Boolean) -> Unit)? = null
  private val notificationPermissionLauncher = registerForActivityResult(
    ActivityResultContracts.RequestPermission()
  ) { granted ->
    notificationPermissionCallback?.invoke(granted)
    notificationPermissionCallback = null
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    android.util.Log.i("Kabegame", "MainActivity.onCreate start")
    // 最先置位：之后才建的 SurfActivity 据此知道本进程的 Rust 已经由主界面拉起（见 SurfOrphan）。
    SurfOrphan.markMainCreated()
    try {
      enableEdgeToEdge()
      pinMainActivityId()
      super.onCreate(savedInstanceState)
      // 重建（配置变化 / 进程回收后恢复）会带回同一个 intent，不能再次打开畅游或导入。
      if (savedInstanceState == null) handleIntent(intent)
      android.util.Log.i("Kabegame", "MainActivity.onCreate done")
    } catch (e: Throwable) {
      android.util.Log.e("Kabegame", "MainActivity.onCreate crash", e)
      throw e
    }
  }

  /**
   * 让主界面的 wry ActivityId 恒为最小值，绕开 tao 的 JNI 引用泄漏。
   *
   * tao 的 `MonitorHandle::size()`（Tauri 每建一个 webview 都会经 `inner_size()` 调一次）用的是
   * `WINDOW_MANAGER` 里 **id 最小**的 Activity 的 window manager，并在永不返回 Java 的事件循环线程上
   * 取 `WindowMetrics`，局部引用不释放。子 Activity（畅游 / 爬虫宿主）的 id 是 `Random.nextInt()`，
   * 约一半概率比主界面的 `hashCode()` 小，于是被选中并在关闭后被钉在堆里。主界面 id 取
   * `Int.MIN_VALUE` 后恒被选中，而它本来就常驻。
   *
   * 必须在 `super.onCreate` 之前写：`WryActivity.onCreate` 按 savedInstanceState → intent extra →
   * `hashCode()` 的顺序取 id，重建时由它自己的 `onSaveInstanceState` 带回同一个值。
   * key 是 wry 生成的 `WryActivity.kt` 里的私有常量 `ACTIVITY_ID_KEY`，升级 wry 时要核对。
   */
  private fun pinMainActivityId() {
    intent.putExtra(WRY_ACTIVITY_ID_KEY, Int.MIN_VALUE)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    handleIntent(intent)
  }

  /**
   * tao 建畅游窗口时经主界面拉起 `SurfActivity`（`WryActivity.startActivity(cls)` 最后落到这里）：
   * 给 intent 写上本进程的令牌，`SurfActivity` 据此认出进程回收后从最近任务恢复的孤儿（见 SurfOrphan）。
   * 只动拉起 `SurfActivity` 的 intent。
   */
  override fun startActivity(intent: Intent, options: Bundle?) {
    SurfOrphan.stamp(intent)
    super.startActivity(intent, options)
  }

  /**
   * 主界面 WebView 的渲染进程退出（被外部页面拖崩或被系统回收）：这个 WebView 已不可用，
   * 先摘下，再重建 Activity，由 wry 按原属性重建主 webview（destroy 交给 onDestroy）。
   * 重建 post 出去，让共用渲染进程的其它 WebView 先各自收到回调。
   */
  private fun onMainRenderProcessGone(view: WebView) {
    android.util.Log.w("Kabegame", "Main WebView render process gone, recreating MainActivity")
    (view.parent as? android.view.ViewGroup)?.removeView(view)
    window.decorView.post { if (!isFinishing && !isDestroyed) recreate() }
  }

  /**
   * wry 从不调 WebView.destroy()。配置变化重建时它保留按 webview id 登记的回调，在新 Activity 里
   * 新建 webview；旧实例若不销毁，页面会继续运行，并以同一 id 向 Rust 发 IPC（响应却回到新页面）。
   * 放在 super 之后，保证 wry 先拿到 webview id。
   */
  override fun onDestroy() {
    // 先摘掉爬虫容器的引用：重建后的 MainActivity 会把它们重新挂到新的内容根节点。
    CrawlerHost.detachMain(this)
    val old = webView
    super.onDestroy()
    old?.let {
      (it.parent as? android.view.ViewGroup)?.removeView(it)
      it.destroy()
    }
    webView = null
    crawlerBack = null
  }

  /**
   * 爬虫页面（停靠在主 webview 下面）显示时接管返回键：按返回只「收起」，不退出主界面。
   * 没有显示任何爬虫页面时禁用本回调，交回主界面的默认返回行为。
   */
  private fun installCrawlerBackCallback() {
    crawlerBack?.remove()
    val callback = object : OnBackPressedCallback(false) {
      override fun handleOnBackPressed() {
        CrawlerHost.hideShown()
      }
    }
    onBackPressedDispatcher.addCallback(this, callback)
    crawlerBack = callback
  }

  fun setCrawlerBackEnabled(enabled: Boolean) {
    crawlerBack?.isEnabled = enabled
  }

  // 重写 onWebViewCreate 以捕获 WebView 实例
  override fun onWebViewCreate(webView: WebView) {
      this.webView = webView
      super.onWebViewCreate(webView)

      // 禁用双指缩放，防止整页被缩放
      webView.settings.apply {
        setSupportZoom(false)
        builtInZoomControls = false
        displayZoomControls = false
      }

      // 消费 hover 事件，使页面内所有 :hover 样式不触发（触摸设备上更一致）
      webView.setOnHoverListener { _, _ -> true }

      // 如果有待处理的导入路径，立即处理
      pendingImportPath?.let {
          triggerImportPlugin(it)
          pendingImportPath = null
      }

      // 包装 WebViewClient 以拦截 content:// 请求并流式返回
      // 使用 post {} 延迟执行，确保 wry 已完成 setWebViewClient(RustWebViewClient)
      webView.post {
          wrapWebViewClientForContentUriStreaming(webView)
      }

      // 注入系统安全区到 WebView CSS 变量，供 env(safe-area-inset-*) 在 Android 上使用
      ViewCompat.setOnApplyWindowInsetsListener(webView) { v, windowInsets ->
          val insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars())
          injectSafeAreaInsets(webView, v, insets)
          windowInsets
      }
      ViewCompat.requestApplyInsets(webView)
      webView.postDelayed({
          injectSafeAreaInsets(webView, webView)
      }, 500)

      // 必须在 super.onWebViewCreate（wry 的 setWebView）之后注册：分发器先调用最后注册的回调，
      // 而 wry 在 setWebView 里注册的回调会把返回键消费成主界面 webview 的后退。
      installCrawlerBackCallback()
      // 主界面重建后，把仍在运行的爬虫页面容器挂到新的内容根节点（爬到下面继续跑）。
      CrawlerHost.attachMain(this)
  }

  /**
   * 包装 WebViewClient 以支持 content:// URI 流式加载
   * 仅在 API 26+ 上可用（WebView.getWebViewClient() 需要 API 26）
   */
  private fun wrapWebViewClientForContentUriStreaming(webView: WebView) {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
          try {
              val originalClient = WebViewCompat.getWebViewClient(webView)
                  ?: run {
                      android.util.Log.w("Kabegame", "Failed to get original WebViewClient, skipping content:// streaming wrapper")
                      return
                  }
              val wrappedClient = ContentUriStreamClient(
                  applicationContext,
                  originalClient,
                  onRenderProcessGoneCallback = { view -> this@MainActivity.onMainRenderProcessGone(view) },
              ) { v, _ ->
                  v?.let {
                      this@MainActivity.injectSafeAreaInsetsForPageFinished(it)
                  }
              }
              webView.webViewClient = wrappedClient
          } catch (e: Exception) {
              android.util.Log.e("Kabegame", "Failed to wrap WebViewClient for content:// streaming", e)
          }
      } else {
          android.util.Log.w("Kabegame", "Content:// streaming requires API 26+, current: ${Build.VERSION.SDK_INT}")
      }
  }

  fun startFolderPicker(intent: Intent, callback: ActivityResultCallback<ActivityResult>) {
    folderPickerCallback = callback
    folderPickerLauncher.launch(intent)
  }

  fun startFilePicker(intent: Intent, callback: ActivityResultCallback<ActivityResult>) {
    filePickerCallback = callback
    filePickerLauncher.launch(intent)
  }

  override fun launchFolderPicker(intent: Intent, onResult: (ActivityResult) -> Unit) {
    startFolderPicker(intent, ActivityResultCallback { onResult(it) })
  }

  override fun launchPickImages(onResult: (List<Uri>) -> Unit) {
    pickImagesCallback = onResult
    val request = androidx.activity.result.PickVisualMediaRequest.Builder()
      .setMediaType(ActivityResultContracts.PickVisualMedia.ImageOnly)
      .build()
    pickImagesLauncher.launch(request)
  }

  override fun launchPickVideos(onResult: (List<Uri>) -> Unit) {
    pickVideosCallback = onResult
    val request = androidx.activity.result.PickVisualMediaRequest.Builder()
      .setMediaType(ActivityResultContracts.PickVisualMedia.VideoOnly)
      .build()
    pickVideosLauncher.launch(request)
  }

  override fun launchPickKgpgFile(intent: Intent, onResult: (ActivityResult) -> Unit) {
    pickKgpgCallback = onResult
    pickKgpgFileLauncher.launch(intent)
  }

  override fun launchDeleteRequest(sender: IntentSender, onResult: (ActivityResult) -> Unit) {
    deleteRequestCallback = onResult
    deleteRequestLauncher.launch(IntentSenderRequest.Builder(sender).build())
  }

  override fun launchNotificationPermission(onResult: (Boolean) -> Unit) {
    notificationPermissionCallback = onResult
    notificationPermissionLauncher.launch(android.Manifest.permission.POST_NOTIFICATIONS)
  }

  /** 将 content:// URI 转为可读文件路径（供需要时使用） */
  fun copyContentUriToFile(uri: Uri): String? = copyContentUriToPrivateStorage(uri)

  private fun handleIntent(intent: Intent?) {
      if (intent == null) return
      
      val action = intent.action
      val data = intent.data

      // 桌面快捷方式打开畅游站点。从最近任务恢复时系统重放最初的 intent，要忽略。
      if (SurfShortcuts.ACTION_OPEN_SURF == action) {
          val fromHistory = (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0
          val host = intent.getStringExtra(SurfShortcuts.EXTRA_HOST)
          if (!fromHistory && !host.isNullOrBlank()) SurfShortcuts.deliver(host)
          return
      }
      
      // 处理 ACTION_VIEW（从文件管理器或其他应用打开）
      if (Intent.ACTION_VIEW == action && data != null) {
          val filePath = getFilePathFromUri(data)
          if (filePath != null && filePath.endsWith(".kgpg", ignoreCase = true)) {
              triggerImportPlugin(filePath)
          }
      }
  }

  private fun getFilePathFromUri(uri: Uri): String? {
      return when (uri.scheme) {
          "file" -> uri.path
          "content" -> copyContentUriToPrivateStorage(uri)
          else -> null
      }
  }

  private fun copyContentUriToPrivateStorage(uri: Uri): String? {
      try {
          val contentResolver = applicationContext.contentResolver
          var fileName: String? = null

          // 尝试从 ContentProvider 查询文件名
          contentResolver.query(uri, null, null, null, null)?.use { cursor ->
              if (cursor.moveToFirst()) {
                  val displayNameIndex = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                  if (displayNameIndex != -1) {
                      fileName = cursor.getString(displayNameIndex)
                  }
              }
          }

          // 如果查询失败，尝试从 URI 路径解析
          if (fileName == null) {
              fileName = uri.lastPathSegment
          }

          // 如果还是失败，回退到时间戳生成
          if (fileName == null) {
              val mimeType = contentResolver.getType(uri)
              val extension = MimeTypeMap.getSingleton().getExtensionFromMimeType(mimeType) ?: "kgpg"
              fileName = "imported_plugin_${System.currentTimeMillis()}.$extension"
          }

          // 简单的清理文件名（防止路径遍历等）
          fileName = File(fileName!!).name

          val destFile = File(applicationContext.cacheDir, fileName)
          
          // 如果文件已存在，先删除，确保覆盖
          if (destFile.exists()) {
              destFile.delete()
          }

          contentResolver.openInputStream(uri)?.use { inputStream ->
              FileOutputStream(destFile).use { outputStream ->
                  inputStream.copyTo(outputStream)
              }
          }
          return destFile.absolutePath
      } catch (e: Exception) {
          e.printStackTrace()
          return null
      }
  }

  private fun triggerImportPlugin(filePath: String) {
      if (webView == null) {
          pendingImportPath = filePath
          android.util.Log.d("Kabegame", "WebView not ready, caching import path: $filePath")
          return
      }
      
      // 构建 JS 代码调用前端全局函数
      val json = "\"${filePath.replace("\\", "\\\\").replace("\"", "\\\"")}\""
      val js = """
          if (window.onKabegameImportPlugin) {
              window.onKabegameImportPlugin($json);
          } else {
              console.warn('onKabegameImportPlugin not found');
          }
      """.trimIndent()
      
      android.util.Log.d("Kabegame", "Triggering import for: $filePath")
      runOnUiThread {
          webView?.evaluateJavascript(js, null)
      }
  }
}

/**
 * WebViewClient 包装类：拦截 content:// 与本地文件请求并返回流式 WebResourceResponse
 * 
 * 对于 content:// 请求（kbg-content.localhost）：
 * - 使用 ContentResolver.openInputStream() 打开流
 * - 返回 WebResourceResponse，WebView 会流式读取并解码渲染
 * 
 * 对于本地文件请求（kbg-local.localhost）：
 * - 将 URL path 解码为本地文件路径，仅允许应用私有目录（filesDir/cacheDir/externalFilesDir）
 * - 使用 FileInputStream 返回
 * 
 * 对于其他请求：
 * - 委托给原始 WebViewClient（通常是 wry 的 RustWebViewClient）
 */
private class ContentUriStreamClient(
    private val context: android.content.Context,
    private val delegate: WebViewClient,
    private val onRenderProcessGoneCallback: ((WebView) -> Unit)? = null,
    private val onPageFinishedCallback: ((WebView?, String?) -> Unit)? = null
) : WebViewClient() {

    private val contentResolver: ContentResolver get() = context.contentResolver

    companion object {
        private const val PROXY_HOST_CONTENT = "kbg-content.localhost"
        private const val PROXY_HOST_LOCAL = "kbg-local.localhost"
        private const val PROXY_HOST_PLUGIN_DOC = "kbg-plugin-doc.localhost"
    }

    override fun shouldInterceptRequest(
        view: WebView?,
        request: WebResourceRequest?
    ): WebResourceResponse? {
        val uri = request?.url ?: return delegate.shouldInterceptRequest(view, request)

        // 拦截本地文件代理 URL：http://kbg-local.localhost/<path> → 应用私有目录文件
        if (uri.host == PROXY_HOST_LOCAL) {
            try {
                val pathRaw = uri.path ?: return delegate.shouldInterceptRequest(view, request)
                val pathDecoded = URLDecoder.decode(pathRaw, "UTF-8")
                if (pathDecoded.isBlank()) return delegate.shouldInterceptRequest(view, request)
                val file = File(pathDecoded.trim())
                if (!file.exists() || !file.isFile) {
                    android.util.Log.w("Kabegame", "Local file not found: $pathDecoded")
                    return delegate.shouldInterceptRequest(view, request)
                }
                val canonicalPath = file.canonicalPath
                val allowedDirs = listOfNotNull(
                    context.filesDir?.canonicalPath,
                    context.cacheDir?.canonicalPath,
                    context.getExternalFilesDir(null)?.canonicalPath
                )
                val allowed = allowedDirs.any { dir -> canonicalPath.startsWith(dir) }
                if (!allowed) {
                    android.util.Log.w("Kabegame", "Local file path not in allowed dirs: $canonicalPath")
                    return delegate.shouldInterceptRequest(view, request)
                }
                val mimeType = MimeTypeMap.getSingleton().getMimeTypeFromExtension(
                    file.extension.lowercase()
                ) ?: "application/octet-stream"
                val inputStream = FileInputStream(file)
                return WebResourceResponse(mimeType, null, inputStream)
            } catch (e: Exception) {
                android.util.Log.e("Kabegame", "Error serving local file: $uri", e)
                return delegate.shouldInterceptRequest(view, request)
            }
        }

        // 拦截插件文档图片：http://kbg-plugin-doc.localhost/<pluginId>/<path> → KgpgDocImage 从 .kgpg 内 doc_root 流式读取
        if (uri.host == PROXY_HOST_PLUGIN_DOC) {
            val pathSegments = uri.pathSegments ?: return delegate.shouldInterceptRequest(view, request)
            if (pathSegments.size < 2) return delegate.shouldInterceptRequest(view, request)
            val pluginId = pathSegments[0]
            val encodedPath = pathSegments.subList(1, pathSegments.size).joinToString("/")
            val docPath = try {
                URLDecoder.decode(encodedPath, "UTF-8")
            } catch (_: Exception) {
                return delegate.shouldInterceptRequest(view, request)
            }
            return KgpgDocImage.openDocRootImage(context, pluginId, docPath)
                ?: delegate.shouldInterceptRequest(view, request)
        }

        // 拦截代理 URL：http://kbg-content.localhost/... → content://...
        if (uri.host == PROXY_HOST_CONTENT) {
            try {
                val contentUriStr = uri.toString().replace("http://$PROXY_HOST_CONTENT/", "content://")
                val contentUri = Uri.parse(contentUriStr)
                val mimeType = contentResolver.getType(contentUri) ?: guessMimeTypeFromUri(contentUri)

                // WebView 的 shouldInterceptRequest 路径不真正支持媒体 seek：实测它会忽略
                // 我们返回的 Content-Range，把分段响应当成「从第 0 字节起」解析，导致非 faststart
                // 的 MP4（moov 在末尾）永远播不出来并无限重试 Range 请求。
                // 因此对 content:// 一律整段返回 200、不声明 Accept-Ranges：播放器据此判定资源
                // 不可 seek，改为从头线性读到文件末尾的 moov，即可正常播放（代价：无法拖动进度、
                // 大视频会强制全量缓冲）。图片同样整段返回，无影响。
                val inputStream = contentResolver.openInputStream(contentUri)
                    ?: return delegate.shouldInterceptRequest(view, request)

                return WebResourceResponse(mimeType, null, inputStream)
            } catch (e: Exception) {
                return delegate.shouldInterceptRequest(view, request)
            }
        }

        return delegate.shouldInterceptRequest(view, request)
    }

    /**
     * 从 URI 路径猜测 MIME 类型（当 ContentResolver.getType() 返回 null 时使用）
     */
    private fun guessMimeTypeFromUri(uri: Uri): String {
        val path = uri.path ?: return "application/octet-stream"
        val ext = path.substringAfterLast('.', "").lowercase()
        return when (ext) {
            "jpg", "jpeg" -> "image/jpeg"
            "png" -> "image/png"
            "gif" -> "image/gif"
            "webp" -> "image/webp"
            "bmp" -> "image/bmp"
            "avif" -> "image/avif"
            else -> "application/octet-stream"
        }
    }

    // 委托其他方法给原始 client
    override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
        return delegate.shouldOverrideUrlLoading(view, request)
    }

    override fun onPageStarted(view: WebView?, url: String?, favicon: Bitmap?) {
        delegate.onPageStarted(view, url, favicon)
    }

    override fun onPageFinished(view: WebView?, url: String?) {
        delegate.onPageFinished(view, url)
        onPageFinishedCallback?.invoke(view, url)
    }

    override fun onReceivedError(
        view: WebView?,
        request: WebResourceRequest?,
        error: WebResourceError?
    ) {
        delegate.onReceivedError(view, request, error)
    }

    // 应用内所有 WebView（主界面、畅游、爬虫页）共用一个渲染进程；任何一个没处理渲染进程退出，
    // Chromium 就会杀掉整个应用进程。主界面接住后自行重建。
    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
        onRenderProcessGoneCallback?.invoke(view) ?: return false
        return true
    }
}
