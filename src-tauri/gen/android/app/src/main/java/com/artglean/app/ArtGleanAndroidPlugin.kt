package com.artglean.app

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Dialog
import android.content.ActivityNotFoundException
import android.content.ContentValues
import android.content.Intent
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
import java.io.File
import java.io.FileOutputStream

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
                savedPath = "$relativePath/${args.filename}"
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
}
