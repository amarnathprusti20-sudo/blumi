package app.blumi

import android.content.Context
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors

/**
 * The ad and tracker blocker, a light first cut of Windows blumi's: the
 * EasyList and EasyPrivacy lists, downloaded weekly, and every "||site^"
 * rule in them that blocks a whole site. Requests to those sites (and their
 * subdomains) from other sites are stopped.
 */
class Shield(context: Context) {
    private val dir = File(context.filesDir, "filters").apply { mkdirs() }
    @Volatile private var blocked: Set<String> = emptySet()
    @Volatile private var allowed: Set<String> = emptySet()

    private val lists = listOf(
        "easylist.txt" to "https://easylist.to/easylist/easylist.txt",
        "easyprivacy.txt" to "https://easylist.to/easylist/easyprivacy.txt",
    )

    fun start() {
        Executors.newSingleThreadExecutor().execute {
            load()
            val week = 7L * 24 * 60 * 60 * 1000
            var fetched = false
            for ((name, url) in lists) {
                val f = File(dir, name)
                if (f.exists() && System.currentTimeMillis() - f.lastModified() < week) continue
                fetch(url)?.let { f.writeText(it); fetched = true }
            }
            if (fetched) load()
        }
    }

    private fun fetch(url: String): String? = try {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 15000
        c.readTimeout = 30000
        if (c.responseCode == 200) c.inputStream.bufferedReader().readText() else null
    } catch (_: Exception) {
        null
    }

    private fun load() {
        val block = HashSet<String>()
        val allow = HashSet<String>()
        val site = Regex("^(@@)?\\|\\|([a-z0-9.-]+)\\^(\\$(third-party|3p|all|important|document)(,(third-party|3p|important))*)?$")
        for ((name, _) in lists) {
            val f = File(dir, name)
            if (!f.exists()) continue
            f.forEachLine { line ->
                val m = site.matchEntire(line.trim()) ?: return@forEachLine
                if (m.groupValues[1].isEmpty()) block.add(m.groupValues[2]) else allow.add(m.groupValues[2])
            }
        }
        blocked = block
        allowed = allow
    }

    /** Whether a request for [host] from a page on [pageHost] is stopped. */
    fun blocks(host: String, pageHost: String?): Boolean {
        if (blocked.isEmpty()) return false
        if (pageHost != null && sameSite(host, pageHost)) return false
        var h = host.lowercase()
        while (true) {
            if (h in allowed) return false
            if (h in blocked) return true
            val dot = h.indexOf('.')
            if (dot < 0) return false
            h = h.substring(dot + 1)
        }
    }

    private fun sameSite(a: String, b: String): Boolean {
        fun base(h: String) = h.lowercase().split('.').takeLast(2).joinToString(".")
        return base(a) == base(b)
    }
}
