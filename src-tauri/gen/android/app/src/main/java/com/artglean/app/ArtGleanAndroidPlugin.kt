package com.artglean.app

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Dialog
import android.content.ActivityNotFoundException
import android.content.ContentUris
import android.content.ContentValues
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import android.util.Base64
import android.view.Gravity
import android.view.KeyEvent
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.result.ActivityResult
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.documentfile.provider.DocumentFile
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.InputStream

@InvokeArg
class OpenLoginArgs {
    var platform: String = "bilibili"
    var url: String = "https://passport.bilibili.com/login"
}

@InvokeArg
class ExtractCookiesArgs {
    var urls: List<String> = emptyList()
}

@InvokeArg
class OpenBilibiliAppArgs {
    var url: String = ""
}

@InvokeArg
class SaveMediaStoreArgs {
    var relativeRoot: String = "Pictures/ArtGlean"
    var artistDir: String = "Unknown"
    var filename: String = "artwork.jpg"
    var mimeType: String = "image/jpeg"
    var base64Data: String = ""
}

@InvokeArg
class CheckSavedFilesArgs {
    var rootDir: String = ""
    var paths: List<String> = emptyList()
}

@InvokeArg
class ReadSavedFileArgs {
    var rootDir: String = ""
    var path: String = ""
    var maxEdge: Int = 0
}

/**
 * Native Android Tauri 2 plugin for ArtGlean:
 * - Bilibili App deep-link authorization (`bilibili://browser/?url=...`).
 * - Built-in WebView login modal with automatic post-login cookie capture + `CookieManager` extraction.
 * - Native Android SAF system folder picker (`ACTION_OPEN_DOCUMENT_TREE`).
 * - Public gallery `MediaStore` & custom SAF `DocumentFile` saving.
 */
@TauriPlugin
class ArtGleanAndroidPlugin(private val activity: Activity) : Plugin(activity) {
    private var mainWebView: WebView? = null
    private var loginDialog: Dialog? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var loginPollRunnable: Runnable? = null

    override fun load(webView: WebView) {
        super.load(webView)
        mainWebView = webView
    }

    private fun dispatchJsEvent(eventName: String, platform: String) {
        val safePlatform = platform.replace("'", "")
        activity.runOnUiThread {
            mainWebView?.evaluateJavascript(
                "window.dispatchEvent(new CustomEvent('$eventName', { detail: { platform: '$safePlatform' } }))",
                null
            )
        }
    }

    private fun stopLoginWatcher() {
        loginPollRunnable?.let { mainHandler.removeCallbacks(it) }
        loginPollRunnable = null
    }

    private fun isPostLoginLanding(platform: String, rawUrl: String?): Boolean {
        if (rawUrl.isNullOrBlank()) return false
        val uri = try { Uri.parse(rawUrl) } catch (_: Exception) { return false }
        val host = uri.host?.lowercase() ?: return false
        val path = uri.path?.lowercase() ?: "/"

        return if (platform == "x") {
            val isXHost = host == "x.com" || host.endsWith(".x.com") || host == "twitter.com" || host.endsWith(".twitter.com")
            isXHost &&
                !path.startsWith("/login") &&
                !path.startsWith("/i/flow") &&
                !path.startsWith("/logout") &&
                !path.startsWith("/account/access")
        } else {
            host.endsWith("bilibili.com") && !host.startsWith("passport.")
        }
    }

    private fun mergeCookiesForUrls(urls: List<String>): Map<String, String> {
        val cm = CookieManager.getInstance()
        cm.flush()
        val merged = LinkedHashMap<String, String>()
        for (url in urls) {
            val raw = cm.getCookie(url) ?: continue
            for (part in raw.split(";")) {
                val trimmed = part.trim()
                val eq = trimmed.indexOf('=')
                if (eq <= 0) continue
                val key = trimmed.substring(0, eq).trim()
                val value = trimmed.substring(eq + 1).trim()
                if (key.isNotEmpty() && value.isNotEmpty() && !merged.containsKey(key)) {
                    merged[key] = value
                }
            }
        }
        return merged
    }

