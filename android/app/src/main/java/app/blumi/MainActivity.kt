package app.blumi

import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.app.DownloadManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.os.Message
import android.text.TextUtils
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.GravityCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.drawerlayout.widget.DrawerLayout
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayInputStream

/** One tab: its address and title, and a WebView only while it's awake. */
class Tab(var url: String, var title: String = "") {
    var view: WebView? = null
    var lastUsed = System.currentTimeMillis()
}

class MainActivity : ComponentActivity() {
    private lateinit var store: Store
    private lateinit var prefs: Prefs
    private lateinit var shield: Shield
    private var bookmarks = mutableListOf<Bookmark>()

    private val tabs = mutableListOf<Tab>()
    private var active = -1

    private lateinit var drawer: DrawerLayout
    private lateinit var pageHost: FrameLayout
    private lateinit var address: EditText
    private lateinit var tabsButton: TextView
    private lateinit var progress: ProgressBar
    private lateinit var drawerList: LinearLayout
    private var fullscreen: View? = null
    private var fullscreenDone: WebChromeClient.CustomViewCallback? = null
    private var fileCallback: ValueCallback<Array<Uri>>? = null

    private val pickFiles = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        val uris = WebChromeClient.FileChooserParams.parseResult(r.resultCode, r.data)
        fileCallback?.onReceiveValue(uris)
        fileCallback = null
    }

    /** Tabs kept awake (with a live page) besides the one in front: the
     *  rest sleep, as on Windows, to keep memory low. */
    private val awakeLimit = 3

    private val ink get() = getColor(R.color.ink)
    private val muted get() = getColor(R.color.muted)
    private val ground get() = getColor(R.color.ground)
    private val wash get() = getColor(R.color.wash)
    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        store = Store(this)
        prefs = store.prefs()
        bookmarks = store.bookmarks()
        shield = Shield(this).also { it.start() }
        CookieManager.getInstance().setAcceptCookie(true)
        buildUi()
        restoreSession()
        handleIntent(intent)
        if (tabs.isEmpty()) newTab(home())
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = goBack()
        })
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    override fun onPause() {
        super.onPause()
        saveSession()
        CookieManager.getInstance().flush()
    }

    private fun home() = "https://www.google.com/"

    private fun handleIntent(intent: Intent?) {
        when (intent?.action) {
            Intent.ACTION_VIEW -> intent.dataString?.let { newTab(it) }
            Intent.ACTION_WEB_SEARCH -> intent.getStringExtra("query")?.let { q ->
                Address.urlFrom(q, prefs.engine)?.let { newTab(it) }
            }
        }
    }

    // ---- the screen ------------------------------------------------------------

    private fun round(color: Int, radius: Int) = GradientDrawable().apply {
        setColor(color)
        cornerRadius = dp(radius).toFloat()
    }

    private fun iconButton(text: String, desc: String, act: () -> Unit) = TextView(this).apply {
        this.text = text
        contentDescription = desc
        textSize = 20f
        setTextColor(ink)
        gravity = Gravity.CENTER
        typeface = Typeface.create("sans-serif", Typeface.NORMAL)
        background = round(Color.TRANSPARENT, 10)
        setOnClickListener { act() }
        layoutParams = LinearLayout.LayoutParams(dp(44), dp(44))
    }

    private fun buildUi() {
        drawer = DrawerLayout(this)
        drawer.setScrimColor(0x55000000)

        val main = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(getColor(R.color.frame))
        }
        pageHost = FrameLayout(this)
        main.addView(pageHost, LinearLayout.LayoutParams(-1, 0, 1f))
        progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            visibility = View.GONE
            progressTintList = android.content.res.ColorStateList.valueOf(ink)
        }
        main.addView(progress, LinearLayout.LayoutParams(-1, dp(3)))

        // The bar along the bottom: back, the address, tabs, more.
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(6), dp(6), dp(6), dp(6))
        }
        bar.addView(iconButton("‹", "Back") { goBack() })
        address = EditText(this).apply {
            hint = "Search or enter address"
            setSingleLine()
            textSize = 15f
            setTextColor(ink)
            setHintTextColor(muted)
            background = round(wash, 12)
            setPadding(dp(14), 0, dp(14), 0)
            imeOptions = EditorInfo.IME_ACTION_GO
            inputType = android.text.InputType.TYPE_TEXT_VARIATION_URI
            gravity = Gravity.CENTER
            setSelectAllOnFocus(true)
            setOnFocusChangeListener { _, has ->
                gravity = if (has) Gravity.CENTER_VERTICAL or Gravity.START else Gravity.CENTER
                val t = current() ?: return@setOnFocusChangeListener
                setText(if (has) t.url else Address.shown(t.url))
                if (has) selectAll()
            }
            setOnEditorActionListener { _, id, ev ->
                if (id == EditorInfo.IME_ACTION_GO || ev?.keyCode == KeyEvent.KEYCODE_ENTER) {
                    go(text.toString())
                    true
                } else false
            }
        }
        bar.addView(address, LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginStart = dp(4); marginEnd = dp(4) })
        tabsButton = TextView(this).apply {
            textSize = 13f
            setTextColor(ink)
            gravity = Gravity.CENTER
            typeface = Typeface.DEFAULT_BOLD
            contentDescription = "Tabs"
            background = GradientDrawable().apply {
                setStroke(dp(2), ink)
                cornerRadius = dp(7).toFloat()
            }
            setOnClickListener { openDrawer() }
        }
        bar.addView(tabsButton, LinearLayout.LayoutParams(dp(30), dp(30)).apply { marginStart = dp(7); marginEnd = dp(7) })
        val more = iconButton("⋯", "More") {}
        more.setOnClickListener { showMenu(it) }
        bar.addView(more)
        main.addView(bar, LinearLayout.LayoutParams(-1, -2))

        drawer.addView(main, DrawerLayout.LayoutParams(-1, -1))

        // The side drawer: tabs, then bookmarks, like blumi's sidebar.
        val side = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(getColor(R.color.frame))
        }
        val scroll = ScrollView(this)
        drawerList = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(10), dp(10), dp(10), dp(10))
        }
        scroll.addView(drawerList)
        side.addView(scroll, LinearLayout.LayoutParams(-1, 0, 1f))
        drawer.addView(side, DrawerLayout.LayoutParams(dp(300), -1, GravityCompat.START))
        drawer.addDrawerListener(object : DrawerLayout.SimpleDrawerListener() {
            override fun onDrawerOpened(drawerView: View) = fillDrawer()
        })

        setContentView(drawer)
        // Edge to edge: the page under the status bar's space, the bar above
        // the navigation bar and keyboard.
        ViewCompat.setOnApplyWindowInsetsListener(drawer) { _, insets ->
            val sys = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime())
            main.setPadding(sys.left, sys.top, sys.right, sys.bottom)
            side.setPadding(0, sys.top, 0, sys.bottom)
            insets
        }
    }

    private fun openDrawer() {
        hideKeyboard()
        fillDrawer()
        drawer.openDrawer(GravityCompat.START)
    }

    private fun row(title: String, detail: String?, selected: Boolean, onClick: () -> Unit, onClose: (() -> Unit)?): View {
        val r = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(8), dp(4), dp(8))
            background = round(if (selected) ground else Color.TRANSPARENT, 10)
            setOnClickListener { onClick() }
        }
        val text = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        text.addView(TextView(this).apply {
            this.text = title
            textSize = 14f
            setTextColor(ink)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        })
        if (detail != null) text.addView(TextView(this).apply {
            this.text = detail
            textSize = 12f
            setTextColor(muted)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        })
        r.addView(text, LinearLayout.LayoutParams(0, -2, 1f))
        if (onClose != null) r.addView(iconButton("×", "Close $title") { onClose() }.apply { textSize = 18f; setTextColor(muted) })
        return r.apply { layoutParams = LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(2) } }
    }

    private fun heading(text: String) = TextView(this).apply {
        this.text = text
        textSize = 12f
        setTextColor(muted)
        typeface = Typeface.DEFAULT_BOLD
        setPadding(dp(12), dp(16), dp(12), dp(6))
    }

    private fun fillDrawer() {
        drawerList.removeAllViews()
        drawerList.addView(row("+  New Tab", null, false, { drawer.closeDrawers(); newTab(null) }, null))
        drawerList.addView(heading("Tabs"))
        tabs.forEachIndexed { i, t ->
            drawerList.addView(row(t.title.ifEmpty { Address.shown(t.url) }, Address.shown(t.url), i == active,
                { drawer.closeDrawers(); activate(i) }, { closeTab(i); fillDrawer() }))
        }
        drawerList.addView(heading("Bookmarks"))
        if (bookmarks.isEmpty()) drawerList.addView(TextView(this).apply {
            text = "Bookmark a page from ⋯ to keep it here."
            textSize = 12f
            setTextColor(muted)
            setPadding(dp(12), 0, dp(12), 0)
        })
        fun walk(list: List<Bookmark>, depth: Int) {
            for (b in list) {
                val url = b.url
                if (url == null) {
                    drawerList.addView(heading("  ".repeat(depth) + b.title))
                    walk(b.children ?: emptyList(), depth + 1)
                } else {
                    val v = row(b.title.ifEmpty { Address.shown(url) }, Address.shown(url), false,
                        { drawer.closeDrawers(); go(url) }, null)
                    v.setOnLongClickListener {
                        AlertDialog.Builder(this).setTitle(b.title).setItems(arrayOf("Open in New Tab", "Remove")) { _, which ->
                            if (which == 0) { drawer.closeDrawers(); newTab(url) } else { removeBookmark(b.id); fillDrawer() }
                        }.show()
                        true
                    }
                    drawerList.addView(v)
                }
            }
        }
        walk(bookmarks, 0)
    }

    private fun showMenu(anchor: View) {
        val t = current()
        val m = PopupMenu(this, anchor)
        m.menu.add(0, 1, 0, "Forward").isEnabled = t?.view?.canGoForward() == true
        m.menu.add(0, 2, 0, "Reload")
        m.menu.add(0, 3, 0, "New Tab")
        m.menu.add(0, 4, 0, if (t != null && isBookmarked(t.url)) "Remove Bookmark" else "Bookmark This Page")
        m.menu.add(0, 5, 0, "Share")
        m.menu.add(0, 6, 0, "Copy Address")
        m.menu.add(0, 7, 0, "Settings")
        m.setOnMenuItemClickListener {
            when (it.itemId) {
                1 -> t?.view?.goForward()
                2 -> t?.view?.reload()
                3 -> newTab(null)
                4 -> t?.let { tab -> toggleBookmark(tab) }
                5 -> t?.let { tab ->
                    startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).apply {
                        type = "text/plain"
                        putExtra(Intent.EXTRA_TEXT, tab.url)
                    }, null))
                }
                6 -> t?.let { tab ->
                    (getSystemService(CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("Address", tab.url))
                }
                7 -> showSettings()
            }
            true
        }
        m.show()
    }

    private fun showSettings() {
        val items = arrayOf(
            "Search engine: " + (Address.ENGINES.firstOrNull { it.first == prefs.engine }?.second ?: "Google"),
            "Block ads and trackers: " + if (prefs.shield) "On" else "Off",
            "Make blumi the default browser…",
        )
        AlertDialog.Builder(this).setTitle("Settings").setItems(items) { _, which ->
            when (which) {
                0 -> {
                    val names = Address.ENGINES.map { it.second }.toTypedArray()
                    val at = Address.ENGINES.indexOfFirst { it.first == prefs.engine }.coerceAtLeast(0)
                    AlertDialog.Builder(this).setTitle("Search engine").setSingleChoiceItems(names, at) { d, i ->
                        prefs.engine = Address.ENGINES[i].first
                        store.savePrefs(prefs)
                        d.dismiss()
                    }.show()
                }
                1 -> {
                    prefs.shield = !prefs.shield
                    store.savePrefs(prefs)
                    Toast.makeText(this, if (prefs.shield) "Blocking on" else "Blocking off", Toast.LENGTH_SHORT).show()
                }
                2 -> runCatching { startActivity(Intent(android.provider.Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS)) }
            }
        }.show()
    }

    // ---- tabs ------------------------------------------------------------------

    private fun current(): Tab? = tabs.getOrNull(active)

    private fun newTab(url: String?, fromWindow: Message? = null) {
        val t = Tab(url ?: "")
        val at = if (active >= 0) active + 1 else tabs.size
        tabs.add(at, t)
        activate(at)
        if (fromWindow != null) {
            val transport = fromWindow.obj as WebView.WebViewTransport
            transport.webView = t.view
            fromWindow.sendToTarget()
        } else if (url == null) {
            address.setText("")
            address.requestFocus()
            showKeyboard()
        }
        saveSession()
    }

    private fun activate(i: Int) {
        if (i !in tabs.indices) return
        current()?.view?.let { it.onPause(); it.visibility = View.GONE }
        active = i
        val t = tabs[i]
        t.lastUsed = System.currentTimeMillis()
        val v = t.view ?: wake(t)
        v.visibility = View.VISIBLE
        v.onResume()
        v.requestFocus()
        sleepOthers()
        refreshBar()
    }

    private fun wake(t: Tab): WebView {
        val v = makeView(t)
        t.view = v
        pageHost.addView(v, FrameLayout.LayoutParams(-1, -1))
        if (t.url.isNotEmpty()) v.loadUrl(t.url)
        return v
    }

    /** Beyond the most recent few, background tabs drop their page. */
    private fun sleepOthers() {
        val awake = tabs.withIndex().filter { it.value.view != null && it.index != active }.sortedByDescending { it.value.lastUsed }
        for ((_, t) in awake.drop(awakeLimit)) {
            t.view?.let { pageHost.removeView(it); it.destroy() }
            t.view = null
        }
    }

    private fun closeTab(i: Int) {
        val t = tabs.getOrNull(i) ?: return
        t.view?.let { pageHost.removeView(it); it.destroy() }
        tabs.removeAt(i)
        if (tabs.isEmpty()) {
            active = -1
            newTab(null)
            return
        }
        val keep = when {
            i < active -> active - 1
            i == active -> i.coerceAtMost(tabs.size - 1)
            else -> active
        }
        active = -1
        activate(keep.coerceIn(0, tabs.size - 1))
        saveSession()
    }

    private fun go(text: String) {
        val url = Address.urlFrom(text, prefs.engine) ?: return
        hideKeyboard()
        address.clearFocus()
        val t = current() ?: return newTab(url)
        t.url = url
        (t.view ?: wake(t)).loadUrl(url)
        refreshBar()
    }

    private fun goBack() {
        when {
            fullscreen != null -> fullscreenDone?.onCustomViewHidden()
            drawer.isDrawerOpen(GravityCompat.START) -> drawer.closeDrawers()
            address.hasFocus() -> { address.clearFocus(); hideKeyboard() }
            current()?.view?.canGoBack() == true -> current()?.view?.goBack()
            tabs.size > 1 -> closeTab(active)
            else -> moveTaskToBack(true)
        }
    }

    private fun refreshBar() {
        val t = current()
        tabsButton.text = if (tabs.size > 99) ":)" else tabs.size.toString()
        if (!address.hasFocus()) address.setText(t?.url?.let { Address.shown(it) } ?: "")
    }

    // ---- pages -----------------------------------------------------------------

    @SuppressLint("SetJavaScriptEnabled")
    private fun makeView(t: Tab): WebView {
        val v = WebView(this)
        v.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            setSupportMultipleWindows(true)
            javaScriptCanOpenWindowsAutomatically = false
            loadWithOverviewMode = true
            useWideViewPort = true
            builtInZoomControls = true
            displayZoomControls = false
            mediaPlaybackRequiresUserGesture = true
            mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
        }
        CookieManager.getInstance().setAcceptThirdPartyCookies(v, false)
        v.setBackgroundColor(ground)
        v.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val u = request.url
                if (u.scheme == "http" || u.scheme == "https" || u.scheme == "about" || u.scheme == "data" || u.scheme == "blob") return false
                // Other apps' links (mail, maps, intent:): to the app that takes them.
                return try {
                    val i = if (u.scheme == "intent") Intent.parseUri(u.toString(), Intent.URI_INTENT_SCHEME) else Intent(Intent.ACTION_VIEW, u)
                    i.addCategory(Intent.CATEGORY_BROWSABLE)
                    i.component = null
                    i.selector = null
                    startActivity(i)
                    true
                } catch (_: Exception) {
                    true
                }
            }

            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                if (!prefs.shield || request.isForMainFrame) return null
                val host = request.url.host ?: return null
                val page = request.requestHeaders["Referer"]?.let { Uri.parse(it).host }
                return if (shield.blocks(host, page)) WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), ByteArrayInputStream(ByteArray(0))) else null
            }

            override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
                t.url = url
                if (t === current()) { progress.visibility = View.VISIBLE; refreshBar() }
            }

            override fun onPageFinished(view: WebView, url: String) {
                t.url = url
                t.title = view.title ?: ""
                if (t === current()) { progress.visibility = View.GONE; refreshBar() }
                saveSession()
            }

            override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
                t.url = url
                if (t === current()) refreshBar()
            }
        }
        v.webChromeClient = object : WebChromeClient() {
            override fun onProgressChanged(view: WebView, newProgress: Int) {
                if (t === current()) progress.progress = newProgress
            }

            override fun onReceivedTitle(view: WebView, title: String?) {
                t.title = title ?: ""
            }

            override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message): Boolean {
                if (!isUserGesture) return false
                newTab("", resultMsg)
                return true
            }

            override fun onCloseWindow(window: WebView) {
                val i = tabs.indexOfFirst { it.view === window }
                if (i >= 0) closeTab(i)
            }

            override fun onShowCustomView(view: View, callback: CustomViewCallback) {
                fullscreen = view
                fullscreenDone = callback
                (window.decorView as ViewGroup).addView(view, FrameLayout.LayoutParams(-1, -1))
                window.insetsController?.hide(android.view.WindowInsets.Type.systemBars())
            }

            override fun onHideCustomView() {
                fullscreen?.let { (window.decorView as ViewGroup).removeView(it) }
                fullscreen = null
                fullscreenDone = null
                window.insetsController?.show(android.view.WindowInsets.Type.systemBars())
            }

            override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
                fileCallback?.onReceiveValue(null)
                fileCallback = callback
                return try {
                    pickFiles.launch(params.createIntent())
                    true
                } catch (_: Exception) {
                    fileCallback = null
                    false
                }
            }
        }
        v.setDownloadListener { url, userAgent, disposition, mime, _ ->
            try {
                val name = URLUtil.guessFileName(url, disposition, mime)
                val req = DownloadManager.Request(Uri.parse(url))
                    .setMimeType(mime)
                    .addRequestHeader("User-Agent", userAgent)
                    .addRequestHeader("Cookie", CookieManager.getInstance().getCookie(url) ?: "")
                    .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                    .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
                (getSystemService(DOWNLOAD_SERVICE) as DownloadManager).enqueue(req)
                Toast.makeText(this, "Downloading $name", Toast.LENGTH_SHORT).show()
            } catch (_: Exception) {
                Toast.makeText(this, "Couldn't download that", Toast.LENGTH_SHORT).show()
            }
        }
        v.visibility = View.GONE
        return v
    }

    // ---- bookmarks -------------------------------------------------------------

    private fun all(list: List<Bookmark> = bookmarks): List<Bookmark> = list.flatMap { listOf(it) + all(it.children ?: emptyList()) }
    private fun isBookmarked(url: String) = all().any { it.url == url }

    private fun toggleBookmark(t: Tab) {
        val found = all().firstOrNull { it.url == t.url }
        if (found != null) {
            removeBookmark(found.id)
            Toast.makeText(this, "Bookmark removed", Toast.LENGTH_SHORT).show()
        } else {
            bookmarks.add(Bookmark(title = t.title.ifEmpty { Address.shown(t.url) }, url = t.url))
            store.saveBookmarks(bookmarks)
            Toast.makeText(this, "Bookmarked", Toast.LENGTH_SHORT).show()
        }
    }

    private fun removeBookmark(id: String) {
        fun strip(list: MutableList<Bookmark>) {
            list.removeAll { it.id == id }
            list.forEach { b -> b.children?.let { strip(it) } }
        }
        strip(bookmarks)
        store.saveBookmarks(bookmarks)
    }

    // ---- the session -----------------------------------------------------------

    private fun saveSession() {
        val list = JSONArray()
        tabs.forEach { list.put(JSONObject().put("url", it.url).put("title", it.title)) }
        store.write("session.json", JSONObject().put("tabs", list).put("active", active).toString())
    }

    private fun restoreSession() {
        val o = store.read("session.json")?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return
        val list = o.optJSONArray("tabs") ?: return
        for (i in 0 until list.length()) {
            val t = list.getJSONObject(i)
            tabs.add(Tab(t.optString("url"), t.optString("title")))
        }
        if (tabs.isNotEmpty()) activate(o.optInt("active", 0).coerceIn(0, tabs.size - 1))
    }

    // ---- keyboard --------------------------------------------------------------

    private fun hideKeyboard() {
        (getSystemService(INPUT_METHOD_SERVICE) as InputMethodManager).hideSoftInputFromWindow(address.windowToken, 0)
    }

    private fun showKeyboard() {
        address.post {
            (getSystemService(INPUT_METHOD_SERVICE) as InputMethodManager).showSoftInput(address, InputMethodManager.SHOW_IMPLICIT)
        }
    }
}
