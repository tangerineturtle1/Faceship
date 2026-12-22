package jr.brian.faceship.host

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SharedFolderTest {
    private fun path(treeId: String?, authority: String = SharedFolder.EXTERNAL_STORAGE) = SharedFolder.path(authority, treeId)

    @Test
    fun `the device's storage and its SD cards have paths`() {
        assertEquals("/storage/emulated/0/FaceShip", path("primary:FaceShip"))
        assertEquals("/storage/emulated/0/Games/FaceShip", path("primary:Games/FaceShip"))
        assertEquals("/storage/emulated/0", path("primary:"))
        assertEquals("/storage/1A2B-3C4D/FaceShip", path("1A2B-3C4D:FaceShip"))
        assertEquals("/storage/emulated/0/Documents/FaceShip", path("home:FaceShip"))
        // Spaces and colons in a name are the name's.
        assertEquals("/storage/emulated/0/My Games: SMG2", path("primary:My Games: SMG2"))
    }

    @Test
    fun `another provider's folder, or a name that leaves its volume, has none`() {
        assertNull(path("primary:FaceShip", authority = "com.google.android.apps.docs.storage"))
        assertNull(path("primary:FaceShip", authority = "com.android.providers.downloads.documents"))
        assertNull(path(null))
        assertNull(path("FaceShip"))
        assertNull(path(":FaceShip"))
        assertNull(path("primary:../../data"))
        assertNull(path("primary:FaceShip/./x"))
    }
}