    @Command
    fun openBilibiliAppAuth(invoke: Invoke) {
        val args = invoke.parseArgs(OpenBilibiliAppArgs::class.java)
        val rawUrl = args.url.trim()
        if (rawUrl.isEmpty()) {
            invoke.reject("授权链接不能为空")
            return
        }
        activity.runOnUiThread {
            val res = JSObject()
            val deepLink = Uri.parse("bilibili://browser/?url=${Uri.encode(rawUrl)}")
            val intent = Intent(Intent.ACTION_VIEW, deepLink).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            try {
                activity.startActivity(intent)
                res.put("launched", true)
            } catch (_: ActivityNotFoundException) {
                res.put("launched", false)
            } catch (_: Exception) {
                res.put("launched", false)
            }
            invoke.resolve(res)
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    @Command
    fun openLoginWebview(invoke: Invoke) {
        val args = invoke.parseArgs(OpenLoginArgs::class.java)
        activity.runOnUiThread {
            stopLoginWatcher()
            loginDialog?.dismiss()
            val dialog = Dialog(activity, android.R.style.Theme_DeviceDefault_Light_NoActionBar)
            var autoCaptured = false

            val density = activity.resources.displayMetrics.density
            fun dp(v: Int): Int = (v * density).toInt()

            val root = LinearLayout(activity).apply {
                orientation = LinearLayout.VERTICAL
                setBackgroundColor(Color.parseColor("#F6F8FC"))
                layoutParams = ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            }

            ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
                val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
                v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
                insets
            }

            val topBar = LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setBackgroundColor(Color.WHITE)
                setPadding(dp(16), dp(10), dp(12), dp(10))
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                )
            }
            val titleView = TextView(activity).apply {
                text = if (args.platform == "x") "登录 X（建议使用小号）" else "登录 B 站"
                textSize = 15f
                setTextColor(Color.parseColor("#1B1E28"))
                layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
            }
            val pillBg = GradientDrawable().apply {
                setColor(Color.parseColor("#3B67C7"))
                cornerRadius = dp(999).toFloat()
            }
            val doneBtn = Button(activity).apply {
                text = "完成并返回"
                isAllCaps = false
                textSize = 13f
                setTextColor(Color.WHITE)
                background = pillBg
                minimumHeight = 0
                minHeight = 0
                setPadding(dp(14), dp(7), dp(14), dp(7))
                setOnClickListener {
                    CookieManager.getInstance().flush()
                    dialog.dismiss()
                }
            }
            topBar.addView(titleView)
            topBar.addView(doneBtn)

            val webView = WebView(activity).apply {
                layoutParams = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    0,
                    1f
                )
                settings.javaScriptEnabled = true
                settings.domStorageEnabled = true
                settings.userAgentString =
                    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Mobile Safari/537.36"
                CookieManager.getInstance().setAcceptCookie(true)
                CookieManager.getInstance().setAcceptThirdPartyCookies(this, true)
                webViewClient = object : WebViewClient() {
                    override fun onPageCommitVisible(view: WebView?, url: String?) {
                        super.onPageCommitVisible(view, url)
                        CookieManager.getInstance().flush()
                    }

                    override fun onPageFinished(view: WebView?, url: String?) {
                        super.onPageFinished(view, url)
                        CookieManager.getInstance().flush()
                    }
                }
                loadUrl(args.url)
            }

            // Lightweight watcher to auto-detect SPA login completion (especially X /home)
            val probeUrls = if (args.platform == "x") {
                listOf("https://x.com/", "https://api.x.com/", "https://mobile.x.com/")
            } else {
                listOf("https://www.bilibili.com/", "https://m.bilibili.com/", "https://api.bilibili.com/")
            }

            val watcher = object : Runnable {
                override fun run() {
                    if (!dialog.isShowing || autoCaptured) return
                    val currentUrl = webView.url
                    if (isPostLoginLanding(args.platform, currentUrl)) {
                        val cookies = mergeCookiesForUrls(probeUrls)
                        val ready = if (args.platform == "x") {
                            !cookies["auth_token"].isNullOrBlank() && !cookies["ct0"].isNullOrBlank()
                        } else {
                            !cookies["SESSDATA"].isNullOrBlank()
                        }
                        if (ready) {
                            autoCaptured = true
                            stopLoginWatcher()
                            CookieManager.getInstance().flush()
                            dialog.dismiss()
                            dispatchJsEvent("artglean:android-login-ready", args.platform)
                            return
                        }
                    }
                    mainHandler.postDelayed(this, 1200L)
                }
            }
            loginPollRunnable = watcher
            mainHandler.postDelayed(watcher, 1500L)

