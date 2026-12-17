package dev.meshlink.service

import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.File
import java.nio.file.Files

class SharedFilesTest {
    @Test
    fun onlyPathsInsideStorageResolve() {
        val base = Files.createTempDirectory("meshlink_share").toFile()
        try {
            val root = File(base, "root").apply { mkdirs() }
            File(root, "DCIM").mkdirs()
            File(root, "DCIM/a.jpg").writeText("x")
            File(root, ".hidden").writeText("x")
            File(root, "Android/data").mkdirs()
            File(base, "secret").writeText("x")
            Files.createSymbolicLink(File(root, "out").toPath(), File(base, "secret").toPath())
            Files.createSymbolicLink(File(root, "app").toPath(), File(root, "Android").toPath())

            assertNotNull(SharedFiles.resolveInside(root, "files"))
            assertNotNull(SharedFiles.resolveInside(root, "files/DCIM/a.jpg"))
            for (bad in listOf(
                "", "photos", "files/../secret", "files/DCIM/../../secret", "files/.hidden",
                "files//DCIM", "files/out", "files/Android/data", "files/android", "files/app/data",
                "files/missing", "/etc/passwd",
            )) {
                assertNull("$bad must be refused", SharedFiles.resolveInside(root, bad))
            }
        } finally {
            base.deleteRecursively()
        }
    }
}
