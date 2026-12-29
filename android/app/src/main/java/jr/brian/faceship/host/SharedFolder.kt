package jr.brian.faceship.host

/**
 * A folder of the player's own, picked with the system's folder picker, by its path: the game reads
 * its files by path (with "All files access"), never through the picker's content URIs. Only the
 * device's own storage and its SD cards have paths; a cloud drive's folder has none.
 */
object SharedFolder {
    /** The provider of the device's own storage and SD cards. */
    const val EXTERNAL_STORAGE = "com.android.externalstorage.documents"
    private const val PRIMARY = "primary"
    private const val HOME = "home"
    private const val PRIMARY_ROOT = "/storage/emulated/0"
    private const val VOLUMES_ROOT = "/storage"
    private const val HOME_FOLDER = "Documents"

    /**
     * The path of the tree [treeId] (as `DocumentsContract.getTreeDocumentId` gives it) of
     * [authority]: `primary:X` is X on the device's storage, `<volume>:X` X on that SD card, `home:X`
     * X in Documents. Null for another provider's, or a name that leaves its volume.
     */
    fun path(authority: String?, treeId: String?): String? {
        if (authority != EXTERNAL_STORAGE || treeId == null) return null
        val colon = treeId.indexOf(':')
        if (colon <= 0) return null
        val volume = treeId.substring(0, colon)
        val parts = treeId.substring(colon + 1).split('/').filter { it.isNotEmpty() }
        if (parts.any { it == "." || it == ".." } || '\u0000' in treeId || '/' in volume) return null
        val root = when (volume) {
            PRIMARY -> PRIMARY_ROOT
            HOME -> "$PRIMARY_ROOT/$HOME_FOLDER"
            else -> "$VOLUMES_ROOT/$volume"
        }
        return (listOf(root) + parts).joinToString("/")
    }
}
