package app.blumi

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID

/** One bookmark or folder, in the same shape as Windows blumi's bookmarks.json
 *  (and its sync items), so the two can share a sync folder later. */
class Bookmark(
    val id: String = UUID.randomUUID().toString().uppercase(),
    var title: String,
    var url: String?,
    val children: MutableList<Bookmark>? = null,
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("id", id)
        put("title", title)
        url?.let { put("url", it) }
        children?.let { kids -> put("children", JSONArray().apply { kids.forEach { put(it.toJson()) } }) }
    }

    companion object {
        fun from(o: JSONObject): Bookmark {
            val kids = o.optJSONArray("children")?.let { a -> MutableList(a.length()) { from(a.getJSONObject(it)) } }
            return Bookmark(
                o.optString("id").ifEmpty { UUID.randomUUID().toString().uppercase() },
                o.optString("title"),
                if (o.has("url")) o.optString("url") else null,
                kids,
            )
        }
    }
}

/** Settings, keyed by Windows blumi's own names ("search.engine", "shield"). */
class Prefs(var engine: String = "google", var shield: Boolean = true) {
    fun toJson() = JSONObject().put("search.engine", engine).put("shield", shield)

    companion object {
        fun from(o: JSONObject) = Prefs(o.optString("search.engine", "google"), o.optBoolean("shield", true))
    }
}

/** blumi's files in the app's own storage, each written whole and atomically. */
class Store(context: Context) {
    private val dir: File = context.filesDir

    fun read(name: String): String? = try {
        File(dir, name).takeIf { it.exists() }?.readText()
    } catch (_: Exception) {
        null
    }

    fun write(name: String, text: String) {
        val tmp = File(dir, "$name.tmp")
        tmp.writeText(text)
        tmp.renameTo(File(dir, name))
    }

    fun prefs(): Prefs = read("settings.json")?.let { runCatching { Prefs.from(JSONObject(it)) }.getOrNull() } ?: Prefs()
    fun savePrefs(p: Prefs) = write("settings.json", p.toJson().toString())

    fun bookmarks(): MutableList<Bookmark> = read("bookmarks.json")?.let { t ->
        runCatching { JSONArray(t).let { a -> MutableList(a.length()) { Bookmark.from(a.getJSONObject(it)) } } }.getOrNull()
    } ?: mutableListOf()

    fun saveBookmarks(list: List<Bookmark>) = write("bookmarks.json", JSONArray().apply { list.forEach { put(it.toJson()) } }.toString())
}

/** What the address field means: a web address, or words to search for. */
object Address {
    val ENGINES = listOf(
        Triple("google", "Google", "https://www.google.com/search?q=%s"),
        Triple("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
        Triple("bing", "Bing", "https://www.bing.com/search?q=%s"),
        Triple("ecosia", "Ecosia", "https://www.ecosia.org/search?q=%s"),
        Triple("startpage", "Startpage", "https://www.startpage.com/sp/search?query=%s"),
        Triple("brave", "Brave Search", "https://search.brave.com/search?q=%s"),
    )

    fun urlFrom(text: String, engine: String): String? {
        val t = text.trim()
        if (t.isEmpty()) return null
        if (Regex("^[a-zA-Z][a-zA-Z0-9+.-]*://\\S+$").matches(t) || t.startsWith("about:")) return t
        val looksLikeSite = !t.contains(' ') && (
            Regex("^[^\\s/]+\\.[a-zA-Z]{2,}(:\\d+)?(/\\S*)?$").matches(t) ||
                t.startsWith("localhost") ||
                Regex("^\\d{1,3}(\\.\\d{1,3}){3}(:\\d+)?(/\\S*)?$").matches(t))
        if (looksLikeSite) return "https://$t"
        val pattern = ENGINES.firstOrNull { it.first == engine }?.third ?: ENGINES[0].third
        return pattern.replace("%s", java.net.URLEncoder.encode(t, "UTF-8"))
    }

    /** The address as shown while not typing: the site alone. */
    fun shown(url: String): String = try {
        val u = android.net.Uri.parse(url)
        if (u.scheme == "http" || u.scheme == "https") (u.host ?: url).removePrefix("www.") else url
    } catch (_: Exception) {
        url
    }
}