            dialog.setOnKeyListener { _, keyCode, event ->
                if (keyCode == KeyEvent.KEYCODE_BACK && event.action == KeyEvent.ACTION_UP && webView.canGoBack()) {
                    webView.goBack()
                    true
                } else {
                    false
                }
            }

            dialog.setOnDismissListener {
                stopLoginWatcher()
                CookieManager.getInstance().flush()
                webView.destroy()
                if (loginDialog === dialog) {
                    loginDialog = null
                }
                if (!autoCaptured) {
                    dispatchJsEvent("artglean:android-login-closed", args.platform)
                }
            }

            root.addView(topBar)
            root.addView(webView)
            dialog.setContentView(root)
            dialog.show()
            loginDialog = dialog
            invoke.resolve()
        }
    }

    @Command
    fun extractCookies(invoke: Invoke) {
        val args = invoke.parseArgs(ExtractCookiesArgs::class.java)
        val merged = mergeCookiesForUrls(args.urls)
        val combined = merged.entries.joinToString("; ") { "${it.key}=${it.value}" }
        val res = JSObject()
        res.put("rawCookie", combined)
        invoke.resolve(res)
    }

    @Command
    fun closeLoginWebview(invoke: Invoke) {
        activity.runOnUiThread {
            stopLoginWatcher()
            loginDialog?.dismiss()
            loginDialog = null
            invoke.resolve()
        }
    }

    @Command
    fun pickDownloadFolder(invoke: Invoke) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
            addFlags(
                Intent.FLAG_GRANT_READ_URI_PERMISSION or
                    Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PREFIX_URI_PERMISSION
            )
        }
        startActivityForResult(invoke, intent, "onFolderPicked")
    }

    @ActivityCallback
    fun onFolderPicked(invoke: Invoke, result: ActivityResult) {
        val res = JSObject()
        if (result.resultCode != Activity.RESULT_OK) {
            res.put("cancelled", true)
            invoke.resolve(res)
            return
        }
        val uri = result.data?.data
        if (uri == null) {
            res.put("cancelled", true)
            invoke.resolve(res)
            return
        }
        try {
            val takeFlags = (result.data?.flags ?: 0) and
                (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            val effectiveFlags = if (takeFlags != 0) {
                takeFlags
            } else {
                Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            }
            activity.contentResolver.takePersistableUriPermission(uri, effectiveFlags)
            res.put("cancelled", false)
            res.put("treeUri", uri.toString())
            res.put("displayPath", formatTreeUriDisplay(uri))
            invoke.resolve(res)
        } catch (e: Exception) {
            invoke.reject("无法获取目录读写权限: ${e.message}")
        }
    }

    private fun formatTreeUriDisplay(uri: Uri): String {
        val raw = Uri.decode(uri.toString())
        val treePart = raw.substringAfter("/tree/", "")
        if (treePart.isEmpty()) return raw
        val cleaned = treePart.substringBefore("/document/")
        return when {
            cleaned.startsWith("primary:", ignoreCase = true) -> {
                val sub = cleaned.substringAfter(":").trim('/')
                if (sub.isEmpty()) "内部存储" else "内部存储 / ${sub.replace("/", " / ")}"
            }
            cleaned.contains(":") -> {
                val sub = cleaned.substringAfter(":").trim('/')
                if (sub.isEmpty()) "外部存储" else "外部存储 / ${sub.replace("/", " / ")}"
            }
            else -> cleaned
        }
    }

    @Command
    fun saveImageToMediaStore(invoke: Invoke) {
        val args = invoke.parseArgs(SaveMediaStoreArgs::class.java)
        try {
            val bytes = Base64.decode(args.base64Data, Base64.DEFAULT)
            val rootTrimmed = args.relativeRoot.trim()

            // 1. Custom folder selected via Android SAF system picker (`content://...` tree URI)
            if (rootTrimmed.startsWith("content://")) {
                val treeUri = Uri.parse(rootTrimmed)
                val rootDoc = DocumentFile.fromTreeUri(activity, treeUri)
                    ?: throw IllegalStateException("所选目录不可用或权限已失效，请在设置中重新选择文件夹")
                if (!rootDoc.canWrite()) {
                    throw IllegalStateException("没有所选目录的写入权限，请在设置中重新选择文件夹")
                }

                val artistDoc = rootDoc.findFile(args.artistDir)?.takeIf { it.isDirectory }
                    ?: rootDoc.createDirectory(args.artistDir)
                    ?: throw IllegalStateException("无法在所选目录下创建画师子目录: ${args.artistDir}")

                // Avoid duplicate "(1)" suffix when re-downloading the exact same file
                artistDoc.findFile(args.filename)?.delete()

                val targetFile = artistDoc.createFile(args.mimeType, args.filename)
                    ?: throw IllegalStateException("无法在所选目录下创建图片文件: ${args.filename}")

                activity.contentResolver.openOutputStream(targetFile.uri)?.use { stream ->
                    stream.write(bytes)
                    stream.flush()
                } ?: throw IllegalStateException("无法打开目标文件写入流")

                val displayRoot = formatTreeUriDisplay(treeUri)
                val res = JSObject()
                res.put("savedPath", "$displayRoot / ${args.artistDir} / ${args.filename}")
                invoke.resolve(res)
                return
            }

            // 2. Default public gallery MediaStore (`Pictures/ArtGlean/<artist>/`)
            val cleanRoot = rootTrimmed.replace('\\', '/').trim('/').ifEmpty {
                "Pictures/ArtGlean"
            }
            val relativePath = "$cleanRoot/${args.artistDir}"
            val savedPath: String

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val resolver = activity.contentResolver
                val values = ContentValues().apply {
                    put(MediaStore.Images.Media.DISPLAY_NAME, args.filename)
                    put(MediaStore.Images.Media.MIME_TYPE, args.mimeType)
                    put(MediaStore.Images.Media.RELATIVE_PATH, relativePath)
                    put(MediaStore.Images.Media.IS_PENDING, 1)
                }
                val uri = resolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values)
                    ?: throw IllegalStateException("MediaStore insert returned null URI")
                resolver.openOutputStream(uri)?.use { stream ->
                    stream.write(bytes)
                    stream.flush()
                } ?: throw IllegalStateException("Failed to open MediaStore output stream")

                val done = ContentValues().apply {
                    put(MediaStore.Images.Media.IS_PENDING, 0)
                }
                resolver.update(uri, done, null, null)

                // Query actual MediaStore display name/path in case Android auto-renamed duplicates (`foo (1).jpg`)
                var actualName = args.filename
                var actualRel = relativePath
                try {
                    resolver.query(
                        uri,
                        arrayOf(MediaStore.Images.Media.DISPLAY_NAME, MediaStore.Images.Media.RELATIVE_PATH),
                        null,
                        null,
                        null,
                    )?.use { cursor ->
                        if (cursor.moveToFirst()) {
                            cursor.getString(0)?.takeIf { it.isNotBlank() }?.let { actualName = it }
                            cursor.getString(1)?.trimEnd('/')?.takeIf { it.isNotBlank() }?.let { actualRel = it }
                        }
                    }
                } catch (_: Exception) {
                    // Keep expected path if metadata query fails
                }
                savedPath = "$actualRel/$actualName"
            } else {
                val (baseDirType, subPath) = when {
                    cleanRoot.equals("DCIM", ignoreCase = true) ->
                        Environment.DIRECTORY_DCIM to ""
                    cleanRoot.startsWith("DCIM/", ignoreCase = true) ->
                        Environment.DIRECTORY_DCIM to cleanRoot.substring(5)
                    cleanRoot.equals("Pictures", ignoreCase = true) ->
                        Environment.DIRECTORY_PICTURES to ""
                    cleanRoot.startsWith("Pictures/", ignoreCase = true) ->
                        Environment.DIRECTORY_PICTURES to cleanRoot.substring(9)
                    else ->
                        Environment.DIRECTORY_PICTURES to cleanRoot
                }
                @Suppress("DEPRECATION")
                val baseDir = Environment.getExternalStoragePublicDirectory(baseDirType)
                val parentDir = if (subPath.isNotEmpty()) File(baseDir, subPath) else baseDir
                val targetDir = File(parentDir, args.artistDir)
                if (!targetDir.exists()) targetDir.mkdirs()
                val outFile = File(targetDir, args.filename)
                FileOutputStream(outFile).use { it.write(bytes) }
                MediaScannerConnection.scanFile(
                    activity,
                    arrayOf(outFile.absolutePath),
                    arrayOf(args.mimeType),
                    null
                )
                savedPath = outFile.absolutePath
            }

            val res = JSObject()
            res.put("savedPath", savedPath)
            invoke.resolve(res)
        } catch (e: Exception) {
            invoke.reject("保存原图失败: ${e.message}")
        }
    }

    @Command
    fun checkSavedFilesExist(invoke: Invoke) {
        val args = invoke.parseArgs(CheckSavedFilesArgs::class.java)
        val rootTrimmed = args.rootDir.trim()
        val safTreeUri = if (rootTrimmed.startsWith("content://")) Uri.parse(rootTrimmed) else null
        val safDisplayRoot = safTreeUri?.let { formatTreeUriDisplay(it) }
        val safRootDoc = safTreeUri?.let {
            try {
                DocumentFile.fromTreeUri(activity, it)?.takeIf { doc -> doc.exists() }
            } catch (_: Exception) {
                null
            }
        }
        val safDirCache = mutableMapOf<String, DocumentFile?>()

        val results = org.json.JSONArray()
        for (raw in args.paths) {
            val path = raw.trim()
            val exists = checkSingleSavedPathExists(path, safDisplayRoot, safRootDoc, safDirCache)
            results.put(exists)
        }

        val res = JSObject()
        res.put("exists", results)
        invoke.resolve(res)
    }

    private fun checkSingleSavedPathExists(
        path: String,
        safDisplayRoot: String?,
        safRootDoc: DocumentFile?,
        safDirCache: MutableMap<String, DocumentFile?>,
    ): Boolean {
        if (path.isEmpty()) return false

        // Absolute POSIX path (e.g. Android < 10 /storage/emulated/0/...)
        if (path.startsWith("/")) {
            return File(path).exists()
        }

        // Default MediaStore relative path (`Pictures/...` or `DCIM/...`)
        if (path.startsWith("Pictures/") || path.startsWith("DCIM/")) {
            val lastSlash = path.lastIndexOf('/')
            if (lastSlash <= 0 || lastSlash >= path.length - 1) return false
            val relDir = path.substring(0, lastSlash)
            val fileName = path.substring(lastSlash + 1)

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val projection = arrayOf(MediaStore.Images.Media._ID)
                val selection =
                    "${MediaStore.Images.Media.DISPLAY_NAME} = ? AND (${MediaStore.Images.Media.RELATIVE_PATH} = ? OR ${MediaStore.Images.Media.RELATIVE_PATH} = ?)"
                val selectionArgs = arrayOf(fileName, relDir, "$relDir/")
                try {
                    activity.contentResolver.query(
                        MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                        projection,
                        selection,
                        selectionArgs,
                        null,
                    )?.use { cursor ->
                        if (cursor.moveToFirst()) return true
                    }
                    return false
                } catch (_: Exception) {
                    return true
                }
            } else {
                @Suppress("DEPRECATION")
                val fullFile = File(Environment.getExternalStorageDirectory(), path)
                return fullFile.exists()
            }
        }

        // SAF custom directory display path (`<displayRoot> / <artistDir> / <filename>`)
        if (safDisplayRoot != null && safRootDoc != null && path.startsWith("$safDisplayRoot / ")) {
            val remainder = path.removePrefix("$safDisplayRoot / ")
            val parts = remainder.split(" / ").map { it.trim() }.filter { it.isNotEmpty() }
            if (parts.size >= 2) {
                val dirKey = parts.dropLast(1).joinToString("/")
                val fileName = parts.last()
                val parentDoc = safDirCache.getOrPut(dirKey) {
                    var cur: DocumentFile? = safRootDoc
                    for (seg in parts.dropLast(1)) {
                        cur = cur?.findFile(seg)?.takeIf { it.isDirectory }
                    }
                    cur
                }
                if (parentDoc == null) return false
                return parentDoc.findFile(fileName)?.exists() == true
            }
        }

        // Conservatively keep unrecognized paths to avoid false deletion
        return true
    }

    companion object {
        private const val MAX_SAVED_FULL_READ_BYTES = 24 * 1024 * 1024
        private const val OVERSIZE_FALLBACK_MAX_EDGE = 2048
    }

    private fun isAllowedImageExtension(path: String): Boolean {
        val lower = path.trim().lowercase()
        return lower.endsWith(".jpg") ||
            lower.endsWith(".jpeg") ||
            lower.endsWith(".png") ||
            lower.endsWith(".webp") ||
            lower.endsWith(".gif") ||
            lower.endsWith(".avif")
    }

    private fun readBytesCapped(stream: InputStream, maxBytes: Int): ByteArray? {
        val out = ByteArrayOutputStream()
        val buf = ByteArray(32 * 1024)
        var total = 0
        while (true) {
            val n = stream.read(buf)
            if (n < 0) break
            total += n
            if (total > maxBytes) {
                return null
            }
            out.write(buf, 0, n)
        }
        return out.toByteArray()
    }

    @Command
    fun readSavedFile(invoke: Invoke) {
        val args = invoke.parseArgs(ReadSavedFileArgs::class.java)
        val path = args.path.trim()
        val rootTrimmed = args.rootDir.trim()
        val maxEdge = args.maxEdge

        try {
            if (!isAllowedImageExtension(path)) {
                val notFound = JSObject()
                notFound.put("found", false)
                invoke.resolve(notFound)
                return
            }

            val resolved = resolveSavedStreamOpener(path, rootTrimmed)
            if (resolved == null) {
                val notFound = JSObject()
                notFound.put("found", false)
                invoke.resolve(notFound)
                return
            }

            val (openStream, defaultMime) = resolved
            val payload: Pair<String, ByteArray>? = if (maxEdge > 0) {
                decodeDownsampledThumbnail(openStream, maxEdge)
            } else {
                val raw = openStream()?.use { stream ->
                    readBytesCapped(stream, MAX_SAVED_FULL_READ_BYTES)
                }
                if (raw != null) {
                    defaultMime to raw
                } else {
                    // File exceeded safe in-memory JNI cap: fall back to high-res downsampled WebP
                    decodeDownsampledThumbnail(openStream, OVERSIZE_FALLBACK_MAX_EDGE)
                }
            }

            if (payload == null) {
                val notFound = JSObject()
                notFound.put("found", false)
                invoke.resolve(notFound)
                return
            }

            val res = JSObject()
            res.put("found", true)
            res.put("mimeType", payload.first)
            res.put("base64Data", Base64.encodeToString(payload.second, Base64.NO_WRAP))
            invoke.resolve(res)
        } catch (_: Exception) {
            val notFound = JSObject()
            notFound.put("found", false)
            invoke.resolve(notFound)
        }
    }

    private fun inferMimeFromPath(path: String): String {
        val lower = path.lowercase()
        return when {
            lower.endsWith(".png") -> "image/png"
            lower.endsWith(".webp") -> "image/webp"
            lower.endsWith(".gif") -> "image/gif"
            lower.endsWith(".avif") -> "image/avif"
            else -> "image/jpeg"
        }
    }

    private fun resolveSavedStreamOpener(
        path: String,
        rootTrimmed: String,
    ): Pair<() -> InputStream?, String>? {
        if (path.isEmpty() || !isAllowedImageExtension(path)) return null
        if (path.replace('\\', '/').split('/').any { it == ".." }) return null
        val mime = inferMimeFromPath(path)

        // 1. Absolute POSIX path (strictly confined to external public storage; never app-private dirs)
        if (path.startsWith("/")) {
            val file = File(path)
            if (!file.isFile) return null
            @Suppress("DEPRECATION")
            val extRoot = try {
                Environment.getExternalStorageDirectory().canonicalPath
            } catch (_: Exception) {
                return null
            }
            val canonical = try {
                file.canonicalPath
            } catch (_: Exception) {
                return null
            }
            if (canonical != extRoot && !canonical.startsWith("$extRoot/")) {
                return null
            }
            return ({ FileInputStream(file) } as () -> InputStream?) to mime
        }

        // 2. Default MediaStore relative path (`Pictures/...` or `DCIM/...`)
        if (path.startsWith("Pictures/") || path.startsWith("DCIM/")) {
            val lastSlash = path.lastIndexOf('/')
            if (lastSlash <= 0 || lastSlash >= path.length - 1) return null
            val relDir = path.substring(0, lastSlash)
            val fileName = path.substring(lastSlash + 1)

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val projection = arrayOf(MediaStore.Images.Media._ID, MediaStore.Images.Media.MIME_TYPE)
                val selection =
                    "${MediaStore.Images.Media.DISPLAY_NAME} = ? AND (${MediaStore.Images.Media.RELATIVE_PATH} = ? OR ${MediaStore.Images.Media.RELATIVE_PATH} = ?)"
                val selectionArgs = arrayOf(fileName, relDir, "$relDir/")
                var matchedUri: Uri? = null
                var matchedMime = mime
                activity.contentResolver.query(
                    MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                    projection,
                    selection,
                    selectionArgs,
                    "${MediaStore.Images.Media.DATE_ADDED} DESC",
                )?.use { cursor ->
                    if (cursor.moveToFirst()) {
                        val id = cursor.getLong(0)
                        val rowMime = cursor.getString(1)
                        if (!rowMime.isNullOrBlank()) matchedMime = rowMime
                        matchedUri = ContentUris.withAppendedId(
                            MediaStore.Images.Media.EXTERNAL_CONTENT_URI,
                            id,
                        )
                    }
                }
                val uri = matchedUri
                if (uri != null) {
                    return ({ activity.contentResolver.openInputStream(uri) } as () -> InputStream?) to matchedMime
                }
                // Fallback to direct file check if MediaStore query returned no rows
                @Suppress("DEPRECATION")
                val fallbackFile = File(Environment.getExternalStorageDirectory(), path)
                if (fallbackFile.isFile && fallbackFile.canRead()) {
                    return ({ FileInputStream(fallbackFile) } as () -> InputStream?) to mime
                }
                return null
            } else {
                @Suppress("DEPRECATION")
                val fullFile = File(Environment.getExternalStorageDirectory(), path)
                if (!fullFile.isFile) return null
                return ({ FileInputStream(fullFile) } as () -> InputStream?) to mime
            }
        }

        // 3. SAF custom directory display path (`<displayRoot> / <artistDir> / <filename>`)
        if (rootTrimmed.startsWith("content://")) {
            val treeUri = Uri.parse(rootTrimmed)
            val displayRoot = formatTreeUriDisplay(treeUri)
            if (path.startsWith("$displayRoot / ")) {
                val rootDoc = DocumentFile.fromTreeUri(activity, treeUri)?.takeIf { it.exists() }
                    ?: return null
                val remainder = path.removePrefix("$displayRoot / ")
                val parts = remainder.split(" / ").map { it.trim() }.filter { it.isNotEmpty() }
                if (parts.size >= 2) {
                    var cur: DocumentFile? = rootDoc
                    for (seg in parts.dropLast(1)) {
                        cur = cur?.findFile(seg)?.takeIf { it.isDirectory }
                    }
                    val targetDoc = cur?.findFile(parts.last())?.takeIf { it.isFile } ?: return null
                    val docUri = targetDoc.uri
                    val docMime = targetDoc.type?.takeIf { it.isNotBlank() } ?: mime
                    return ({ activity.contentResolver.openInputStream(docUri) } as () -> InputStream?) to docMime
                }
            }
        }

        return null
    }

    private fun decodeDownsampledThumbnail(
        openStream: () -> InputStream?,
        maxEdge: Int,
    ): Pair<String, ByteArray>? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        val boundsStream = openStream() ?: return null
        boundsStream.use { stream ->
            // Note: decodeStream intentionally returns null when inJustDecodeBounds == true.
            BitmapFactory.decodeStream(stream, null, bounds)
        }

        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
            return openStream()?.use { stream ->
                readBytesCapped(stream, MAX_SAVED_FULL_READ_BYTES)?.let { "image/jpeg" to it }
            }
        }

        var sample = 1
        var halfW = bounds.outWidth / 2
        var halfH = bounds.outHeight / 2
        while (halfW / sample >= maxEdge || halfH / sample >= maxEdge) {
            sample *= 2
        }

        val decodeOpts = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.RGB_565
        }
        val decoded = openStream()?.use { stream ->
            BitmapFactory.decodeStream(stream, null, decodeOpts)
        } ?: return null

        val maxDim = maxOf(decoded.width, decoded.height)
        val finalBmp = if (maxDim > maxEdge && maxEdge > 0) {
            val scale = maxEdge.toFloat() / maxDim.toFloat()
            val targetW = maxOf(1, (decoded.width * scale).toInt())
            val targetH = maxOf(1, (decoded.height * scale).toInt())
            val scaled = Bitmap.createScaledBitmap(decoded, targetW, targetH, true)
            if (scaled !== decoded) decoded.recycle()
            scaled
        } else {
            decoded
        }

        return try {
            val out = ByteArrayOutputStream()
            val format = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Bitmap.CompressFormat.WEBP_LOSSY
            } else {
                @Suppress("DEPRECATION")
                Bitmap.CompressFormat.WEBP
            }
            finalBmp.compress(format, 82, out)
            "image/webp" to out.toByteArray()
        } finally {
            finalBmp.recycle()
        }
    }
}
