package dev.stube.photos

import androidx.work.NetworkType
import org.junit.Assert.assertEquals
import org.junit.Test

class BackgroundBackupTest {
    @Test
    fun `wifi only waits for an unmetered network`() {
        assertEquals(NetworkType.UNMETERED, BackgroundBackup.networkTypeFor(true))
        assertEquals(NetworkType.CONNECTED, BackgroundBackup.networkTypeFor(false))
    }
}
