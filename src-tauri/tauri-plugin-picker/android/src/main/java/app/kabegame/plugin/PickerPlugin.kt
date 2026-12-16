package app.kabegame.plugin

import android.app.Activity
import android.content.pm.PackageManager
import android.content.ContentValues
import android.content.Intent
import android.content.IntentSender
import android.Manifest
import android.media.MediaMetadataRetriever
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.util.Base64
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.activity.result.ActivityResult
import androidx.documentfile.provider.DocumentFile
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import app.tauri.plugin.PluginManager
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.zip.ZipInputStream
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Activity 在 onCreate 之前注册的 launcher 提供给 PickerPlugin 使用，
 * 避免插件在 Activity 已 RESUMED 后才被创建时调用 registerForActivityResult 导致崩溃。
 */
interface PickerLauncherHost {
    fun launchFolderPicker(intent: Intent, onResult: (ActivityResult) -> Unit)
    fun launchPickImages(onResult: (List<Uri>) -> Unit)
    fun launchPickVideos(onResult: (List<Uri>) -> Unit)
    fun launchPickKgpgFile(intent: Intent, onResult: (ActivityResult) -> Unit)
    fun launchDeleteRequest(sender: IntentSender, onResult: (ActivityResult) -> Unit)
}


@TauriPlugin
class PickerPlugin(private val activity: Activity) : Plugin(activity) {
    companion object {
        private const val TAG = "PickerPlugin"
    }

    // dev/prod 装成不同 applicationId（app.kabegame.dev / app.kabegame，见 TAURI_CLI_FORK），
    // 保存到系统相册的目录随之隔离：dev → Kabegame-dev，prod → Kabegame。
    // 依赖运行时 applicationId，故不能是编译期 const。
    private val albumDirName: String =
        if (activity.packageName.endsWith(".dev")) "Kabegame-dev" else "Kabegame"
    private val picturesRelativePath: String = "Pictures/$albumDirName/"
    private val videoRelativePath: String = "Movies/$albumDirName/"

    private var pendingInvoke: Invoke? = null
    private var pendingImagesInvoke: Invoke? = null
    private var pendingVideosInvoke: Invoke? = null
    private var pendingKgpgInvoke: Invoke? = null
    private var pendingDeleteInvoke: Invoke? = null
    private var pendingDeleteDeleted: Int = 0
    private var pendingDeleteSkipped: Int = 0
    private var pendingDeleteConsentUris: List<Uri> = emptyList()
    private val localHttpServer by lazy { LocalHttpServer(activity.applicationContext) }

    /**
     * 当前的主界面：插件构造时拿到的 activity 在主界面重建（或主界面结束后再起来）之后就是旧实例，
     * 要活的主界面的地方一律取 Tauri 的当前 Activity（主界面每次 onCreate 都把自己设成它）。
     */
    private fun currentActivity(): Activity = PluginManager.activity ?: activity

    /** Launcher 由 Activity 在 onCreate 前注册并通过 PickerLauncherHost 提供，避免 RESUMED 后 register 崩溃 */
    private val launcherHost: PickerLauncherHost?
        get() = currentActivity() as? PickerLauncherHost

    @InvokeArg
    class GetHttpServerBaseArgs { var pluginFileUpstreamPort: Int = 0 }

    @Command
    fun getHttpServerBase(invoke: Invoke) {
        try {
            val result = JSObject()
            result.put("baseUrl", localHttpServer.start(invoke.parseArgs(GetHttpServerBaseArgs::class.java).pluginFileUpstreamPort))
            invoke.resolve(result)
        } catch (e: Exception) {
            Log.e(TAG, "getHttpServerBase failed", e)
            invoke.reject("启动本地 HTTP 服务失败: ${e.message}", e)
        }
    }

