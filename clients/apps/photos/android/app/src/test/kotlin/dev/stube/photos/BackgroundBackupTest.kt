package dev.stube.photos

import androidx.work.NetworkType
import androidx.work.WorkInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BackgroundBackupTest {
    @Test
    fun `wifi only waits for an unmetered network`() {
        assertEquals(NetworkType.UNMETERED, BackgroundBackup.networkTypeFor(true))
        assertEquals(NetworkType.CONNECTED, BackgroundBackup.networkTypeFor(false))
    }

    @Test
    fun `a change asks for a run unless one is already waiting`() {
        assertTrue(BackgroundBackup.needsRun(emptyList()))
        assertTrue(BackgroundBackup.needsRun(listOf(WorkInfo.State.RUNNING)))
        assertTrue(BackgroundBackup.needsRun(listOf(WorkInfo.State.SUCCEEDED)))
        assertFalse(BackgroundBackup.needsRun(listOf(WorkInfo.State.ENQUEUED)))
        assertFalse(
            BackgroundBackup.needsRun(listOf(WorkInfo.State.RUNNING, WorkInfo.State.BLOCKED)),
        )
    }
}
