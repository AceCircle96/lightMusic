package id.acecircle.lightmusic

import java.io.File

/**
 * Storage song cache, SimpMusic style: one file per song under
 * filesDir/cache, least-recently-played eviction at the size
 * limit, the currently playing song is never evicted.
 */
class CacheStore(private val dir: File) {
    init {
        dir.mkdirs()
    }

    private fun stem(videoId: String, quality: Quality) =
        "${videoId.replace(Regex("[^A-Za-z0-9_-]"), "_")}_${quality.name.lowercase()}"

    fun fileFor(videoId: String, quality: Quality): File =
        File(dir, stem(videoId, quality) + ".m4a")

    fun partFileFor(videoId: String, quality: Quality): File =
        File(dir, stem(videoId, quality) + ".part")

    fun cachedFile(videoId: String, quality: Quality): File? =
        fileFor(videoId, quality).takeIf { it.isFile && it.length() > 0 }

    fun touch(file: File) {
        file.setLastModified(System.currentTimeMillis())
    }

    fun totalBytes(): Long =
        dir.listFiles()?.filter { it.isFile }?.sumOf { it.length() } ?: 0

    /** Evict least-recently-played songs until under [limitBytes]. */
    fun enforceLimit(limitBytes: Long, protect: File?) {
        val files = dir.listFiles()
            ?.filter { it.isFile && it.extension == "m4a" }
            ?.sortedBy { it.lastModified() }
            ?: return
        var total = totalBytes()
        for (file in files) {
            if (total <= limitBytes) break
            if (protect != null && file.absolutePath == protect.absolutePath) continue
            val size = file.length()
            if (file.delete()) total -= size
        }
    }

    /** Delete every cached song except [protect] (the playing one). */
    fun clear(protect: File?) {
        dir.listFiles()?.forEach { file ->
            if (protect == null || file.absolutePath != protect.absolutePath) {
                file.delete()
            }
        }
    }
}