    /** 打开文件选择器选择 .kgpg 文件，将 content:// URI 复制到应用私有目录后返回可读路径 */
    @Command
    fun pickKgpgFile(invoke: Invoke) {
        pendingKgpgInvoke = invoke
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
            putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("application/octet-stream", "application/x-kabegame-kgpg"))
        }
        val host = launcherHost
        if (host != null) {
            host.launchPickKgpgFile(intent) { result -> handleKgpgFileResult(result) }
        } else {
            invoke.reject("Activity 未实现 PickerLauncherHost")
            pendingKgpgInvoke = null
        }
    }

    private fun handleKgpgFileResult(result: ActivityResult) {
        val invoke = pendingKgpgInvoke ?: return
        pendingKgpgInvoke = null
        if (result.resultCode != Activity.RESULT_OK || result.data?.data == null) {
            invoke.reject("用户取消了选择")
            return
        }
        val uri: Uri = result.data!!.data!!
        val path = when (uri.scheme) {
            "file" -> uri.path
            "content" -> copyContentUriToPrivateStorage(uri)
            else -> null
        }
        if (path != null && path.endsWith(".kgpg", ignoreCase = true)) {
            val obj = JSObject()
            obj.put("path", path)
            invoke.resolve(obj)
        } else {
            invoke.reject("未选择有效的 .kgpg 文件")
        }
    }

    @InvokeArg
    class CopyImageToPicturesArgs {
        var sourcePath: String = ""
        var mimeType: String = ""
        var displayName: String = ""
    }

    @Command
    fun copyImageToPictures(invoke: Invoke) {
        val args = invoke.parseArgs(CopyImageToPicturesArgs::class.java)
        val sourcePath = args.sourcePath
        val mimeType = args.mimeType
        val displayName = args.displayName
        if (sourcePath.isBlank()) {
            invoke.reject("sourcePath 不能为空")
            return
        }
        if (displayName.isBlank()) {
            invoke.reject("displayName 不能为空")
            return
        }
        try {
            val sourceFile = File(sourcePath)
            if (!sourceFile.exists() || !sourceFile.isFile) {
                invoke.reject("源文件不存在: $sourcePath")
                return
            }
            val contentUri = copyFileToPictures(sourceFile, mimeType, displayName)
            val result = JSObject()
            result.put("contentUri", contentUri)
            invoke.resolve(result)
        } catch (e: Exception) {
            Log.e(TAG, "copyImageToPictures failed", e)
            invoke.reject("复制到 Pictures 失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class DeleteMediaUrisArgs {
        var uris: List<String> = emptyList()
    }

    @Command
    fun deleteMediaUris(invoke: Invoke) {
        if (pendingDeleteInvoke != null) {
            invoke.reject("已有媒体删除授权正在进行中")
            return
        }
        val args = invoke.parseArgs(DeleteMediaUrisArgs::class.java)
        if (args.uris.isEmpty()) {
            val result = JSObject()
            result.put("deleted", 0)
            result.put("skipped", 0)
            invoke.resolve(result)
            return
        }

        pendingDeleteInvoke = invoke
        CoroutineScope(Dispatchers.IO).launch {
            val resolver = activity.contentResolver
            val needConsent = mutableListOf<Uri>()
            var deleted = 0
            var skipped = 0

            for (uriString in args.uris) {
                val uri = try {
                    Uri.parse(uriString)
                } catch (e: Exception) {
                    skipped += 1
                    Log.e(TAG, "删除媒体失败，URI 无效: $uriString", e)
                    continue
                }
                if (uri.scheme != "content") {
                    skipped += 1
                    Log.e(TAG, "删除媒体失败，仅支持 content:// URI: $uriString")
                    continue
                }

                try {
                    if (resolver.delete(uri, null, null) > 0) {
                        deleted += 1
                    } else {
                        skipped += 1
                        Log.w(TAG, "MediaStore 未删除任何条目，保留源文件: $uriString")
                    }
                } catch (e: SecurityException) {
                    // RecoverableSecurityException 继承自 SecurityException，同样进入一次性授权批次。
                    needConsent.add(uri)
                    Log.i(TAG, "MediaStore 直删需要用户授权: $uriString", e)
                } catch (e: Exception) {
                    skipped += 1
                    Log.e(TAG, "MediaStore 直删失败，保留源文件: $uriString", e)
                }
            }

            withContext(Dispatchers.Main) {
                if (needConsent.isEmpty()) {
                    resolveDeleteMediaUris(deleted, skipped)
                    return@withContext
                }

                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                    needConsent.forEach {
                        Log.w(TAG, "Android 11 以下无批量删除授权 API，保留源文件: $it")
                    }
                    resolveDeleteMediaUris(deleted, skipped + needConsent.size)
                    return@withContext
                }

                val host = launcherHost
                if (host == null) {
                    needConsent.forEach {
                        Log.e(TAG, "Activity 未实现 PickerLauncherHost，保留源文件: $it")
                    }
                    resolveDeleteMediaUris(deleted, skipped + needConsent.size)
                    return@withContext
                }

                val sender = try {
                    MediaStore.createDeleteRequest(resolver, needConsent).intentSender
                } catch (e: Exception) {
                    needConsent.forEach {
                        Log.e(TAG, "创建 MediaStore 批量删除请求失败，保留源文件: $it", e)
                    }
                    resolveDeleteMediaUris(deleted, skipped + needConsent.size)
                    return@withContext
                }

                pendingDeleteDeleted = deleted
                pendingDeleteSkipped = skipped
                pendingDeleteConsentUris = needConsent.toList()
                try {
                    host.launchDeleteRequest(sender) { result -> handleDeleteRequestResult(result) }
                } catch (e: Exception) {
                    needConsent.forEach {
                        Log.e(TAG, "启动 MediaStore 批量删除授权失败，保留源文件: $it", e)
                    }
                    resolveDeleteMediaUris(deleted, skipped + needConsent.size)
                }
            }
        }
    }

    private fun handleDeleteRequestResult(result: ActivityResult) {
        val consentCount = pendingDeleteConsentUris.size
        if (result.resultCode == Activity.RESULT_OK) {
            resolveDeleteMediaUris(
                pendingDeleteDeleted + consentCount,
                pendingDeleteSkipped,
            )
        } else {
            pendingDeleteConsentUris.forEach {
                Log.w(TAG, "用户拒绝 MediaStore 批量删除授权，保留源文件: $it")
            }
            resolveDeleteMediaUris(
                pendingDeleteDeleted,
                pendingDeleteSkipped + consentCount,
            )
        }
    }

    private fun resolveDeleteMediaUris(deleted: Int, skipped: Int) {
        val invoke = pendingDeleteInvoke ?: return
        pendingDeleteInvoke = null
        pendingDeleteDeleted = 0
        pendingDeleteSkipped = 0
        pendingDeleteConsentUris = emptyList()
        val result = JSObject()
        result.put("deleted", deleted)
        result.put("skipped", skipped)
        invoke.resolve(result)
    }

    @InvokeArg
    class CopyExtractedImagesToPicturesArgs {
        var sourceDir: String = ""
    }

    @Command
    fun copyExtractedImagesToPictures(invoke: Invoke) {
        val args = invoke.parseArgs(CopyExtractedImagesToPicturesArgs::class.java)
        val sourceDir = args.sourceDir
        if (sourceDir.isBlank()) {
            invoke.reject("sourceDir 不能为空")
            return
        }
        CoroutineScope(Dispatchers.IO).launch {
            try {
                val dir = File(sourceDir)
                if (!dir.exists() || !dir.isDirectory) {
                    withContext(Dispatchers.Main) { invoke.reject("sourceDir 不是有效目录: $sourceDir") }
                    return@launch
                }
                val entries = JSONArray()
                dir.walkTopDown()
                    .filter { it.isFile }
                    .forEach { file ->
                        val mime = guessMimeTypeFromFile(file)
                        val uri = copyFileToPictures(file, mime, file.name)
                        val obj = JSONObject()
                        obj.put("contentUri", uri)
                        obj.put("displayName", file.name)
                        entries.put(obj)
                    }
                val result = JSObject()
                result.put("entries", entries)
                withContext(Dispatchers.Main) { invoke.resolve(result) }
            } catch (e: Exception) {
                Log.e(TAG, "copyExtractedImagesToPictures failed", e)
                withContext(Dispatchers.Main) { invoke.reject("批量复制到 Pictures 失败: ${e.message}", e) }
            }
        }
    }

    @InvokeArg
    class ListContentChildrenArgs {
        var uri: String = ""
    }

    /**
     * 列出 content:// URI 下一层的直接子项（不递归、不过滤）。
     * 返回 [{ uri, name, isDirectory }, ...]，由 Rust 端做递归与过滤。
     *
     * DocumentFile.listFiles() 在条目多时可能长时间阻塞，必须在后台线程执行，避免主线程 ANR。
     */
    @Command
    fun listContentChildren(invoke: Invoke) {
        val args = invoke.parseArgs(ListContentChildrenArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        val treeUri = Uri.parse(uriStr)
        if (treeUri.scheme != "content") {
            invoke.reject("仅支持 content:// URI")
            return
        }
        val isTreeUri = uriStr.contains("/tree/")
        CoroutineScope(Dispatchers.IO).launch {
            try {
                val doc = if (isTreeUri) {
                    DocumentFile.fromTreeUri(activity, treeUri)
                } else {
                    DocumentFile.fromSingleUri(activity, treeUri)
                } ?: run {
                    withContext(Dispatchers.Main) { invoke.reject("无法解析 content URI") }
                    return@launch
                }
                val arr = JSONArray()
                if (!isTreeUri && !doc.isDirectory) {
                    val name = doc.name ?: ""
                    val obj = JSONObject()
                    obj.put("uri", treeUri.toString())
                    obj.put("name", name)
                    obj.put("isDirectory", false)
                    arr.put(obj)
                } else {
                    val files = doc.listFiles() ?: emptyArray()
                    for (file in files) {
                        val obj = JSONObject()
                        obj.put("uri", file.uri.toString())
                        obj.put("name", file.name ?: "")
                        obj.put("isDirectory", file.isDirectory)
                        arr.put(obj)
                    }
                }
                val result = JSObject()
                result.put("entries", arr)
                withContext(Dispatchers.Main) { invoke.resolve(result) }
            } catch (e: Exception) {
                Log.e(TAG, "listContentChildren failed", e)
                withContext(Dispatchers.Main) {
                    invoke.reject("列出 content URI 子项失败: ${e.message}", e)
                }
            }
        }
    }

    @InvokeArg
    class ReadContentUriArgs {
        var uri: String = ""
    }

    /**
     * 将 content:// 文件复制到应用私有目录并返回可读路径。
     */
    @Command
    fun readContentUri(invoke: Invoke) {
        val args = invoke.parseArgs(ReadContentUriArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            if (uri.scheme != "content") {
                invoke.reject("仅支持 content:// URI")
                return
            }
            val path = copyContentUriToPrivateStorage(uri)
                ?: run {
                    invoke.reject("复制 content URI 到本地失败")
                    return
                }
            val result = JSObject()
            result.put("path", path)
            invoke.resolve(result)
        } catch (e: Exception) {
            Log.e("PickerPlugin", "readContentUri failed", e)
            invoke.reject("读取 content URI 失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class IsDirectoryArgs {
        var uri: String = ""
    }

    @Command
    fun isDirectory(invoke: Invoke) {
        val args = invoke.parseArgs(IsDirectoryArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        val uri = Uri.parse(uriStr)
        if (uri.scheme != "content") {
            invoke.reject("仅支持 content:// URI")
            return
        }
        val isTreeUri = uriStr.contains("/tree/")
        CoroutineScope(Dispatchers.IO).launch {
            try {
                val doc = if (isTreeUri) {
                    DocumentFile.fromTreeUri(activity, uri)
                } else {
                    DocumentFile.fromSingleUri(activity, uri)
                } ?: run {
                    withContext(Dispatchers.Main) { invoke.reject("无法解析 content URI") }
                    return@launch
                }
                val isDir = doc.isDirectory
                val result = JSObject()
                result.put("isDirectory", isDir)
                withContext(Dispatchers.Main) { invoke.resolve(result) }
            } catch (e: Exception) {
                Log.e(TAG, "isDirectory failed", e)
                withContext(Dispatchers.Main) {
                    invoke.reject("判断目录失败: ${e.message}", e)
                }
            }
        }
    }

    @InvokeArg
    class GetMimeTypeArgs {
        var uri: String = ""
    }

    @Command
    fun getMimeType(invoke: Invoke) {
        val args = invoke.parseArgs(GetMimeTypeArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            if (uri.scheme != "content") {
                invoke.reject("仅支持 content:// URI")
                return
            }
            val mimeType = activity.contentResolver.getType(uri)
            val result = JSObject()
            result.put("mimeType", mimeType)
            invoke.resolve(result)
        } catch (e: Exception) {
            Log.e("PickerPlugin", "getMimeType failed", e)
            invoke.reject("获取 MIME 类型失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class GetImageDimensionsArgs {
        var uri: String = ""
    }

    @Command
    fun getImageDimensions(invoke: Invoke) {
        val args = invoke.parseArgs(GetImageDimensionsArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            if (uri.scheme != "content") {
                invoke.reject("仅支持 content:// URI")
                return
            }
            
            var width: Int? = null
            var height: Int? = null

            // Photo Picker 的 content URI 不支持查询 WIDTH/HEIGHT 列，会抛 Unexpected picker URI projection，直接走 BitmapFactory
            val isPhotoPickerUri = uri.authority?.contains("photopicker") == true

            // 优先尝试从 MediaStore 获取（仅非 Photo Picker URI）
            if (!isPhotoPickerUri && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val projection = arrayOf(
                    MediaStore.Images.Media.WIDTH,
                    MediaStore.Images.Media.HEIGHT
                )
                try {
                    activity.contentResolver.query(uri, projection, null, null, null)?.use { cursor ->
                        if (cursor.moveToFirst()) {
                            val widthIndex = cursor.getColumnIndex(MediaStore.Images.Media.WIDTH)
                            val heightIndex = cursor.getColumnIndex(MediaStore.Images.Media.HEIGHT)
                            if (widthIndex >= 0 && heightIndex >= 0) {
                                width = cursor.getInt(widthIndex)
                                height = cursor.getInt(heightIndex)
                                // MediaStore 可能返回 0，需要回退到 BitmapFactory
                                if (width == 0 || height == 0) {
                                    width = null
                                    height = null
                                }
                            }
                        }
                    }
                } catch (_: Exception) {
                    // 部分 content provider 不支持该 projection，忽略后走 BitmapFactory
                }
            }

            // 如果 MediaStore 没有结果，使用 BitmapFactory
            if (width == null || height == null) {
                try {
                    activity.contentResolver.openInputStream(uri)?.use { inputStream ->
                        val options = android.graphics.BitmapFactory.Options().apply {
                            inJustDecodeBounds = true
                        }
                        android.graphics.BitmapFactory.decodeStream(inputStream, null, options)
                        width = options.outWidth
                        height = options.outHeight
                    }
                } catch (e: Exception) {
                    Log.e("PickerPlugin", "BitmapFactory decode failed", e)
                }
            }
            
            if (width == null || height == null || width == 0 || height == 0) {
                invoke.reject("无法获取图片尺寸")
                return
            }
            
            val result = JSObject()
            result.put("width", width!!)
            result.put("height", height!!)
            invoke.resolve(result)
        } catch (e: Exception) {
            Log.e("PickerPlugin", "getImageDimensions failed", e)
            invoke.reject("获取图片尺寸失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class GetVideoDimensionsArgs {
        var uri: String = ""
    }

    @Command
    fun getVideoDimensions(invoke: Invoke) {
        val args = invoke.parseArgs(GetVideoDimensionsArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            if (uri.scheme != "content") {
                invoke.reject("仅支持 content:// URI")
                return
            }
            val retriever = MediaMetadataRetriever()
            try {
                activity.contentResolver.openFileDescriptor(uri, "r")?.use { pfd ->
                    retriever.setDataSource(pfd.fileDescriptor)
                } ?: throw IllegalStateException("openFileDescriptor returned null")
                val width = retriever
                    .extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)
                    ?.toIntOrNull()
                    ?: 0
                val height = retriever
                    .extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)
                    ?.toIntOrNull()
                    ?: 0
                val rotation = retriever
                    .extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)
                    ?.toIntOrNull()
                    ?: 0
                val outWidth: Int
                val outHeight: Int
                if (rotation == 90 || rotation == 270) {
                    outWidth = height
                    outHeight = width
                } else {
                    outWidth = width
                    outHeight = height
                }
                if (outWidth <= 0 || outHeight <= 0) {
                    invoke.reject("无法获取视频尺寸")
                    return
                }
                val result = JSObject()
                result.put("width", outWidth)
                result.put("height", outHeight)
                invoke.resolve(result)
            } finally {
                retriever.release()
            }
        } catch (e: Exception) {
            Log.e("PickerPlugin", "getVideoDimensions failed", e)
            invoke.reject("获取视频尺寸失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class GetContentSizeArgs {
        var uri: String = ""
    }

    @Command
    fun getContentSize(invoke: Invoke) {
        val args = invoke.parseArgs(GetContentSizeArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            if (uri.scheme != "content") {
                invoke.reject("仅支持 content:// URI")
                return
            }
            var size: Long = -1L
            activity.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val idx = cursor.getColumnIndex(OpenableColumns.SIZE)
                    if (idx >= 0 && !cursor.isNull(idx)) {
                        size = cursor.getLong(idx)
                    }
                }
            }
            if (size < 0L) {
                activity.contentResolver.openAssetFileDescriptor(uri, "r")?.use { afd ->
                    val len = afd.length
                    if (len >= 0L) {
                        size = len
                    }
                }
            }
            if (size < 0L) {
                invoke.reject("无法获取文件大小")
                return
            }
            val result = JSObject()
            result.put("size", size)
            invoke.resolve(result)
        } catch (e: Exception) {
            Log.e("PickerPlugin", "getContentSize failed", e)
            invoke.reject("获取文件大小失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class OpenFdArgs {
        var uri: String = ""
    }

    /**
     * 打开 content:// URI 并 detach 出原始文件描述符返回给 Rust。
     * Rust 侧用 /proc/self/fd/N 交给 FFmpeg(rsmpeg)读取视频，取代慢速的 Kotlin 帧提取/编码。
     * detachFd() 后 fd 所有权转移到 native，由调用方负责关闭。
     */
    @Command
    fun openFd(invoke: Invoke) {
        val args = invoke.parseArgs(OpenFdArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            if (uri.scheme != "content") {
                invoke.reject("仅支持 content:// URI")
                return
            }
            val pfd = activity.contentResolver.openFileDescriptor(uri, "r")
                ?: run {
                    invoke.reject("无法打开 URI: $uriStr")
                    return
                }
            val fd = pfd.detachFd()
            val result = JSObject()
            result.put("fd", fd)
            invoke.resolve(result)
        } catch (e: Exception) {
            Log.e("PickerPlugin", "openFd failed", e)
            invoke.reject("打开文件描述符失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class ReadContentHeadsArgs {
        var uris: List<String> = emptyList()
        var length: Int = 0
    }

    /**
     * 逐个打开一批 content:// URI，返回各自开头最多 `length` 字节（base64），与 `uris` 同序。
     * 打不开或读不出的（已删除、没有权限等）为 null；`length` 为 0 时只看能不能打开。
     */
    @Command
    fun readContentHeads(invoke: Invoke) {
        val args = invoke.parseArgs(ReadContentHeadsArgs::class.java)
        resolveOnIo(invoke, "检查 content URI 失败") {
            val heads = JSONArray()
            for (uri in args.uris) {
                heads.put(readContentHead(Uri.parse(uri), args.length) ?: JSONObject.NULL)
            }
            JSObject().apply { put("heads", heads) }
        }
    }

    private fun readContentHead(uri: Uri, length: Int): String? {
        val stream = try {
            activity.contentResolver.openInputStream(uri)
        } catch (e: Exception) {
            Log.d(TAG, "content URI 打不开: $uri — ${e.message}")
            return null
        }
        // 返回 null 是提供方刚崩溃（见 ContentResolver.openInputStream），不代表文件没了：整批报错，不能当成失效。
        checkNotNull(stream) { "内容提供方暂时不可用: $uri" }
        return try {
            stream.use {
                val buffer = ByteArray(length)
                var read = 0
                while (read < length) {
                    val count = it.read(buffer, read, length - read)
                    if (count < 0) break
                    read += count
                }
                Base64.encodeToString(buffer, 0, read, Base64.NO_WRAP)
            }
        } catch (e: IOException) {
            Log.d(TAG, "content URI 读不出: $uri — ${e.message}")
            null
        }
    }

    /** 最长边缩到 `maxDim` 以内，不放大；缩过的话回收原图。 */
    private fun scaleDown(source: android.graphics.Bitmap, maxDim: Int): android.graphics.Bitmap {
        val longest = maxOf(source.width, source.height)
        if (longest <= maxDim) return source
        val scaled = android.graphics.Bitmap.createScaledBitmap(
            source,
            maxOf(1, source.width * maxDim / longest),
            maxOf(1, source.height * maxDim / longest),
            true,
        )
        source.recycle()
        return scaled
    }

    /**
     * 命令在主线程被调用；读写文件、解码的放到 IO 线程，免得整理逐张处理时卡住界面。
     * 没有返回值的命令让 `block` 返回 null：Rust 侧按 `()` 解析，收到 `{}` 会当成失败。
     */
    private fun resolveOnIo(invoke: Invoke, failure: String, block: () -> JSObject?) {
        CoroutineScope(Dispatchers.IO).launch {
            try {
                val result = block()
                withContext(Dispatchers.Main) {
                    if (result == null) invoke.resolve() else invoke.resolve(result)
                }
            } catch (e: Exception) {
                Log.e(TAG, failure, e)
                withContext(Dispatchers.Main) { invoke.reject("$failure: ${e.message}", e) }
            }
        }
    }

    @InvokeArg
    class ReadFileBytesArgs {
        var uri: String = ""
    }

    @Command
    fun readFileBytes(invoke: Invoke) {
        val args = invoke.parseArgs(ReadFileBytesArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        val uri = Uri.parse(uriStr)
        if (uri.scheme != "content") {
            invoke.reject("仅支持 content:// URI")
            return
        }
        resolveOnIo(invoke, "读取 content URI 失败") {
            val bytes = activity.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                ?: throw IOException("无法打开 URI: $uriStr")
            JSObject().apply {
                put("data", Base64.encodeToString(bytes, Base64.NO_WRAP))
                put("size", bytes.size.toLong())
            }
        }
    }

    @InvokeArg
    class OpenImageArgs {
        var uri: String = ""
    }

    @InvokeArg
    class OpenVideoArgs {
        var uri: String = ""
    }

    /**
     * 使用系统默认视频播放器打开指定 content:// 或 file URI 的视频。
     */
    @Command
    fun openVideo(invoke: Invoke) {
        val args = invoke.parseArgs(OpenVideoArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, "video/*")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            currentActivity().startActivity(intent)
            invoke.resolve()
        } catch (e: android.content.ActivityNotFoundException) {
            invoke.reject("没有可打开视频的应用")
        } catch (e: Exception) {
            Log.e("PickerPlugin", "openVideo failed", e)
            invoke.reject("打开视频失败: ${e.message}", e)
        }
    }

    /**
     * 使用系统默认图片查看器打开指定 content:// 或 file URI 的图片。
     */
    @Command
    fun openImage(invoke: Invoke) {
        val args = invoke.parseArgs(OpenImageArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, "image/*")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            currentActivity().startActivity(intent)
            invoke.resolve()
        } catch (e: android.content.ActivityNotFoundException) {
            invoke.reject("没有可打开图片的应用")
        } catch (e: Exception) {
            Log.e("PickerPlugin", "openImage failed", e)
            invoke.reject("打开图片失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class TakePersistablePermissionArgs {
        var uri: String = ""
    }

    @Command
    fun takePersistablePermission(invoke: Invoke) {
        val args = invoke.parseArgs(TakePersistablePermissionArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            if (uri.scheme != "content") {
                invoke.reject("仅支持 content:// URI")
                return
            }
            try {
                activity.contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION
                )
            } catch (e: SecurityException) {
                // 不支持持久授权（如单文档 URI），静默忽略
            }
            invoke.resolve()
        } catch (e: Exception) {
            Log.e("PickerPlugin", "takePersistablePermission failed", e)
            invoke.reject("请求持久权限失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class GetDisplayNameArgs {
        var uri: String = ""
    }

    @Command
    fun getDisplayName(invoke: Invoke) {
        val args = invoke.parseArgs(GetDisplayNameArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            val contentResolver = activity.applicationContext.contentResolver
            var fileName: String? = null

            contentResolver.query(uri, null, null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val displayNameIndex = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (displayNameIndex != -1) {
                        fileName = cursor.getString(displayNameIndex)
                    }
                }
            }

            if (fileName == null) {
                fileName = uri.lastPathSegment
            }

            if (fileName == null) {
                val mimeType = contentResolver.getType(uri)
                val extension = MimeTypeMap.getSingleton().getExtensionFromMimeType(mimeType) ?: "bin"
                fileName = "content_${System.currentTimeMillis()}.$extension"
            }

            fileName = File(fileName!!).name

            val result = JSObject()
            result.put("name", fileName)
            invoke.resolve(result)
        } catch (e: Exception) {
            Log.e("PickerPlugin", "getDisplayName failed", e)
            invoke.reject("获取文件名失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class ComputeHashArgs {
        var uri: String = ""
    }

    @Command
    fun computeHash(invoke: Invoke) {
        val args = invoke.parseArgs(ComputeHashArgs::class.java)
        val uriStr = args.uri
        if (uriStr.isBlank()) {
            invoke.reject("uri 不能为空")
            return
        }
        try {
            val uri = Uri.parse(uriStr)
            val digest = java.security.MessageDigest.getInstance("SHA-256")
            activity.contentResolver.openInputStream(uri)?.use { inputStream ->
                val buffer = ByteArray(65536)
                var n: Int
                while (inputStream.read(buffer).also { n = it } != -1) {
                    digest.update(buffer, 0, n)
                }
            } ?: run {
                invoke.reject("无法打开 URI: $uriStr")
                return
            }
            val hash = digest.digest().joinToString("") { "%02x".format(it) }
            val result = JSObject()
            result.put("hash", hash)
            invoke.resolve(result)
        } catch (e: Exception) {
            Log.e("PickerPlugin", "computeHash failed", e)
            invoke.reject("哈希计算失败: ${e.message}", e)
        }
    }

    @InvokeArg
    class GetImageThumbnailArgs {
        var uri: String = ""
        var outputPath: String = ""
    }

    @Command
    fun getImageThumbnail(invoke: Invoke) {
        val args = invoke.parseArgs(GetImageThumbnailArgs::class.java)
        val uriStr = args.uri
        val outputPath = args.outputPath
        if (uriStr.isBlank() || outputPath.isBlank()) {
            invoke.reject("uri/outputPath 不能为空")
            return
        }
        resolveOnIo(invoke, "获取图片缩略图失败") {
            val uri = Uri.parse(uriStr)
            val decoded = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                activity.contentResolver.loadThumbnail(uri, android.util.Size(512, 512), null)
            } else {
                val opts = android.graphics.BitmapFactory.Options().apply {
                    inJustDecodeBounds = true
                }
                activity.contentResolver.openInputStream(uri)?.use {
                    android.graphics.BitmapFactory.decodeStream(it, null, opts)
                }
                val scale = maxOf(opts.outWidth, opts.outHeight) / 512
                val finalOpts = android.graphics.BitmapFactory.Options().apply {
                    inSampleSize = maxOf(1, scale)
                }
                activity.contentResolver.openInputStream(uri)?.use {
                    android.graphics.BitmapFactory.decodeStream(it, null, finalOpts)
                } ?: throw IOException("无法打开 URI: $uriStr")
            }
            // loadThumbnail 的尺寸只是参考（实测要 512 给了 800×600），采样解码也只能缩到大约：
            // 超过 Rust 的 IMAGE_THUMBNAIL_MAX_DIM 会被整理当成不合格，每次都重做。
            val bitmap = scaleDown(decoded, 512)
            val outputFile = File(outputPath)
            outputFile.parentFile?.mkdirs()
            outputFile.outputStream().use { out ->
                bitmap.compress(android.graphics.Bitmap.CompressFormat.JPEG, 85, out)
            }
            bitmap.recycle()
            null
        }
    }

    @Command
    fun pickImages(invoke: Invoke) {
        pendingImagesInvoke = invoke
        val host = launcherHost
        if (host != null) {
            host.launchPickImages { uris -> handleImagesSelection(uris) }
        } else {
            invoke.reject("Activity 未实现 PickerLauncherHost")
            pendingImagesInvoke = null
        }
    }

    private fun handleImagesSelection(uris: List<Uri>) {
        val invoke = pendingImagesInvoke ?: return
        pendingImagesInvoke = null
        try {
            val arr = JSONArray()
            for (u in uris) {
                arr.put(u.toString())
            }
            val result = JSObject()
            result.put("uris", arr)
            invoke.resolve(result)
        } catch (e: Exception) {
            invoke.reject("处理图片选择失败: ${e.message}", e)
        }
    }

    @Command
    fun pickVideos(invoke: Invoke) {
        pendingVideosInvoke = invoke
        val host = launcherHost
        if (host != null) {
            host.launchPickVideos { uris -> handleVideosSelection(uris) }
        } else {
            invoke.reject("Activity 未实现 PickerLauncherHost")
            pendingVideosInvoke = null
        }
    }

    private fun handleVideosSelection(uris: List<Uri>) {
        val invoke = pendingVideosInvoke ?: return
        pendingVideosInvoke = null
        try {
            val arr = JSONArray()
            for (u in uris) {
                arr.put(u.toString())
            }
            val result = JSObject()
            result.put("uris", arr)
            invoke.resolve(result)
        } catch (e: Exception) {
            invoke.reject("处理视频选择失败: ${e.message}", e)
        }
    }

    @Command
    fun pickFolder(invoke: Invoke) {
        pendingInvoke = invoke
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
            addCategory(Intent.CATEGORY_DEFAULT)
            flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or
                Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
        }
        val host = launcherHost
        if (host != null) {
            host.launchFolderPicker(intent) { result -> handleFolderSelection(result) }
        } else {
            invoke.reject("Activity 未实现 PickerLauncherHost")
            pendingInvoke = null
        }
    }

    private fun handleFolderSelection(result: ActivityResult) {
        val invoke = pendingInvoke ?: return
        pendingInvoke = null

        if (result.resultCode != Activity.RESULT_OK || result.data == null) {
            invoke.reject("用户取消了文件夹选择")
            return
        }

        val treeUri: Uri? = result.data?.data
        if (treeUri == null) {
            invoke.reject("未选择文件夹")
            return
        }

        try {
            val contentResolver = activity.contentResolver
            val takeFlags = Intent.FLAG_GRANT_READ_URI_PERMISSION or
                Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            contentResolver.takePersistableUriPermission(treeUri, takeFlags)

            val path = getPathFromUri(treeUri)

            val resultObj = JSObject()
            resultObj.put("uri", treeUri.toString())
            if (path != null) {
                resultObj.put("path", path)
            }

            invoke.resolve(resultObj)
        } catch (e: Exception) {
            invoke.reject("处理文件夹选择失败: ${e.message}", e)
        }
    }

    private fun getPathFromUri(uri: Uri): String? {
        return try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.KITKAT) {
                val docId = DocumentsContract.getTreeDocumentId(uri)
                if (docId.startsWith("primary:")) {
                    val path = docId.substringAfter("primary:")
                    "/storage/emulated/0/$path"
                } else if (docId.contains(":")) {
                    val parts = docId.split(":")
                    if (parts.size >= 2) {
                        val storageId = parts[0]
                        val path = parts[1]
                        "/storage/$storageId/$path"
                    } else {
                        null
                    }
                } else {
                    null
                }
            } else {
                null
            }
        } catch (e: Exception) {
            null
        }
    }

    private fun copyContentUriToPrivateStorage(uri: Uri): String? {
        try {
            val contentResolver = activity.applicationContext.contentResolver
            var fileName: String? = null

            contentResolver.query(uri, null, null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val displayNameIndex = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (displayNameIndex != -1) {
                        fileName = cursor.getString(displayNameIndex)
                    }
                }
            }

            if (fileName == null) {
                fileName = uri.lastPathSegment
            }

            if (fileName == null) {
                val mimeType = contentResolver.getType(uri)
                val extension = MimeTypeMap.getSingleton().getExtensionFromMimeType(mimeType) ?: "bin"
                fileName = "content_${System.currentTimeMillis()}.$extension"
            }

            fileName = File(fileName!!).name

            val destFile = File(activity.applicationContext.cacheDir, fileName)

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
            Log.e(TAG, "copyContentUriToPrivateStorage failed", e)
            return null
        }
    }

    private fun copyFileToPictures(sourceFile: File, mimeTypeHint: String, displayNameHint: String): String {
        val safeName = sanitizeDisplayName(displayNameHint)
        val resolvedMime = normalizeMimeType(mimeTypeHint, safeName)
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            copyFileToPicturesMediaStore(sourceFile, safeName, resolvedMime)
        } else {
            copyFileToPicturesLegacy(sourceFile, safeName, resolvedMime)
        }
    }

    private fun copyFileToPicturesMediaStore(sourceFile: File, displayName: String, mimeType: String): String {
        val isVideo = mimeType.startsWith("video/")
        if (isVideo) {
            return copyFileToPicturesMediaStoreVideo(sourceFile, displayName, mimeType)
        }
        val resolver = activity.contentResolver
        var candidate = displayName
        var index = 1
        while (mediaStoreNameExists(candidate, forVideo = false)) {
            candidate = appendIndex(displayName, index)
            index += 1
        }

        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, candidate)
            put(MediaStore.Images.Media.MIME_TYPE, mimeType)
            put(MediaStore.Images.Media.RELATIVE_PATH, picturesRelativePath)
            put(MediaStore.Images.Media.IS_PENDING, 1)
        }

        val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
            ?: throw IOException("MediaStore insert 返回空")
        try {
            resolver.openOutputStream(uri)?.use { output ->
                FileInputStream(sourceFile).use { input ->
                    input.copyTo(output)
                }
            } ?: throw IOException("无法打开 MediaStore 输出流")

            val completeValues = ContentValues().apply {
                put(MediaStore.Images.Media.IS_PENDING, 0)
            }
            resolver.update(uri, completeValues, null, null)
            return uri.toString()
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            throw e
        }
    }

    /** 视频写入 MediaStore.Video，避免插入 Images 集合导致 MIME 校验失败 */
    private fun copyFileToPicturesMediaStoreVideo(sourceFile: File, displayName: String, mimeType: String): String {
        val resolver = activity.contentResolver
        var candidate = displayName
        var index = 1
        while (mediaStoreNameExists(candidate, forVideo = true)) {
            candidate = appendIndex(displayName, index)
            index += 1
        }

        val values = ContentValues().apply {
            put(MediaStore.Video.Media.DISPLAY_NAME, candidate)
            put(MediaStore.Video.Media.MIME_TYPE, mimeType)
            put(MediaStore.Video.Media.RELATIVE_PATH, videoRelativePath)
            put(MediaStore.Video.Media.IS_PENDING, 1)
        }

        val uri = resolver.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, values)
            ?: throw IOException("MediaStore video insert 返回空")
        try {
            resolver.openOutputStream(uri)?.use { output ->
                FileInputStream(sourceFile).use { input ->
                    input.copyTo(output)
                }
            } ?: throw IOException("无法打开 MediaStore 输出流")

            val completeValues = ContentValues().apply {
                put(MediaStore.Video.Media.IS_PENDING, 0)
            }
            resolver.update(uri, completeValues, null, null)
            return uri.toString()
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            throw e
        }
    }

    private fun copyFileToPicturesLegacy(sourceFile: File, displayName: String, mimeType: String): String {
        if (
            ContextCompat.checkSelfPermission(activity, Manifest.permission.WRITE_EXTERNAL_STORAGE) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            throw SecurityException("缺少 WRITE_EXTERNAL_STORAGE 权限（Android < 10）")
        }
        val picturesDir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES)
        val targetDir = File(picturesDir, albumDirName)
        if (!targetDir.exists()) {
            targetDir.mkdirs()
        }
        if (!targetDir.isDirectory) {
            throw IOException("无法创建目标目录: ${targetDir.absolutePath}")
        }
        var candidate = File(targetDir, displayName)
        var index = 1
        while (candidate.exists()) {
            candidate = File(targetDir, appendIndex(displayName, index))
            index += 1
        }
        FileInputStream(sourceFile).use { input ->
            FileOutputStream(candidate).use { output ->
                input.copyTo(output)
            }
        }

        var scannedUri: Uri? = null
        val latch = CountDownLatch(1)
        MediaScannerConnection.scanFile(
            activity,
            arrayOf(candidate.absolutePath),
            arrayOf(mimeType),
        ) { _, uri ->
            scannedUri = uri
            latch.countDown()
        }
        latch.await(3, TimeUnit.SECONDS)
        return scannedUri?.toString() ?: Uri.fromFile(candidate).toString()
    }

    private fun mediaStoreNameExists(displayName: String, forVideo: Boolean = false): Boolean {
        if (forVideo) {
            val projection = arrayOf(MediaStore.Video.Media._ID)
            val selection = "${MediaStore.Video.Media.RELATIVE_PATH}=? AND ${MediaStore.Video.Media.DISPLAY_NAME}=?"
            activity.contentResolver.query(
                MediaStore.Video.Media.EXTERNAL_CONTENT_URI,
                projection,
                selection,
                arrayOf(videoRelativePath, displayName),
                null,
            )?.use { cursor ->
                return cursor.moveToFirst()
            }
            return false
        }
        val projection = arrayOf(MediaStore.Images.Media._ID)
        val selection = "${MediaStore.Images.Media.RELATIVE_PATH}=? AND ${MediaStore.Images.Media.DISPLAY_NAME}=?"
        activity.contentResolver.query(
            MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
            projection,
            selection,
            arrayOf(picturesRelativePath, displayName),
            null,
        )?.use { cursor ->
            return cursor.moveToFirst()
        }
        return false
    }

    private fun appendIndex(fileName: String, index: Int): String {
        val dot = fileName.lastIndexOf('.')
        if (dot <= 0 || dot == fileName.length - 1) {
            return "$fileName($index)"
        }
        val name = fileName.substring(0, dot)
        val ext = fileName.substring(dot)
        return "$name($index)$ext"
    }

    private fun sanitizeDisplayName(name: String): String {
        val fileName = File(name).name.trim()
        return if (fileName.isBlank()) "image.jpg" else fileName
    }

    private fun normalizeMimeType(mimeType: String, fileName: String): String {
        if (mimeType.isNotBlank()) return mimeType
        return guessMimeTypeFromName(fileName) ?: "image/jpeg"
    }

    private fun guessMimeTypeFromFile(file: File): String {
        return guessMimeTypeFromName(file.name) ?: "application/octet-stream"
    }

    private fun guessMimeTypeFromName(fileName: String): String? {
        val ext = fileName.substringAfterLast('.', "").lowercase()
        if (ext.isBlank()) return null
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext)
    }
}
